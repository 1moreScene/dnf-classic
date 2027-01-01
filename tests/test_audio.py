"""用原音量指令、独立 NPK 目录、实际 PCM 及 Rust 角色会话检查音频处理器。"""
import io
import json
import re
import shutil
import mysql_database
import struct
import subprocess
import sys
import tempfile
import unittest
import wave
import xml.etree.ElementTree as ET
from pathlib import Path
from contextlib import closing

import test_characters as characters
from test_town_presence import enter_street
from reference_npk import filename_key, read_index, sha256
from reference_physics_exe import OriginalPhysics
from test_characters import ROOT, CLIENT
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EIP
from version_manifest import load_sources


def original_levels():
    """私有 x86 内存执行 BE8390/BE87B0；仅将两个 FMOD 导入换成参数记录器。"""
    vm = OriginalPhysics()
    engine = vm.cpu
    manager = vm.obj
    vm.write_i(0x12c4934, manager)
    engine.mem_write(manager + 0x1a9c, b'\x01')
    vm.write_i(manager, 1)
    vm.write_i(manager + 4, 1)
    # 一条活动音效、一条活动音乐，零位置差和零标签音量修正。
    for offset in (0x1c, 0x181c):
        vm.write_i(manager + offset, vm.owner)
        vm.write_i(manager + offset + 4, 1)
    volume, pause = vm.table, vm.table + 4
    for address, result in [(0xca2ed0, volume), (0xca2ed6, pause)]:
        routine = vm.code + (0x300 if address == 0xca2ed0 else 0x340)
        vm.write_i(struct.unpack('<I', engine.mem_read(address + 2, 4))[0], routine)
        engine.mem_write(routine, bytes.fromhex('8b442408 a3') + struct.pack('<I', result)
                         + bytes.fromhex('c20800'))

    def call(func, value, end):
        """从设置入口执行到引擎函数已返回的位置，跳过客户端音量以外的后续调用。"""
        stack = 0x200f000
        vm.write_i(volume, -1)
        engine.mem_write(stack, struct.pack('<II', vm.stop, value))
        engine.reg_write(UC_X86_REG_ECX, manager)
        engine.reg_write(UC_X86_REG_ESP, stack)
        engine.emu_start(func, end, count=5000)
        assert engine.reg_read(UC_X86_REG_EIP) == end
        return vm.read_i(volume)

    for setting in range(101):
        effect = call(0xa1abf0, setting, 0xa1ac25)
        # A1AC40 把设置条最低值 30 转为 0，低于最低值的输入先钳制。
        music = call(0xa1ac40, max(setting, vm.read_i(0x10591f0)), 0xa1ac72)
        assert vm.read_i(pause) == int(setting <= 30)
        yield [effect, music]


