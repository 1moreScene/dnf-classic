"""使用临时服务端、完整角色输入和原包正文检查声音边界。"""
from viewport import INSET
import json
import os
import re
import shutil
import mysql_database
import struct
import subprocess
import unittest
from contextlib import closing

import test_characters as characters
from test_town_presence import enter_street
from reference_npk import filename_key, read_index, sha256
from reference_physics_exe import OriginalPhysics
from test_characters import ROOT, CLIENT
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_FPCW)
from version_manifest import load_sources

OUTPUT = ROOT / 'artifacts/review-sound'


def tick(ms):
    """只推进场景时钟，不移动指针。"""
    return dict(type='tick', milliseconds=ms)


def checkpoint(name):
    """在同一场景中保留命令序列和业务状态。"""
    return dict(type='checkpoint', name=name)


def sounds(state):
    """保留停组事件以便检查结束音的顺序。"""
    return [c['Play']['tag'] if 'Play' in c else c for c in state['audio']['commands']]


class Review(unittest.TestCase):
    """仅借用临时账号和回放工具，不继承既有测试。"""
    setUp = characters.CharacterTests.setUp
    tearDown = characters.CharacterTests.tearDown
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui

    def route(self, to_map, level=2):
        """让角色经真实门区到达西侧引导或东侧选图。"""
        peer = self.peer()
        peer.roster()
        peer.create('音效边界')
        peer.close()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            db.execute('UPDATE characters SET level=?', (level,))
            db.commit()
        wait = dict(type='wait_server')
        events = [wait, dict(type='key', key='Enter'), wait]
        path = [('Right', 3420), ('Right', 2860)] if to_map else [('Left', 3460)]
        events += enter_street()
        for direction, ms in [('Down', 600)] + path:
            key = 'Arrow' + direction
            events.extend([dict(type='key_state', key=key, down=True), tick(ms),
                           dict(type='key_state', key=key, down=False), wait])
        return events

    def test_town_steps(self):
        """普通街景持续走、转向、停止，重绘期间同一角色只启停一次第零组。"""
        peer = self.peer()
        peer.roster()
        peer.create('城镇脚步')
        peer.close()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=2')
        wait = dict(type='wait_server')
        events = [wait, dict(type='key', key='Enter'), wait] + enter_street()
        down = dict(type='key_state', key='ArrowRight', down=True)
        result, _ = self.ui(events + [checkpoint('idle'), down, *([tick(40)]*4),
            dict(down, key='ArrowDown'), tick(40), checkpoint('moving'),
            dict(down, down=False), dict(down, key='ArrowDown', down=False), *([tick(40)]*6)])
        points = result['checkpoints']
        group = {'Object': [result['town']['entry']['actor_id'], 0]}
        start = len(points['idle']['audio']['commands'])
        steps = points['moving']['audio']['commands'][start:]
        self.assertEqual([c['Play']['tag'] for c in steps if c.get('Play',{}).get('group') == group],
                         ['WALK_STONE_LOOP'])
        self.assertNotIn({'Stop': group}, steps)
        self.assertEqual(result['audio']['commands'][start:].count({'Stop': group}), 1)

    def test_stormpass_steps(self):
        """魔法师实际离开斯顿雪域的房间，同一个虚拟角色跨区域从石地切为雪地。"""
        peer = self.peer()
        peer.roster()
        peer.create('雪域脚步', 3)
        peer.close()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=50')
            db.execute('REPLACE INTO character_area SELECT character_id,5,0,100,200,4 FROM characters')
        wait = dict(type='wait_server')
        down = dict(type='key_state', key='ArrowDown', down=True)
        events = [wait, dict(type='key', key='Enter'), wait, down, tick(40), tick(40), checkpoint('gate'),
                  tick(550), dict(down, down=False), wait, tick(6000), tick(40), checkpoint('street'),
                  down, tick(40), tick(40), dict(down, down=False), tick(40), tick(40)]
        result, _ = self.ui(events)
        for point, area, tag in [(result['checkpoints']['gate'], 1, 'WALK_STONE_LOOP'),
                                  (result, 0, 'R_WALK_SNOW_LOOP')]:
            entry = point['town']['entry']
            self.assertEqual((entry['town'], entry['area']), (5, area))
            group = {'Object': [entry['actor_id'], 0]}
            self.assertEqual([c['Play']['tag'] for c in point['audio']['commands']
                              if c.get('Play',{}).get('group') == group], [tag])
        self.assertIn({'Stop': group}, result['audio']['commands'])

    def test_stationary_map(self):
        """开场期间尝试点击，之后保持指针静止跨过原版的时间门槛。"""
        click = dict(type='click', control='worldmap-dungeon-1')
        result, _ = self.ui(self.route(True) + [
            click, tick(1099), checkpoint('early'), tick(1), checkpoint('ready'),
            # 再次点击已选项会提交进图请求，取消音效需要在提交之前检查。
            tick(80), click, checkpoint('selected'), dict(type='key', key='Escape')])
        points = result['checkpoints']
        self.assertEqual(points['early']['worldmap']['selected'], 0)
        self.assertNotIn('MOUSE_OVER', sounds(points['early']))
        self.assertEqual(sounds(points['ready'])[-1], 'MOUSE_OVER')
        self.assertEqual(points['selected']['worldmap']['selected'], 1)
        self.assertEqual(sounds(result)[-4:], ['MAP_APPEAR', 'MOUSE_OVER', 'MAP_MOUSEOVER', 'MAP_DISAPPEAR'])

    def test_dialog(self):
        """按空格提前展开，重建和超时不能再播一次提示音。"""
        result, image = self.ui(self.route(False) + [tick(90), checkpoint('partial'),
            dict(type='key', key='Space'), checkpoint('expanded'), tick(5000)])
        OUTPUT.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(image, OUTPUT / 'linus.png')
        # 直接读取标题和正文的 push 参数，按原始 RGBA 字节对照 PNG 实色笔画。
        cpu = OriginalPhysics().cpu
        _, _, rows = characters.png(image)
        for address, x, y, width, height in [(0xa0e971, 189, 56, 228, 17),
                                             (0xa1285d, 190, 90, 400, 20)]:
            self.assertEqual(cpu.mem_read(address, 1), b'\x68')
            rgba = bytes(cpu.mem_read(address + 1, 4))
            self.assertEqual(rgba[3], 255)
            self.assertTrue(any(row[i:i + 3] == rgba[:3] for row in rows[y:y + height]
                                for i in range((INSET + x) * 3, (INSET + x + width) * 3, 3)))
        points = result['checkpoints']
        self.assertFalse(points['partial']['game_ui']['npc_dialog']['complete'])
        self.assertTrue(points['expanded']['game_ui']['npc_dialog']['complete'])
        stopped = {'Stop': {'Object': [result['town']['entry']['actor_id'], 0]}}
        self.assertEqual(sounds(points['partial'])[-2:], ['WRITE_CHAR_LOOP', stopped])
        self.assertEqual(sounds(result), sounds(points['expanded']))
        self.assertEqual(sounds(result)[-4:], ['WRITE_CHAR_LOOP', stopped,
                                              {'Stop': {'Object': [65535, 5]}}, 'LETTER_FADE_IN_01'])

    def test_locked_map(self):
        """等级不足时仍进入选图处理函数，点击声音随尝试产生，实际选择保持不变。"""
        result, _ = self.ui(self.route(True, 1) + [tick(1100),
            dict(type='click', control='worldmap-dungeon-1'), tick(20)])
        self.assertEqual(result['worldmap']['selected'], 0)
        self.assertEqual(sounds(result)[-3:], ['MAP_APPEAR', 'MOUSE_OVER', 'MAP_MOUSEOVER'])

    def test_cancel(self):
        """尚在逐字显示就关闭时，只停组。"""
        result, _ = self.ui(self.route(False) + [tick(50), dict(type='key', key='Escape'), tick(5000)])
        self.assertIsNone(result['game_ui']['npc_dialog'])
        stopped = {'Stop': {'Object': [result['town']['entry']['actor_id'], 0]}}
        self.assertEqual(sounds(result)[-3:], ['WRITE_CHAR_LOOP', stopped, {'Stop': {'Object': [65535, 5]}}])


