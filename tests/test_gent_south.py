"""根特南门五种原生摆放、物件工厂和动作时序的复核。"""
from collections import Counter
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from test_monster_slot_evidence import Constructors, dispatch
from test_antberr import CARGO
from reference_passive_action import PassiveActionMachine
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)

ROOT = Path(__file__).resolve().parents[1]
CASES = [
    [82, 10021, 2, 61710, 63, 3], [82, 10019, 3, 56714, 60, 0],
    [82, 10073, 3, 61712, 63, 3], [82, 10073, 0, 61495, 60, 0],
    [82, 10076, 1, 56502, 60, 0],
]


def replay(package, *args, **env):
    """从正式库测试入口加载当前客户端归档和原图。"""
    subprocess.run(CARGO + ['-p', package, '--lib', '--', *args, '--test-threads=1'],
                   cwd=ROOT, env={**os.environ, **env}, check=True)


class GentSouth(unittest.TestCase):
    """原指令与当前实现分开运行，避免只检查脚本中写出的声明。"""

    def test_dispatch(self):
        """从 7C22C0 和 610710 核实实际构造器。"""
        image = Constructors()
        for _, _, _, index, *_ in CASES:
            self.assertEqual(dispatch(image, index)[:4],
                             ['CNAIMonster', '7acf30', 'df48a4', '7ad8a0'], index)
        # 610BD3 的归档查询只返回“存在”，通用分支继续执行到真正创建对象。
        image.cpu.mem_write(0x439EA0, b'\xb8\x01\x00\x00\x00\xc2\x04\x00')
        image.cpu.hook_add(UC_HOOK_CODE, image.dispatch, begin=0x610710, end=0x610BD2)
        image.cpu.hook_add(UC_HOOK_CODE, image.dispatch, begin=0x610BD8, end=0x61A03C)
        for ctor, ids in [
            (0x5FDDB0, [21031, 21032]),
            (0x5EEDC0, [1070, 22239, 40002]),
            (0x5EDFF0, [8030, 8171, 8177, 8191, 8192, 8332, 8614, 8700, 8848, 8849]),
        ]:
            for index in ids:
                image.selected = None
                image.call(0x610710, 0, index, 0)
                self.assertEqual(image.selected[1], ctor, index)

    def test_earth_break(self):
        """保留 CNEarthBreak 的装配和回收分支，记录翻转、附层和注销的原始参数。"""
        m = PassiveActionMachine()
        m.write(m.obj, 0xD7781C)
        m.write(m.obj + 0xEC, m.action)
        m.stub(0x4BA080, 1, 1)
        m.stub(0x4A8C30, 10, 10)
        m.call(0x64E050, m.obj)
        self.assertEqual(m.log, [(0x4BA080, m.action, [3])])
        m.write(m.obj + 0xF4, m.slots, m.slots+8)
        m.write(m.slots, m.custom, m.last)
        m.log.clear()
        m.call(0x64E050, m.obj)
        self.assertEqual(m.log, [(0x4A8C30, m.obj, [n, ani]+[0]*7+[1])
                                 for n, ani in [(1, m.custom), (2, m.last)]])
        m.write(m.obj+0xD8, m.action)
        m.stub(0x4AAE90, 0)
        remove = m.read(0xD7781C + 0x170)
        m.stub(remove, 1, 1)
        for flags in (0, 0x20):
            m.log.clear()
            m.write(m.action+0x168, flags)
            m.call(m.read(0xD7781C + 0x194), m.obj)
            self.assertEqual(m.log, [(0x4AAE90, m.obj, [])] +
                             ([(remove, m.obj, [0])] if flags else []))

    def test_homing(self):
        """运行 522C60 到 4AAF80，保留原 +198 取创建者以及追踪目标 +110 的写入。"""
        m = PassiveActionMachine()
        m.write(m.obj + 0xc8, m.slots)
        m.write(m.obj + 0x528, m.custom)
        m.write(m.custom, 0xdf48a4)
        m.write(m.slots + 0x74, m.obj)
        m.write(m.slots + 0xf4, 1, 1)
        m.stub(0xbc3b90, 0)
        m.stub(0x5227b0, 2, 2)
        m.stub(m.read(0xd4cb04 + 0x60), 0, result=m.action)
        m.stub(0x7ab3f0, 0, result=m.last)
        m.call(0x522c60, m.slots, 1)
        self.assertEqual(m.log[-1], (0x7ab3f0, m.custom, []))
        self.assertEqual(m.read(m.slots + 0x110), m.last)

    def test_particle_end(self):
        """运行 PTL 的到期分支和 OBJ 的真实虚表，检查到期同帧的 ACT 与注销先后。"""
        for elapsed, controller in [(4999, True), (5000, True), (5040, False)]:
            m = PassiveActionMachine()
            particle, movement = m.custom, m.slots
            m.write(particle, particle+0x400)
            m.write(particle+0x434, 0x4A23F0)
            m.write(particle+0x5D, 5000)
            m.write(particle+0xB0, 1)
            m.stub(0xBC3B90, 0, result=elapsed)
            m.stub(0x402180, 0, result=5000)
            m.cpu.reg_write(UC_X86_REG_ECX, particle)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.run(0x93D260, 0x93D2B7)
            self.assertEqual(m.read(particle + 0xB0), int(elapsed < 5000))
            m.write(m.obj+0xC8, movement)
            m.write(movement+0x78, particle)
            m.write(m.obj+0xD8, m.action)
            m.write(m.obj+0xE0, m.obj+0xE0)
            m.write(m.obj+0x7E4, 1)
            m.stub(0xAD8290, 1)
            m.stub(0xAE7840, 0)
            m.stub(0x4FD180, 0)
            m.stub(0x4AAB70, 0)
            m.stub(0x4A8E70, 0, result=int(controller))
            remove = m.read(0xD4CB04+0x170)
            m.stub(remove, 1, 1)
            m.write(m.stack, 2)
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.log.clear()
            m.run(0x4A8A3B, 0x4A8B7B)
            self.assertEqual([pc for pc, _, _ in m.log],
                             [0xAD8290, 0xAE7840, 0x4FD180, 0x4AAB70, 0x4A8E70] +
                             ([remove] if controller and elapsed >= 5000 else []))

    def test_speech(self):
        """执行 AE4B23 的权重选择，保留 +568 的实际调用和 539A70 的气泡参数。"""
        for draw, selected in [(0, 0), (9, 0), (10, 1), (19, 1), (20, None), (99, None)]:
            m = PassiveActionMachine()
            m.write(m.obj, 0xDF48A4)
            m.write(m.action+0x64, m.slots, m.slots+0x28)
            m.write(m.slots+4, m.custom, m.custom+0x38)
            m.write(m.slots+0x14, m.last, m.last+8)
            m.write(m.slots+0x24, 20)
            m.write(m.last, 10, 10)
            for i in range(2):
                m.write(m.custom+0x1c*i+0x18, 7)
            m.stub(0x92B830, 0, 1, result=draw)
            m.stub(0xC5BA03, 0, 5, result=m.obj)
            m.stub(m.read(0xDF48A4 + 0x50), 0, result=m.obj+0x9000)
            m.stub(0x539A70, 4, 4)
            for _ in range(2):
                m.write(m.stack-4, m.action, 0, m.stop, 0, 0)
                m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                m.cpu.reg_write(UC_X86_REG_EBX, 0)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack-0x20)
                m.run(0xAE4B23, m.stop)
            messages = [args for pc, _, args in m.log if pc == 0x539A70]
            expected = [] if selected is None else [[m.custom+0x1c*selected+4, 0, 0xffffffff, 0]]
            self.assertEqual(messages, expected, draw)
            self.assertEqual(m.read(m.slots+0x20), int(selected is not None))
            self.assertEqual(sum(pc == 0x92B830 for pc, _, _ in m.log),
                             2 if selected is None else 1)

    def test_battle(self):
        """逐帧核对攻击、末动作及观察席的实际物件。"""
        replay('dnf-game', 'gent_south', 'monster_salvo_grab_upper', 'last_actions_peer_death')

    def test_pixels(self):
        """根特南门原图的双向地裂、缩放和裁剪。"""
        replay('dnf-client', 'gent_south_earth_break_pixels')

    def test_slots(self):
        """每种摆放执行自然选招和原槽左右两种朝向。"""
        with tempfile.TemporaryDirectory() as folder:
            base = Path(folder)
            (base / 'cases.json').write_text(json.dumps(CASES))
            replay('dnf-game', '--ignored', 'monster_action_audit', MONSTER_AUDIT=folder)
            rows = [json.loads(line) for line in (base / 'combat.jsonl').read_text().splitlines()]
            self.assertEqual([row['case'] for row in rows], CASES)
            choices = {61710: {0, 1, 2, 7, 8}, 56714: {2, 3}, 61712: {2, 3},
                       61495: {0}, 56502: {0, 1}}
            for row in rows:
                monster = row['case'][3]
                states = set(row['natural']['states'])
                self.assertTrue(states and states <= choices[monster], (row['case'], states))
                for slot in row['slots']:
                    self.assertEqual(len(slot['plays']), 2)
                    self.assertTrue(slot['body'])
                    key = monster, slot['slot']
                    for play in slot['plays']:
                        inactive = key in {(61710, 3), (61710, 7), (61710, 8), (61495, 1)}
                        self.assertEqual(play['attack_boxes'], not inactive, key)
                        if monster == 61710 and slot['slot'] in (1, 2, 7, 8):
                            axis = int(slot['slot'] in (7, 8))
                            self.assertGreater(play['delta'][axis], 0, key)
                            self.assertEqual(play['delta'][1-axis], 0, key)
                        if monster == 61710 and slot['slot'] in (4, 5, 9, 10):
                            self.assertGreater(play['graphics'], 0, key)
                        if key == (61710, 9):
                            self.assertEqual(play['last_actions'], [8614] * 4)
            self.assertEqual([len(row['slots']) for row in rows], [11, 4, 4, 2, 2])
            expected = {
                (61710, 0): {8177: 16}, (61710, 4): {48012: 9, 8192: 9},
                (61710, 5): {8191: 1, 8171: 4}, (61710, 6): {8700: 1},
                (61710, 9): {8614: 4}, (61710, 10): {8191: 1, 48012: 7, 8192: 7},
                (61712, 2): {21031: 1, 21032: 1}, (56714, 2): {21031: 1, 21032: 1},
                (56502, 0): {8332: 1}, (56502, 1): {8848: 1},
            }
            for row in rows:
                for slot in row['slots']:
                    key = row['case'][3], slot['slot']
                    for play in slot['plays']:
                        counts = Counter(obj[0] for obj in play['objects'])
                        for index, count in expected.get(key, {}).items():
                            self.assertEqual(counts[index], count, (key, counts))


if __name__ == '__main__':
    unittest.main()