class AudioTests(unittest.TestCase):
    def test_noirpera_duplicate_registration(self):
        """原哈希查询与析构分支证明先登记项生效；重复组的后续 ITEM 不进入资源闭包。"""
        import audio_resources as audio
        from reference_ador_exe import audio_registration
        for row in audio_registration():
            found=row['present'] and row['matches']
            self.assertEqual(row['returns_hash_node'],found)
            self.assertEqual(row['calls'],['destroy_new' if found else 'insert'])
        xml=b'<AudioTagDatabase><GROUP ID="G"><ITEM TAG="A"/></GROUP><GROUP ID="G"><ITEM TAG="B"/></GROUP><EFFECT ID="A" FILE="a.wav"/><EFFECT ID="B" FILE="b.wav"/></AudioTagDatabase>'
        self.assertEqual(set(audio.resolve(xml,{'G'})),{'G','A'})
        selected=audio.resolve((load_sources()['client']/'audio.xml').read_bytes(),{'SHU_DIE'})
        self.assertEqual(selected['SHU_DIE'].attrib['FILE'].replace('\\','/').lower(),
                         'sounds/char/wizard/effect/shu_die.wav')

    """验证实际音频而非只检查映射表中有名称。"""
    def test_original_map_music(self):
        """隔离执行旧地图停组和 MUSIC 文件比较，只替换 FSOUND_StopSound 导入。"""
        from unicorn.x86_const import UC_X86_REG_EBX

        vm = OriginalPhysics()
        cpu, manager = vm.cpu, vm.obj
        vm.write_i(0x12c4934, manager)
        vm.write_i(manager, 1)
        vm.write_i(manager + 0x20, 1)
        vm.write_i(manager + 0x3c, 0xffff)
        vm.write_i(manager + 0x40, 0x316e67)
        vm.write_i(manager + 0x1a94, vm.vector)
        vm.write_i(vm.vector, vm.vector)
        vm.write_i(manager + 0x181c, vm.owner)
        vm.write_i(manager + 0x1820, 1)
        vm.write_i(manager + 0x1838, 1)
        vm.write_i(vm.read_i(0xca2eca + 2), vm.code + 0x300)
        cpu.mem_write(vm.code + 0x300, bytes.fromhex('c20400'))
        stack = 0x200f000
        cpu.mem_write(stack, struct.pack('<II', vm.stop, 0x316e67))
        cpu.reg_write(UC_X86_REG_ESP, stack)
        cpu.emu_start(0x449910, vm.stop, count=1000)
        self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), vm.stop)
        self.assertEqual(vm.read_i(manager + 0x20), 0)

        # 54A070 安装下一房前还会调用 BE93E0。给出空的样本缓存，保留独立的音乐槽。
        vm.write_i(manager + 0x1a9c, 1)
        vm.write_i(manager + 0x20, 1)
        vm.write_i(0x12c4940, vm.vector + 0x100)
        cpu.reg_write(UC_X86_REG_ECX, manager)
        cpu.reg_write(UC_X86_REG_ESP, stack)
        cpu.emu_start(0xbe93e0, vm.stop, count=1000)
        self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), vm.stop)
        self.assertEqual(vm.read_i(manager + 0x20), 0)

        files = {n.get('ID'): n.get('FILE') for n in ET.parse(ROOT / 'dnf-client/audio.xml').getroot()
                 if n.tag == 'MUSIC'}

        def set_file(tag, name):
            """按原标签 +28 的宽字符串布局设置独立文件名。"""
            path = files[name]
            vm.write_i(tag + 0x2c, tag + 0x100)
            vm.write_i(tag + 0x3c, len(path))
            vm.write_i(tag + 0x40, len(path))
            cpu.mem_write(tag + 0x100, (path + '\0').encode('utf-16le'))

        for current, other in [('M_HENDONMYRE', 'M_TAVERN_01'), ('M_FOREST_01', 'M_FOREST_02')]:
            set_file(vm.owner, current)
            for name, branch in [(current, 0xbebfba), (other, 0xbebfda)]:
                set_file(vm.owner_table, name)
                cpu.reg_write(UC_X86_REG_EBX, vm.owner_table)
                cpu.reg_write(UC_X86_REG_ESP, stack)
                cpu.emu_start(0xbebfa7, branch, count=1000)
                self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), branch)

    def test_dungeon_random_music(self):
        """原 RANDOM 从 XML 的权重表选子项，经 BEA100 再次分派至 MUSIC 虚函数。"""
        vm = OriginalPhysics()
        cpu, manager, parent, item = vm.cpu, vm.obj, vm.owner, vm.vector
        group = ET.parse(ROOT / 'dnf-client/audio.xml').find("RANDOM[@ID='RM_FOREST']")
        self.assertEqual(len(group), 1)
        child = group[0].attrib
        self.assertEqual(child, {'TAG': 'M_FOREST_01', 'PROB': '100'})
        vm.write_i(0x12c4934, manager)
        vm.write_i(manager + 0x1a9c, 1)
        vm.write_i(parent, 0xef1ab8)
        vm.write_i(parent + 0x2c, item)
        vm.write_i(parent + 0x30, item + 0x1c)
        vm.write_i(parent + 0x3c, item + 0x40)
        vm.write_i(parent + 0x40, item + 0x44)
        vm.write_i(item + 0x40, int(child['PROB']))
        vm.write_i(item + 4, item + 0x80)
        vm.write_i(item + 0x14, len(child['TAG']))
        vm.write_i(item + 0x18, len(child['TAG']))
        cpu.mem_write(item + 0x80, (child['TAG'] + '\0').encode('utf-16le'))
        # 替换线程局部存储和标签表查找，保留原取随机数、权重比较及两次虚表调用。
        cpu.mem_write(0xc65751, b'\xb8' + struct.pack('<I', vm.table + 0x100) + b'\xc3')
        vm.write_i(item + 0x110, item + 0x120)
        vm.write_i(item + 0x120, vm.owner_table)
        vm.write_i(vm.owner_table, 0xef19f4)
        cpu.mem_write(0xbea420, b'\xb8' + struct.pack('<I', item + 0x100) + bytes.fromhex('c20400'))
        stack = 0x200f000
        cpu.mem_write(stack, struct.pack('<9I', vm.stop, parent, 0, 0, 0, 0, 0xffff, 0x316e68, 0))
        cpu.reg_write(UC_X86_REG_ESP, stack)
        cpu.reg_write(UC_X86_REG_ECX, manager)
        cpu.emu_start(0xbea000, 0xbea100, count=1000)
        self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0xbea100)
        self.assertEqual(vm.read_i(cpu.reg_read(UC_X86_REG_ESP) + 4), item + 0x80)
        cpu.emu_start(0xbea100, 0xbebf10, count=1000)
        self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0xbebf10)
        self.assertEqual(cpu.reg_read(UC_X86_REG_ECX), vm.owner_table)

    def test_tower_wave_formats(self):
        """独立读取原包和结算增量包，核对翻牌三项的声道、采样宽度与逐帧长度。"""
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        source = load_sources()['client'] / 'SoundPacks/sounds_ui.npk'
        packed = ROOT / 'dnf-client/SoundPacks/finale_sounds_ui.npk'

        def clips(path):
            """按原包目录偏移读取完整 RIFF，不假定固定的 WAV 头长度。"""
            with path.open('rb') as stream:
                for entry in read_index(stream, path.stat().st_size, key):
                    name = entry['path'].lower()
                    if name.startswith('sounds/ui/eviltower_ui_open_'):
                        stream.seek(entry['offset'])
                        yield name, stream.read(entry['bytes'])

        sounds = dict(clips(packed))
        self.assertEqual(sounds, dict(clips(source)))
        self.assertEqual(len(sounds), 3)
        for i, (channels, frames) in enumerate([(1, 7827), (1, 8164), (2, 11730)], 1):
            name = f'sounds/ui/eviltower_ui_open_{i:02}.wav'
            with self.subTest(name=name), wave.open(io.BytesIO(sounds[name])) as wav:
                self.assertEqual((wav.getnchannels(), wav.getsampwidth(), wav.getframerate()),
                                 (channels, 1, 44100))
                self.assertEqual(wav.getnframes(), frames)
                self.assertEqual(len(wav.readframes(frames)), frames * channels)

    def test_light_sword_audio(self):
        """独立检查原包与增量包的静音长度，再回放 X 挥空、命中和各个随机分支。"""
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        tags = {node.get('ID'): node for node in ET.parse(ROOT / 'dnf-client/audio.xml').getroot()}
        files = {Path(tags[item.attrib['TAG']].attrib['FILE'].replace('\\', '/')).name.lower()
                 for group in ('R_BEAMSWDA', 'R_BEAMSWDA_HIT') for item in tags[group]}

        def samples(path):
            """直接读取原始 PCM8，核对音效时长和全部样本正文。"""
            with path.open('rb') as stream:
                for entry in read_index(stream, path.stat().st_size, key):
                    name = Path(entry['path']).name.lower()
                    if name not in files:
                        continue
                    stream.seek(entry['offset'])
                    yield name, stream.read(entry['bytes'])

        name = 'sounds_char_swordman_weapon.npk'
        original = dict(samples(load_sources()['client'] / 'SoundPacks' / name))
        packed = dict(samples(ROOT / 'dnf-client/SoundPacks' / ('equipment_weapon_' + name)))
        self.assertEqual(set(packed), files)
        self.assertEqual(original, packed)
        onsets = {}
        for name, raw in packed.items():
            with wave.open(io.BytesIO(raw)) as wav:
                self.assertEqual((wav.getframerate(), wav.getsampwidth(), wav.getnchannels()), (44100, 1, 1))
                data = wav.readframes(wav.getnframes())
                onsets[name] = next(i for i, value in enumerate(data) if value != 128)
        self.assertEqual(onsets['beamswda_hit_01.wav'], 3723)
        for i in (1, 2, 3):
            self.assertLess(onsets[f'beamswda_{i:02}.wav'] * 1000, 44100)
        run = subprocess.run(['cargo', 'test', '--locked', '-p', 'dnf-client', '--lib', 'light_sword_audio'],
                             cwd=ROOT, capture_output=True, timeout=300)
        self.assertEqual(run.returncode, 0, (run.stdout + run.stderr).decode('utf8', 'replace')[-2400:])
        self.assertIn(b'action_test::light_sword_audio ... ok', run.stdout)
        self.assertIn(b'audio::tests::light_sword_audio_samples ... ok', run.stdout)

    def test_missing_original_samples(self):
        """复查原包索引，清单不能把漏挂载的真实 WAV 当成原样本缺失。"""
        source = load_sources()['client']
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        files = set()
        for pack in (source / 'SoundPacks').iterdir():
            if pack.suffix.lower() != '.npk':
                continue
            with pack.open('rb') as stream:
                files.update(e['path'].replace('\\', '/').lower()
                             for e in read_index(stream, pack.stat().st_size, key))
        missing = set()
        for manifest in (ROOT / 'dnf-client').glob('*-audio.json'):
            missing.update(json.loads(manifest.read_bytes()).get('missing_roots', []))
        leaves = {node.get('ID'): node.get('FILE').replace('\\', '/').lower()
                  for node in ET.parse(source / 'audio.xml').getroot()
                  if node.tag in ('EFFECT', 'AMBIENT') and node.get('ID') in missing}
        self.assertEqual(leaves['HEXA_BREAK'], 'sounds/effect/amb/hexa_break.wav')
        self.assertIn('sounds/ui/iconpick.wav', files)
        self.assertFalse(files.intersection(leaves.values()))

    def test_mixer_and_original_levels(self):
        """调用生产解码与混音入口，并将两路整数音量与原机器码逐档比较。"""
        run = subprocess.run(['cargo', 'test', '--locked', '-p', 'dnf-client', '--lib', 'audio::',
                              '--', '--nocapture', '--test-threads=1'],
                             cwd=ROOT, capture_output=True, timeout=240)
        self.assertEqual(run.returncode, 0, (run.stdout + run.stderr).decode('utf8', 'replace')[-2400:])
        actual = json.loads(re.search(rb'audio_levels=(\[.*\])', run.stdout)[1])
        self.assertEqual(actual, list(original_levels()))

    def test_source_and_repack(self):
        """原文件、重打包正文和 Rust NPK 读取器的目录必须逐项一致。"""
        source = load_sources()['client']
        output = ROOT / 'dnf-client'
        subprocess.run([sys.executable, 'tools/audio_evidence.py', '--check'], cwd=ROOT, check=True)
        subprocess.run([sys.executable, 'tools/audio_resources.py', '--check'], cwd=ROOT, check=True)
        manifest = json.loads((output / 'audio-resources.json').read_bytes())
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        tool = CLIENT.with_name('npk-tool' + CLIENT.suffix)

        def bodies(path):
            """独立解码原始目录，并按实际绝对偏移读取正文。"""
            with path.open('rb') as stream:
                entries = read_index(stream, path.stat().st_size, key)
                for entry in entries:
                    stream.seek(entry['offset'])
                    yield entry['path'].lower(), stream.read(entry['bytes'])

        for item in [manifest['database'], *manifest['music']]:
            self.assertEqual(sha256(output / item['path']), sha256(source / item['path']))
        packages = list(manifest['packages'])
        for name in ('combat', 'initial-skill', 'swordman-skill', 'throw', 'quickslot', 'party', 'town-move', 'quest', 'item-drag'):
            packages.extend(json.loads((output / f'{name}-audio.json').read_bytes())['packages'])
        for item in packages:
            packed = output / item['path']
            original = Path(item['path'])
            if 'sources' in item:
                before = {}
                for name in set(item['sources'].values()):
                    before.update((path, raw) for path, raw in bodies(source / original.with_name(name))
                                  if item['sources'].get(path) == name)
                self.assertEqual(sorted(before), item['entries'])
                self.assertGreater(len(set(item['sources'].values())), 1)
            else:
                name = original.name[original.name.index('sounds_'):]
                before = dict(bodies(source / original.with_name(name)))
                self.assertLess(len(item['entries']), len(before))
            after = dict(bodies(packed))
            self.assertEqual(sorted(after), item['entries'])
            self.assertEqual(after, {key: before[key] for key in after})
            rust = json.loads(subprocess.check_output([tool, 'list', packed]))
            self.assertEqual([e['path'].lower() for e in rust], list(after))

    def test_skill_audio_upgrade(self):
        """扩充技能语音包时保留原有样本，拒绝覆盖内容不符的旧包。"""
        import audio_resources as audio
        source = load_sources()['client']
        with tempfile.TemporaryDirectory() as folder:
            output = Path(folder)
            shutil.copyfile(ROOT/'dnf-client/audio-resources.json', output/'audio-resources.json')
            options = dict(breakable_group='swordman-skill', refresh_manifest=True,
                           breakables={'SM_HITBACK'})
            old = audio.build(source, output, False, **options)
            package = output/old['packages'][0]['path']
            original = package.read_bytes()
            options['breakables'].update({'SM_TRIPLE1', 'SM_TRIPLE2', 'SM_TRIPLE3'})
            package.write_bytes(original + b'!')
            with self.assertRaises(ValueError):
                audio.build(source, output, False, **options)
            self.assertEqual(package.read_bytes(), original + b'!')
            package.write_bytes(original)
            new = audio.build(source, output, False, **options)
            self.assertEqual(len(new['packages'][0]['entries']), 4)
            self.assertEqual(audio.build(source, output, True, **options), new)

    def test_quickslot_audio_upgrade(self):
        """从原包重建只有拖动音效的旧目录，检查增量、只读复核及不同内容保护。"""
        import audio_resources as audio
        source = load_sources()['client']
        key = filename_key(ROOT/'raw-exe/DNF.exe')
        src = source/'SoundPacks/sounds_ui.npk'
        drag = ['sounds/ui/icondrop.wav', 'sounds/ui/iconpick.wav']
        packed, _ = audio.npk.rebuild(src.read_bytes(), key, include=drag)
        with tempfile.TemporaryDirectory() as folder:
            output = Path(folder)
            shutil.copyfile(ROOT/'dnf-client/audio-resources.json', output/'audio-resources.json')
            path = 'SoundPacks/quickslot_sounds_ui.npk'
            old = output/path
            old.parent.mkdir()
            old.write_bytes(packed)
            database = dict(path='audio.xml', sha256=sha256(source/'audio.xml'))
            tags = ['ICON_DROP', 'ICON_PICK']
            package = dict(path=path, sha256=sha256(old), source_sha256=sha256(src), entries=drag)
            previous = dict(database=database, packages=[package], music=[], roots=tags, tags=tags,
                            sample_overrides={})
            manifest = output/'quickslot-audio.json'
            manifest.write_bytes((json.dumps(previous, indent=2)+'\n').encode())
            before = manifest.read_bytes()
            shutil.copyfile(source/'audio.xml', output/'audio.xml')
            with self.assertRaises((FileNotFoundError, ValueError)):
                audio.build(source, output, True, quickslot=True)
            self.assertEqual(manifest.read_bytes(), before)
            self.assertEqual(list(old.parent.iterdir()), [old])
            result = audio.build(source, output, False, quickslot=True)
            self.assertEqual(old.read_bytes(), packed)
            self.assertEqual(result['packages'][0], package)
            self.assertEqual(result['tags'], tags + ['SEAL_OFF', 'SEAL_ON'])
            self.assertEqual(audio.build(source, output, True, quickslot=True), result)
            addition = output/result['packages'][1]['path']
            rust = json.loads(subprocess.check_output([CLIENT.with_name('npk-tool'+CLIENT.suffix),
                                                       'list', addition]))
            with addition.open('rb') as stream, src.open('rb') as original:
                entries = read_index(stream, addition.stat().st_size, key)
                originals = {e['path']: e for e in read_index(original, src.stat().st_size, key)}
                self.assertEqual([e['path'] for e in rust], [e['path'] for e in entries])
                self.assertCountEqual([e['path'].lower() for e in entries],
                                      ['sounds/ui/seal_on.wav', 'sounds/ui/seal_off.wav'])
                for e in entries:
                    ref = originals[e['path']]
                    original.seek(ref['offset'])
                    stream.seek(e['offset'])
                    self.assertEqual(stream.read(e['bytes']), original.read(ref['bytes']))
            old.write_bytes(packed+b'!')
            with self.assertRaises(ValueError):
                audio.build(source, output, False, quickslot=True)
            self.assertEqual(old.read_bytes(), packed+b'!')

    def test_action_audio(self):
        """真实跳跃通过已有角色动作输出到达客户端，后续帧不得重复提交。"""
        with tempfile.TemporaryDirectory() as folder:
            events = Path(folder) / 'events.json'
            events.write_text(json.dumps([dict(type='key_state', key='KeyC', down=True),
                                          dict(type='key_state', key='KeyC', down=False)]
                                         + [dict(type='tick', milliseconds=16)] * 100))
            report = json.loads(subprocess.check_output([CLIENT, '--action-test', '--events', events,
                                                        '--inspect'], cwd=ROOT, timeout=40))
            self.assertEqual(report['audio']['stage'], ['M_GATE_NEW'])
            tags = [c['Play']['tag'] for c in report['audio']['commands'] if 'Play' in c]
            self.assertEqual(tags.count('JUMP_START'), 1, tags)
            self.assertEqual(tags.count('JUMP_END'), 1, tags)