class Resources(unittest.TestCase):
    """独立读取资源和动作输出。"""
    def test_mixer(self):
        """仅运行新增用例，逐项对照原始起播基值、移动后音量与声像的计算指令。"""
        result = subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-client',
                                '--lib', 'audio::tests::review_', '--', '--nocapture'],
                                cwd=ROOT, capture_output=True, timeout=240)
        self.assertEqual(result.returncode, 0, (result.stderr + result.stdout).decode('utf8', 'replace')[-2000:])
        rows = json.loads(re.search(rb'spatial_levels=(\[\[.*?\]\])', result.stdout)[1])
        vm = OriginalPhysics()
        cpu = vm.cpu
        cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        cpu.reg_write(UC_X86_REG_EBP, 0x200f000)
        cpu.reg_write(UC_X86_REG_ESP, 0x200e000)
        cpu.reg_write(UC_X86_REG_EDI, vm.obj)

        def segment(start, end, address, value):
            """直接提供标签修正或有符号距离，停在送给 FMOD 之前。"""
            cpu.reg_write(UC_X86_REG_ESI, address)
            cpu.reg_write(UC_X86_REG_EAX, value & 0xffffffff)
            cpu.emu_start(start, end, count=1000)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), end)
            return cpu.reg_read(UC_X86_REG_EAX)

        checks = []
        for initial, current, volume, adjust, base, value, pan in rows:
            vm.write_i(vm.obj + 0x1a7c, (volume - 100) * 100)
            vm.write_i(vm.obj + 0x44, initial)
            segment(0xbe8d75, 0xbe8dba, vm.obj, adjust)
            original = vm.read_i(vm.obj + 0x24)
            actual = segment(0xbe9178, 0xbe91b6, vm.obj + 0x1c, current)
            # 两条越界路径使用不同的导入调用点，在分支之前取有符号返回值。
            stereo = segment(0xbe91c7, 0xbe91e7, vm.obj + 0x1c, 0)
            if stereo >= 2 ** 31:
                stereo -= 2 ** 32
            self.assertEqual((base, value, pan), (original, actual, max(-255, min(stereo, 255))),
                             (initial, current, volume, adjust))
            checks.append([initial, current, volume, adjust, base, value, pan])
        self.assertEqual(len(checks), 180)
        OUTPUT.mkdir(parents=True, exist_ok=True)
        (OUTPUT / 'spatial.json').write_text(json.dumps(checks), encoding='utf8')

    def test_native_footsteps(self):
        """执行 4B338E 的区域分支到 +118，并对照 93F950 对各画质和阴影的处理。"""
        vm = OriginalPhysics()
        cpu = vm.cpu
        stack = 0x20f0000
        vm.write_i(vm.obj, vm.table)
        vm.write_i(vm.table + 0x118, vm.stop)
        vm.write_i(0x108bdd8, vm.owner)
        vm.write_i(vm.owner + 0x24, vm.vector)
        vm.write_i(vm.vector + 0x80, vm.owner_table)
        for town in range(1, 9):
            for area in (0, 1, 2):
                vm.write_i(vm.vector + 0x7c, town)
                vm.write_i(vm.owner_table, area)
                cpu.reg_write(UC_X86_REG_ESI, vm.obj)
                cpu.reg_write(UC_X86_REG_ESP, stack)
                cpu.emu_start(0x4b338e, vm.stop, count=40)
                self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), vm.stop)
                address, group, delay, flags = struct.unpack('<4I', cpu.mem_read(stack - 16, 16))
                tag = bytes(cpu.mem_read(address, 48)).decode('utf-16le').split(chr(0))[0]
                expected = 'R_WALK_SNOW_LOOP' if town == 5 and area != 1 else 'WALK_STONE_LOOP'
                self.assertEqual((tag, group, delay, flags), (expected, 0, 0, 0))
        vm.write_i(vm.vector + 0x40, vm.table)
        for grade in range(4):
            for shadow in range(3):
                vm.write_i(0x114f90c, grade)
                vm.write_i(vm.table + 0x210, shadow)
                cpu.reg_write(UC_X86_REG_ECX, vm.obj - 0x10a060)
                cpu.mem_write(stack, struct.pack('<II', vm.stop, vm.vector))
                cpu.reg_write(UC_X86_REG_ESP, stack)
                cpu.emu_start(0x93f950, vm.stop, count=40)
                self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), vm.stop)
                self.assertEqual(vm.read_i(0x1163498), 0 if shadow == 1 and grade != 2 else shadow)

    def test_run(self):
        """实际双击右键进入奔跑，按职业构造值核对第 16 组。"""
        OUTPUT.mkdir(parents=True, exist_ok=True)
        events = OUTPUT / 'run.json'
        down = dict(type='key_state', key='ArrowRight', down=True)
        up = dict(down, down=False)
        events.write_text(json.dumps([tick(16), down, tick(16), tick(16), up, tick(16), down]
                                     + [tick(16)] * 12 + [checkpoint('run'), up] + [tick(16)] * 15))
        for job in range(6):
            report = json.loads(subprocess.check_output([CLIENT, '--action-test', '--job', str(job),
                                '--events', events, '--inspect'], cwd=ROOT, timeout=40))
            self.assertEqual(report['checkpoints']['run']['state'], 11)
            commands = report['audio']['commands']
            run = [c['Play'] for c in commands if c.get('Play', {}).get('group') == {'Object': [0, 16]}]
            self.assertEqual(len(run), int(job != 3))
            self.assertEqual(commands[-1], {'Stop': {'Object': [0, 16]}})

    def test_dialog_sources(self):
        """独立解包确认授权替代的正文和原版写字音，另由 Rust 工具校验目录。"""
        pack = 'SoundPacks/sounds_ui.npk'
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        output = ROOT / 'dnf-client'
        names = ['sounds/ui/write_char.wav', 'sounds/ui/letter_fade_in.wav']

        def entries(path):
            """只读取两个目标样本的实际正文。"""
            data = {}
            with path.open('rb') as stream:
                for item in read_index(stream, path.stat().st_size, key):
                    name = item['path'].lower()
                    if name in names:
                        stream.seek(item['offset'])
                        data[name] = stream.read(item['bytes'])
            return data

        actual = entries(output / pack)
        self.assertCountEqual(actual, names)
        self.assertEqual(actual, entries(load_sources()['client'] / pack))
        tool = CLIENT.with_name('npk-tool' + CLIENT.suffix)
        index = json.loads(subprocess.check_output([tool, 'list', output / pack]))
        self.assertTrue(set(names) <= {item['path'].lower() for item in index})
        if os.name == 'nt':
            self.assertEqual(sha256(output / 'Fonts/MSungPRC-Xbold.otf'),
                             'd36f6a0b75f77a139e35a9a07b8602a2205719971ad35cb382e01bfbec422c02')

    def test_line_pitch(self):
        """按原初始化参数和指定字体实测的 abcB 在隔离 CPU 执行 BA7D30。"""
        # 非 Windows 不安装该字体，原版行距指令仍以仓库中的 GDI 实测记录验证。
        metrics = 'dnf-client/npc-dialog-font.json' if os.name == 'nt' else 'docs/resources/evidence/npc-dialog-font.json'
        profile = json.loads((ROOT / metrics).read_text(encoding='utf8'))
        vm = OriginalPhysics()
        cpu = vm.cpu
        self.assertEqual(cpu.mem_read(0x40d597, 2), bytes([0x6a, profile['height']]))
        cpu.mem_write(vm.obj + 0x2d, bytes([profile['max_abc_b'] + 2]))
        cpu.mem_write(vm.obj + 0x34, bytes(cpu.mem_read(0x40d58e, 4)))
        cpu.reg_write(UC_X86_REG_ECX, vm.obj)
        cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        cpu.reg_write(UC_X86_REG_ESP, 0x200f000)
        vm.write_i(0x200f000, vm.stop)
        cpu.emu_start(vm.read_i(0xee5e9c + 0x18), vm.stop, count=500)
        self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), vm.stop)
        self.assertEqual(cpu.reg_read(UC_X86_REG_EAX), 14)
        gap = struct.unpack('<B', cpu.mem_read(0xa147da, 1))[0]
        self.assertEqual(cpu.reg_read(UC_X86_REG_EAX) + gap, 17)


if __name__ == '__main__':
    unittest.main()
