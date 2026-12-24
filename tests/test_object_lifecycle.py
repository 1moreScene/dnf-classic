"""独立核对 ACT 选择、召唤、预警和两端生命周期，不使用窗口或外网。"""
import hashlib
import io
import json
from pathlib import Path
import struct
import subprocess
import sys
import unittest
from reference_object_position import OriginalPosition
from reference_npk import filename_key, parse_img, read_index
from version_manifest import load_sources

ROOT = Path(__file__).resolve().parents[1]


class ObjectLifecycle(unittest.TestCase):
    """用独立的小端布局核对收发结果，避免两端同一处错误互相掩盖。"""

    @classmethod
    def setUpClass(cls):
        """构建本次工作树中的真实对象探针。"""
        cls.data = json.loads(subprocess.check_output(
            ['cargo', 'run', '--offline', '--locked', '-p', 'dnf-game', '--example', 'object_lifecycle'],
            cwd=ROOT, timeout=240))

    def test_equipment_warning_party_delivery(self):
        """运动预警经过 NUDP 和房间收包，错误归属及重复投递不得额外创建物件。"""
        replay = subprocess.run(
            ['cargo', 'test', '--offline', '--locked', '-p', 'dnf-client', '--lib',
             'equipment_warning_party_delivery'], cwd=ROOT, text=True, stdout=subprocess.PIPE)
        self.assertEqual(replay.returncode, 0, replay.stdout)
        self.assertIn('equipment_warning_party_delivery ... ok', replay.stdout)

    def test_act_compile_boundaries(self):
        """执行原版读取器，比较空组、前缀、未知条件后的指令与下一组。"""
        from reference_object_compiler import ActionCompiler
        groups = ActionCompiler().compile(
            '[TRIGGER]', '[FRAME]', 7, 7, '[IS IN POS]', '[FRAME]', 8, 8, '[/TRIGGER]',
            '[TRIGGER]', '[WHICH]', '[PLAYER]', '[FRAME]', 9, 9, '[/TRIGGER]',
            '[BEHAVIOR]', '[DESTROY]', '[DISTROY]', '[DESTROY]', '[/BEHAVIOR]',
            '[BEHAVIOR]', '[DESTROY]', '[/BEHAVIOR]')
        self.assertEqual(groups, [(0x50, [(1, 7, 7)]), (0x50, []),
                                  (0x60, [(14,)]), (0x60, [(14,)])])
        self.assertEqual(ActionCompiler().compile(
            '[TRIGGER]', '[IS TEAM]', '[MY TEAM]', '[/TEAM]', '[IS END MAP]',
            '[ON END ACTION]', '[/TRIGGER]'), [(0x50, [(22, 0), (46,), (14,)])])
        self.assertEqual(ActionCompiler().compile(
            '[TRIGGER]', '[DO BEHAVIOR]', '[LAST ATTACKSUCCESSES]', 1, '[/TRIGGER]'),
            [(0x50, [])])

    def test_filter_terminator(self):
        """队伍、类型表的第一个非成员由子读取器消耗，第二个非成员才回到外层。"""
        from reference_object_compiler import ActionCompiler
        for group, member, op, value in [('TEAM', 'MY TEAM', 22, 0),
                                          ('OBJECT TYPE', 'MONSTER', 20, 3)]:
            start = ('[TRIGGER]', f'[IS {group}]', f'[{member}]')
            end = ('[IS END MAP]', '[FRAME]', 1, 9, '[/TRIGGER]')
            self.assertEqual(ActionCompiler().compile(*start, *end),
                             [(80, [(op, value), (1, 1, 9)])])
            self.assertEqual(ActionCompiler().compile(*start, f'[/IS {group}]', *end),
                             [(80, [(op, value), (46,), (1, 1, 9)])])

    def test_particle_reader(self):
        """缺少第一条轴标签时写 X，未知运动名不改写，缺终值的透明度消耗下个标签。"""
        self.assertEqual(self.data['compiler']['ptl'], [
            ['', [0, 0], None, [150, 150, 0]],
            ['[straight line]', [500, 1000], None, [0, 0, 0]],
            ['[straight line]', [200, 50], [20, 0], [0, 0, 0]]])

    def test_moving_creation(self):
        """用原版编码含零值和完整三轴的运动块，独立拼装外层 0x15 与 Rust 对照。"""
        from reference_game_windows_exe import OriginalGameWindows
        machine = OriginalGameWindows()
        machine.cpu.mem_write(0xb8e410, b'\xc2\x10\0')
        src, buf, size = machine.manager, machine.manager+256, machine.manager+512
        room = self.data['room']
        self.assertEqual(room['equipment'], [[74, 5, 30], 500, [100, 100]])
        for name, owner, obj, level, pos, axes, first, second, term, kind, gravity, angle, flip, life, land, alpha in [
                ('axes', 9, 72, -3, (-1, 2, 3), (3, 1, 2), (-2, 3, 4, 5, 6, 7),
                 (8, 9, 10, 11, 12, 13), 500, 2, -20, (-45, 90, -1), 0, 3200, 3, (35, 90)),
                ('moving', 10, 2, 0, (38, 0, 0), (2, 0, 0), (0, 50, 0, 0, 0, 0),
                 (0, -50, 0, 0, 0, 0), 500, 0, 1200, (0, 180, 180), 1, 800, 2, (100, 10))]:
            data = struct.pack('<3i3H12iiH4iBiH2i', *pos, *axes, *first, *second,
                               term, kind, gravity, *angle, flip, life, land, *alpha)
            machine.cpu.mem_write(src, data)
            mask = machine.call(0x93cfe0, src, buf, size)
            block = machine.cpu.mem_read(buf, machine.read(size))
            header = struct.pack('<B6Hi2HBI', 0, 0x111, owner, 0xffff, 0, 1, 30389,
                                 level, 0xf000, obj, 1, mask)
            self.assertEqual(bytes(room[name]), header + block + bytes(11), name)

    def test_summon_network(self):
        """4FAB70 和 4F8420 的实际输出应与本地消息完全一致。"""
        from reference_object_compiler import original_summon
        expected = [original_summon(), original_summon(jump=True),
                    original_summon(apc=True), original_summon(circle=True)]
        data = self.data['compiler']
        self.assertEqual(list(map(bytes, data['wire'])), expected)
        self.assertEqual(data['peers'], [[0x16, 0xf001], [0x16, 0xf001], [0x2e, 0x111]])

    def test_monster_commands(self):
        """原指令写入四种 0x34，含带符号的四个移动参数，起身没有尾随参数。"""
        from reference_object_compiler import original_message
        expected = [original_message(1, 6), original_message(2, 1, -2, 3, -4),
                    original_message(4), original_message(5, 1)]
        self.assertEqual(list(map(bytes, self.data['compiler']['commands'])), expected)

    def test_jump_out(self):
        """方向取分轴编号，负速度按有符号短整数传给原版，第二次调用不能重新跳出。"""
        from reference_object_compiler import original_jump
        actual = self.data['compiler']
        payload = struct.pack('<hhhBB', -120, 40, 80, 0, 2)
        self.assertEqual(bytes(actual['bytes']), payload)
        self.assertEqual(original_jump(payload), [
            [11, 0, 1, 1], [0, 2**32-120, 2**32-120, 0, 0, 0],
            [1, 40, 40, 0, 0, 0], [0, 2, 0], [2, 0], [80]])
        self.assertEqual(actual['velocity'][:2], [120, -40])
        self.assertAlmostEqual(actual['velocity'][2], (2 * 1500 * .8 * 80)**.5, places=4)
        self.assertEqual(actual['position'], [112, 76, 38])
        self.assertEqual(actual['attack'], 'monster/skeleton/animation_skeleton/attackup.ani')

    def test_action_color_and_sound(self):
        """用不同种子独立推导同帧抽签区间，并检查颜色、缩放与寿命的两个端点。"""
        actual = self.data['compiler']
        self.assertEqual(actual['colors'], [[[255, 255, 255, 0], 1],
                                            [[202, 137, 127, 60], 1.5],
                                            [[150, 20, 0, 120], 2], None])
        samples = []
        for seed in range(50):
            value = 0
            for mask in [2047, 1023, 1023]:
                seed = (seed * 0x41c64e6d + 0x3039) & 0xffffffff
                value = (value << 10) | ((seed >> 16) & mask)
            samples.append(1 if value % 100 < 10 else 2 if value % 100 < 30 else 0)
        self.assertEqual(actual['sounds'], samples)

    def test_limit_control_resources(self):
        """按原包目录逐字节校验控制限制的循环动画与声音。"""
        key = filename_key(ROOT/'raw-exe/DNF.exe')
        for subdir, name, required in [
                ('ImagePacks2', 'sprite_common_commoneffect_status_effect.npk',
                 'sprite/common/commoneffect/status_effect/silence06.img'),
                ('SoundPacks', 'sounds_effect.npk', 'sounds/effect/change_silence.wav')]:
            prefix = 'common_skill_' if subdir == 'ImagePacks2' else 'passive_object_'
            blobs = []
            for filename in [load_sources()['client']/subdir/name,
                             ROOT/'dnf-client'/subdir/(prefix+name)]:
                data = filename.read_bytes()
                entries = read_index(io.BytesIO(data), len(data), key)
                if filename.name.startswith(prefix):
                    expected = [required]
                    if subdir == 'SoundPacks':
                        manifest = json.loads((ROOT/'dnf-client/passive-object-audio.json').read_bytes())
                        pack, = [p for p in manifest['packages'] if p['path'] == subdir+'/'+filename.name]
                        expected = pack['entries']
                        self.assertIn('sounds/effect/bomb_ex.wav', expected)
                    self.assertCountEqual([e['path'].lower() for e in entries], expected)
                    for e in entries:
                        self.assertEqual(data[e['offset']:e['offset']+e['bytes']], originals[e['path'].lower()])
                else:
                    originals = {e['path'].lower(): data[e['offset']:e['offset']+e['bytes']]
                                 for e in entries}
                entry, = [e for e in entries if e['path'].lower() == required]
                blobs.append(data[entry['offset']:entry['offset']+entry['bytes']])
            self.assertEqual(blobs[0], blobs[1])
            if required.endswith('.img'):
                parse_img(blobs[1])
            else:
                self.assertEqual(blobs[1][:4], b'RIFF')

    def test_special_packages(self):
        """逐条重读新增的声音与图像，不以本地清单中的 SHA-256 代替和原文件的比较。"""
        key = filename_key(ROOT/'raw-exe/DNF.exe')
        base = load_sources()['client']
        dest = ROOT/'dnf-client'
        for manifest, prefix in [('passive-object-audio.json', 'passive_object_'),
                                 ('passive-special-resources.json', 'passive_special_v2_')]:
            packages = json.loads((dest/manifest).read_bytes())['packages']
            self.assertTrue(packages)
            paths = set()
            for package in packages:
                new = dest/package.get('path', package.get('output'))
                self.assertTrue(new.name.startswith(prefix))
                source = base/new.parent.name/new.name.removeprefix(prefix)
                with source.open('rb') as a, new.open('rb') as b:
                    old = {e['path'].lower(): e for e in read_index(a, source.stat().st_size, key)}
                    entries = read_index(b, new.stat().st_size, key)
                    self.assertTrue(entries)
                    for e in entries:
                        path = e['path'].lower()
                        self.assertNotIn(path, paths)
                        paths.add(path)
                        origin = old[path]
                        a.seek(origin['offset'])
                        b.seek(e['offset'])
                        self.assertEqual(a.read(origin['bytes']), b.read(e['bytes']), path)

    def test_evidence(self):
        """固定映像、归档和中继源码都要符合记录的版本。"""
        subprocess.run([sys.executable, '-X', 'utf8', 'tools/passive_lifecycle_evidence.py', '--check'],
                       cwd=ROOT, check=True)

    def test_actual_receiver(self):
        """命中记录已有对象也不能补成 AI 目标，三个行为按各自出现时的候选组派发。"""
        from reference_passive_receiver import hit_targets
        from reference_passive_action import PassiveActionMachine
        self.assertEqual(PassiveActionMachine().factory(48076), 0x610bea)
        self.assertEqual(hit_targets(1), (False, []))
        self.assertEqual(hit_targets(4), (True, [0xf001, 7]))
        self.assertEqual(hit_targets(6), (True, [0xf001, 7]))
        self.assertEqual(self.data['receiver']['targets'],
                         [[100, 20, 3000], [[273, 10], [273, 10], [273, 9]]])

    def test_damage_properties(self):
        """和原 AE5320 逐项比较三类攻击与五种元素判断。红油实际创建 9110 后移除。"""
        from reference_passive_receiver import damage_gate
        rows = self.data['receiver']['oil']
        for (kind, elements), row in zip(((1, [0, 2]), (2, []), (0, [1, 3])), rows):
            self.assertEqual(row[0], [damage_gate(g, kind, elements) for g in range(38, 46)])
        self.assertEqual(rows[3][0], [False]*8)
        self.assertEqual([r[1:] for r in rows], [[[9110], 0], [[], 1], [[], 1], [[], 1]])

    def test_speed_conditions(self):
        """三个速度轴都要保留四分之一像素的符号，真实脚本从上升转到下降再停下。"""
        from reference_passive_receiver import speed_gate
        expected = [[speed_gate(i % 3, i, x) for x in (-0.25, 0., 0.25)] for i in range(6)]
        self.assertEqual(self.data['receiver']['speeds'], [expected, [300., -300., 0.]])

    def test_position_gate(self):
        """AFED70 对前后位置实际保留的对象，包括左右朝向与同 X 的边界。"""
        from reference_passive_receiver import position_gate
        expected = [[position_gate(right, x, back) for x in (-1, 0, 1)]
                    for back in (False, True) for right in (True, False)]
        self.assertEqual(self.data['receiver']['positions'], expected)

    def test_playback_tail(self):
        """最后一次 LOOP END 只消耗两字节，EBX 停在余下两字节前就返回成功。"""
        from reference_passive_receiver import final_loop
        from reference_pvf import Archive
        archive = Archive.open(ROOT/'dnf-client/Script.pvf')
        raw = archive.read('passiveobject/actionobject/monster/dimensiongate/cosmofiend/gaunis/'
                           'namgyu_blue/animation/start_pointmark.ani')
        self.assertEqual(raw[-6:-4], b'\x1a\x00')
        ok, step, count = final_loop(raw[-4:])
        self.assertEqual((ok, step, count), (1, 2, -31073))
        self.assertEqual(self.data['receiver']['animation'], [4-step, count])

    def test_selection(self):
        """09_tile 原档的截断位置，另测两段 WHICH 的缺席、死亡、回退和计数。"""
        self.assertEqual(self.data['selectors'], dict(wrap=[3, 0, 1], direct=[2], empty=3, full=5))

    def test_summon(self):
        """8082、8333、8809 分别验证候选身份、APC 相对位置、MOB 与离房。"""
        self.assertEqual(self.data['directed'], dict(heal='Summon(41)', apc=10401, mob=50078,
                                                     position=[120, 50, 20], left=0))

    def test_motion_and_behavior(self):
        """8260 发行为再换动作，另核对类型 1 行为包的七个字和接收者。"""
        data = self.data['peer']
        self.assertEqual(data['sent'], [0x33, 5])
        self.assertEqual((data['kind'], data['opcode']), (1, 0x33))
        self.assertEqual(bytes(data['message']), struct.pack('<9H', 0xf000, 17, 10, 0, 0, 0, 1, 0xf000, 17))
        self.assertTrue(data['temporary'])

    def test_cross(self):
        """8229 激活 8238，实际脚本产生两个角色接触点。8854 的 ACT 子对象只创建一次。"""
        self.assertEqual(self.data['cross'], dict(
            source=[0xf000, 1], targets=[[0xf000, 1]], trigger=0xffff, behavior=1, state=3,
            hits=[[[0x111, i], [10, 11, 5], [0, 0, 0]] for i in (9, 10)],
            child=[30389, [25, 26, 3]]))

    def test_missing_attachment(self):
        """原缓存未命中只置结束位，不重写原先的其他标志。"""
        from reference_object_compiler import original_missing_attachment
        self.assertEqual(original_missing_attachment(), 0x21)
        self.assertEqual(self.data['classes']['attachment'], [0, 0, 1, 1, 2, 2, None])

    def test_red_rock(self):
        """红石重放只接受一条与原 PTL 一致的 0x09，结束前的命中粒子只播放一次。"""
        from reference_object_compiler import original_roll
        (when, pos, body), stops, particles, basic, fire, layer = self.data['classes']['rolling']
        self.assertEqual([when, pos], [840, [280, 28, 0]])
        self.assertEqual(bytes(body), original_roll(pos))
        self.assertEqual((stops, particles), (1, 1))
        self.assertEqual([Path(basic).name, Path(fire).name, layer],
                         ['launchjolmove.ani', 'launchjolfiremove.ani', -1])

    def test_vine(self):
        """同一触发帧分别验证抓取和释放。状态上限与时长独立取原指令结果。"""
        from reference_active_status_exe import OriginalActiveStatus
        from reference_pvf import Archive
        raw = Archive.open(ROOT/'dnf-client/Script.pvf').read('etc/activestatustable_ex.etc')
        level = int(raw.split(b'[active status max level]')[1].split()[0])
        m = OriginalActiveStatus()
        data, paths, mount, sounds = self.data['classes']['vine']
        self.assertEqual(data, [level, m.call(0x938670, [16, level, 0, 0, 0]), [0xf000, 1]])
        self.assertEqual([Path(p).name for p in paths], ['entanglevinegrabbranch.ani', 'entanglevinereleasebranch.ani'])
        self.assertEqual(mount, [153, 'passiveobject/character/fighter/animation/crazymounthandleft.ani', [5, 7, 0], False])
        self.assertEqual(sounds, ['TIE_VINE', 'TIE_VINE', 'CV_HIT_FIN'])

    def test_landing_and_removal(self):
        """蛛网落地改变贯穿力，炸弹经过受控移除产生原地爆炸。"""
        data = self.data['classes']['land']
        self.assertEqual(data[:3], [0, 1000, 'passiveobject/monster/spider/ani/slowwebland.ani'])
        self.assertEqual(data[3:8], [[255, 0, 0, 160], 30093, [0x111, 9], [15, 19, 0], [1, 1, 2]])
        self.assertGreater(data[8], 0)

    def test_derived_classes(self):
        """同一创建参数 2 分别传到原登记分支，地震和冰针的附层号符号相反。"""
        rows = {index: rest for index, *rest in self.data['classes']['derived']}
        self.assertEqual(rows[48051][0], [-1])
        self.assertEqual(rows[48051][2:5], [['TAU_CRASH', 'TAU_EQUAKE', 'TAU_STONEDROP'], [[15, 1500]], 0])
        self.assertEqual(rows[30039][2:5], [['DENDROID_DRIVE_02'], [], 0])
        self.assertEqual(rows[30059][0], [1])
        self.assertEqual(rows[30059][2:5], [['ICE_NIDDLE_HIT'], [], 0])
        self.assertEqual(rows[48055][2:5], [['G_ICEWAVE_MOVING', 'ICEWAVE_CREATE'], [], 0])
        # IceNiddleGroup.ani 共 13 × 80 + 5000 + 200 毫秒，按 16 毫秒步长取样。
        self.assertEqual(rows[48055][6], 6240)
        self.assertEqual(rows[48062][:3], [[1], 2, ['VOID']])
        self.assertLessEqual(rows[30029][5], 50)
        self.assertEqual(rows[30029][2:5], [['LOTUS_THRUST'], [], 0])

    def test_gas(self):
        """气体的攻击等级加创建者等级，时长与参数仍以原始创建值查询。"""
        from reference_active_status_exe import OriginalActiveStatus
        m = OriginalActiveStatus()
        modes = {48003: 2, 48019: 7, 48020: 8, 48021: 15, 48022: 5, 48023: 1, 48025: 1, 48058: 2}
        for index, slot in self.data['classes']['gas']:
            kind = modes.pop(index)
            self.assertEqual(slot['status'], kind)
            self.assertEqual(slot['level'], 55)
            vec = m.allocate(16)
            self.assertEqual(slot['duration'], m.call(0x938670, [kind, 5, 0, 0, 0]))
            m.call(0x9388c0, [kind, 5, 0, vec, 0])
            self.assertEqual(slot['parameters'], m.contents(vec))
        self.assertFalse(modes)

    def test_thunder(self):
        """构造分支从原工厂取，数值从受保护的原攻击数据取，另核验音效、地震和镜头。"""
        from reference_object_compiler import original_thunder
        from reference_passive_action import PassiveActionMachine
        for record in self.data['classes']['thunder']:
            index = record['index']
            if index == 48060:
                self.assertEqual(record['numbers'][0], 20)
                self.assertIn('FIRE_EXPLOSION_CREATE', record['sounds'])
                continue
            machine = PassiveActionMachine()
            start = machine.factory(index)
            # 分配之后的构造器调用前，第三个实参用 push imm8 给出。
            code = bytes(machine.cpu.mem_read(start, 38))
            call, = [n for n in range(len(code)-4) if code[n] == 0xe8 and
                     start + n + 5 + struct.unpack_from('<i', code, n+1)[0] == 0x5ef040]
            self.assertEqual(code[call-6], 0x6a)
            mode = code[call-5]
            installed = original_thunder(mode, record['level'], [40, 0, 0, 20, 120, 1, 10])
            for initial, value, actual in zip(record['initial'], installed, record['numbers'], strict=True):
                self.assertAlmostEqual(initial if value is None else value, actual, places=5)
            self.assertEqual(record['shakes'], 1)
            self.assertEqual(record['quake'], [15, 29, 10] if mode == 3 else None)
            self.assertEqual(record['sounds'].count('THUNDER_STRIKE'), 1)

    def test_classes(self):
        """48052 的 PTL 实际发射，8854 预警转落石，48049 仅递减一次。"""
        classes = self.data['classes']
        self.assertGreater(classes['emitted'], 0)
        self.assertEqual(classes['speed'], 110)
        self.assertEqual(classes['marker'], [95, 80, 0])
        self.assertEqual(classes['stone'], [95, 80, 450])
        self.assertEqual(classes['snow'], [[2, 375], [1, 380]])

    def test_appendage(self):
        """变速、跨来源删除、双属性到期、宿主延迟和二次感染期限。"""
        data = self.data['effects']
        self.assertEqual(data['changes'], dict(speed=[850, 425, 850], kinds=[0, 1], left=0))
        self.assertEqual(data['disease'], dict(damage=300, secondary=249, transfers=[1001, 1501]))

    def test_pull(self):
        """5.5 和 2.5 截断，近轴不动，失败的通行检查也会重新计时。"""
        data = self.data['effects']
        p = OriginalPosition()
        self.assertEqual(data['pull'], [None, p.pull(30), p.pull(30, False), p.pull(60), p.pull(880), None])
        self.assertEqual(p.pull(30), [15, 20, 7])
        self.assertEqual(p.checked, [15, 22])
        self.assertIsNone(p.pull(30, fixed=True))
        self.assertIsNone(p.checked)
        self.assertEqual(data['network'], [1, 2, 2, 0])

    def test_force(self):
        """8449 跟随召唤物。加速度使用原指令求值。探针还断言角色重力、受控端 HP、精神控制到期和换房清理。"""
        x = 120 - OriginalPosition().execute(0x4d9b30, 10, 110, 50, 100, 0)
        self.assertEqual(self.data['effects']['force'], dict(follow=[65, 0, 100],
                         points=[[x, 20, 45], [x, 0, 45]], blocked=[180, 60, 15], moved=[130, 60, 31]))

    def test_appendage_resources(self):
        """原包与目标包分别读目录，逐字节核对前层 IMG 和 CHANGE_MIND 的 WAV。"""
        client = load_sources()['client']
        key = filename_key(ROOT/'raw-exe/DNF.exe')
        for directory, pack, item in [
                ('ImagePacks2', 'sprite_common_commoneffect_status_effect.npk',
                 'sprite/common/commoneffect/status_effect/mindcontrol.img'),
                ('SoundPacks', 'sounds_effect.npk', 'sounds/effect/change_mind.wav')]:
            src = (client/directory/pack).read_bytes()
            dest = (ROOT/'dnf-client'/directory/('appendage_'+pack)).read_bytes()
            entries = read_index(io.BytesIO(dest), len(dest), key)
            self.assertEqual([e['path'].lower() for e in entries], [item])
            old, = [e for e in read_index(io.BytesIO(src), len(src), key) if e['path'].lower() == item]
            entry, = entries
            raw = dest[entry['offset']:entry['offset']+entry['bytes']]
            self.assertEqual(raw, src[old['offset']:old['offset']+old['bytes']])
            if item.endswith('.img'):
                parse_img(raw)
                self.assertEqual(hashlib.sha256(raw).hexdigest(),
                                 '8d643e3b9d3ce4850abcfa3560b2cf210a0e615cd40a315f56707255cf27ce0a')
            else:
                self.assertEqual(raw[:4], b'RIFF')

    def test_collision(self):
        """RedOilFlask 落地只创建一次子对象，受击开关独立，左向接触使用整个 Z 范围。"""
        from reference_world_exe import OriginalWorld
        from test_character_world import case
        original = OriginalWorld()
        # 原 +539 关闭的空图允许飞出；只有实际区域阻挡才应触发本探针的撞墙回调。
        self.assertTrue(original.can_place(case([-6, 60, 1], 1, 1, 100, False)))
        self.assertFalse(original.can_place(case([-6, 60, 1], 1, 1, 100, False, areas=[[0, 0, 224, 120]])))
        self.assertTrue(original.can_place(case([0, 60, 1], 1, 1, 100, False, areas=[[0, 0, 224, 120]])))
        self.assertEqual(self.data['effects']['collision'], dict(created=[9151], left=0,
                         flags=[False, False, True], contact=dict(origin=[66, 5, 12], size=[11, 10, 24])))

    def test_check_distance(self):
        """执行原 31 号检查，100、150 的双轴边界均为 100。高度、非活动对象和混乱分别验证。"""
        original = OriginalPosition()
        cases = [(100, 100, {}), (0, 101, {}), (101, 1, {}), (-100, -100, {}),
                 (0, 0, {'team': 200}), (0, 0, {'team': 0}), (0, 0, {'dead': True}),
                 (0, 0, {'team': 0, 'confused': True})]
        values = [bool(original.distance(x, y, **options)) for x, y, options in cases]
        self.assertEqual(values, [True, False, False, True, False, False, False, True])
        self.assertEqual(self.data['room']['nearby'], values)
        self.assertTrue(original.distance(1, 99, limits=(100, 1)))
        self.assertFalse(original.distance(0, 0, mask=0x21))
        self.assertFalse(original.distance(0, 0, mask=0x111, team=0, confused=True))

    def test_extra_trigger(self):
        """原开关与执行记录独立。额外动作缺席时跳过，已加载的第 4 槽启用后进入第 5 槽。"""
        self.assertEqual(OriginalPosition().trigger(), [1, 0, 0, 0, 1])
        self.assertEqual(self.data['room']['triggers'], [[0, 0], [10, 5]])

    def test_direction_and_history(self):
        """转向只读取受体的目标。碰撞对同一角色跳过重复命中，其他角色仍可接触。"""
        self.assertEqual(self.data['room']['direction'], [None, False, True])
        self.assertEqual(self.data['room']['hits'], [1, 0, 1])

    def test_removal(self):
        """石像只响应指定召唤物消失，使用离场前 XY。另验证最后一个图腾消失才回收对应光环。"""
        self.assertEqual(self.data['room']['removal'], [[8596, [151, 74, 0]]])

    def test_target_team(self):
        """两端创建归属是另一角色，控制端仍是原席位，目标队伍在两端一致。"""
        from reference_object_compiler import creation_direction
        parents = self.data['room']['parent']
        self.assertEqual(len(parents), 4)
        for row, value in zip(parents, (0, 1, 4, 5)):
            right = bool(creation_direction(1, value))
            self.assertEqual(creation_direction(0, value), int(value == 1))
            self.assertEqual(row, [[0x111, 10], 0xf000, [38 if value == 1 else 24, 0, 0],
                                   [7, 7], value, right, right])

    def test_warning(self):
        """模式二的附加数据固定 24 字节，标记在地面，子对象在高处。"""
        data = self.data['warning']
        body = struct.pack('<B6Hi2HBB3hI', 0, 0x111, 9, 0xffff, 0, 1, 48012, 2, 0xf000, 1, 0, 1, 140, 30, 0, 24)
        body += struct.pack('<Hi3hBBhIfHB', 48045, 50, 140, 30, 400, 0, 4, 100, 0, 1., 0, 0)
        self.assertEqual(bytes(data['marker']), body)
        self.assertEqual(bytes(data['packet'])[-7:], struct.pack('<HBf', 0, 1, 1.))
        marker, flight, position = data['shooting']
        head = struct.pack('<B6Hi2HBB3hI', 0, 0x111, 9, 0xffff, 0, 1, 48012,
                           2, 0xf000, 1, 0, 0, 140, 30, 0, 127)
        head += struct.pack('<Hi3hBBhIf', 48030, 50, -360, 30, 400, 1, 1, 100, 0, 1.)
        template = bytearray(103)
        struct.pack_into('<3H6i', template, 12, 1, 0, 1, 500, 1000, 0, 0, -400, -800)
        struct.pack_into('<2i', template, 95, 100, 100)
        self.assertEqual(bytes(marker), head + template + bytes(3))
        self.assertEqual(bytes(flight)[-7:], struct.pack('<HBf', 0, 1, 1.))
        # 直接执行 93D260 的单精度比例与截断，避免把世界坐标当成连续浮点数。
        from reference_particle import OriginalParticle
        struct.pack_into('<3i', template, 0, -360, 30, 400)
        self.assertEqual(tuple(position), OriginalParticle().motion(template, 100)[:3])
        self.assertGreater(data['act'], 0)
        self.assertEqual((data['child'], data['position']), (48045, [140, 30, 400]))
        self.assertEqual(bytes(data['end']), struct.pack('<2H', 0xf000, 1))


if __name__ == '__main__':
    unittest.main()