class SessionAudioTests(unittest.TestCase):
    """独占临时账号和随机回环端口，不使用桌面控制。"""
    setUp = characters.CharacterTests.setUp
    tearDown = characters.CharacterTests.tearDown
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui

    def test_town_music_and_map_controls(self):
        """沿真实城镇入口步行至选图，检查同图保留环境声和返回键不叠加普通点击。"""
        peer = self.peer()
        peer.roster()
        peer.create('选图声音')
        peer.close()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            db.execute('UPDATE characters SET level=2')
            db.commit()
        wait = dict(type='wait_server')
        events = [wait, dict(type='key', key='Enter'), wait]
        events += enter_street()
        for key, ms in [('ArrowDown', 600), ('ArrowRight', 3420), ('ArrowRight', 2860)]:
            events.extend([dict(type='key_state', key=key, down=True), dict(type='tick', milliseconds=ms),
                           dict(type='key_state', key=key, down=False), wait])
        events.extend([dict(type='tick', milliseconds=1700), dict(type='click', control='worldmap-dungeon-1'),
                       dict(type='click', control='worldmap-back')])
        result, _ = self.ui(events)
        self.assertEqual(result['audio']['stage'], ['M_FOREST_TOWN', 'G_ELVENGARD'])
        tags = [c['Play']['tag'] for c in result['audio']['commands'] if 'Play' in c]
        self.assertEqual(tags, ['CLICK_BUTTON4', 'WALK_STONE_LOOP', 'MAP_APPEAR', 'MOUSE_OVER',
                                'MAP_MOUSEOVER', 'MAP_DISAPPEAR'])
        group = {'Object': [result['town']['entry']['actor_id'], 0]}
        # 换区会清理上一张图尚未提交的播放命令。只核对这次停步及关闭选图后的状态。
        commands = result['audio']['commands']
        start = next(i for i,c in enumerate(commands) if c.get('Play',{}).get('group') == group)
        self.assertEqual(commands[start+1:].count({'Stop': group}), 1)
        self.assertFalse(result['town']['motion']['moving'])

    def test_controls_and_stage(self):
        """覆盖真实成功回执、遮罩、重建、切页、入城、页签与窗口关闭。"""
        def click(name):
            """走真实命中。"""
            return dict(type='click', control=name)

        def key(name):
            """走公共命名键分派。"""
            return dict(type='key', key=name)

        def mark(name):
            """检查点不额外改变选择或发出声音。"""
            return dict(type='checkpoint', name=name)

        wait = dict(type='wait_server')
        name = dict(type='commit', text='声音测试')
        result, _ = self.ui([wait, mark('select'), click('choose-channel'), wait,
                             click('channel-refresh'), wait, click('channel-slot-1'), click('channel-connect'), wait,
                             click('create-character'),
                             mark('create'), click('back'), click('create-character'), click('confirm-job'),
                             name, key('Enter'), wait, mark('created'), click('character-0'),
                             click('enter-game'), wait, mark('town'), key('i'), click('inventory:page:1'),
                             click('inventory:page:1'), click('game-window:inventory:close'),
                             mark('closed'), key('Escape'), dict(type='click', control='system:character'), wait, click('delete-character'),
                             dict(type='commit', text='立即删除'), key('Enter'), wait])
        points = result['checkpoints']
        for page in ['select', 'create', 'created']:
            self.assertEqual(points[page]['audio']['stage'], ['M_CHARACTER_SELECT'])
        self.assertEqual(points['town']['audio']['stage'], ['M_GATE_NEW'])
        self.assertEqual(result['audio']['stage'], ['M_CHARACTER_SELECT'])
        tags = [c['Play']['tag'] for c in result['audio']['commands'] if 'Play' in c]
        self.assertEqual(tags, ['CLICK_BUTTON2', 'CLICK_BUTTON1', 'BUTTON_04', 'BUTTON_02',
                                'CLICK_BUTTON2', 'CLICK_BUTTON3', 'CLICK_BUTTON2', 'CLICK_BUTTON2',
                                'CLICK_BUTTON2', 'CHARACTER_CREATED', 'CLICK_BUTTON4', 'WINDOW_SHOW',
                                'TAB_SELECT', 'CLICK_BUTTON2', 'WINDOW_CLOSE', 'CLICK_BUTTON2',
                                'CLICK_BUTTON2', 'CLICK_BUTTON2', 'CHARACTER_DELETED'])
        self.assertEqual(result['flow']['characters'], [])


if __name__ == '__main__':
    unittest.main()
