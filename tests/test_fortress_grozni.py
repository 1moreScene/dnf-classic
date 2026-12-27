"""原版 ACT 取值、同触发器重复派发和绿都格罗兹尼十种怪物的自然 AI 与原攻击槽。"""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP
from reference_passive_action import PassiveActionMachine

ROOT = Path(__file__).resolve().parents[1]
# 地图、原行、MOB、[attack action] 数量。只选一只同种实例隔离验证，不替换 AI。
ROWS = [
    (11201, 0, 61320, 1), (11202, 1, 61321, 2), (11207, 1, 56302, 9),
    (11208, 0, 61325, 2), (11209, 0, 61304, 1), (11211, 0, 61307, 1),
    (11217, 3, 61328, 6), (11218, 0, 61202, 1), (11218, 4, 56034, 11),
    (11218, 6, 61323, 2),
]


class Grozni(unittest.TestCase):
    """只使用固定版本客户端及项目离线测试。"""

    def test_factories(self):
        """从原客户端的工厂逐项核对十只怪物和十五种技能物件的实际构造器。"""
        from test_monster_slot_evidence import Constructors, dispatch
        from unicorn import UC_HOOK_CODE
        image = Constructors()
        for _, _, index, _ in ROWS:
            self.assertEqual(dispatch(image, index),
                             ['CNAIMonster', '7acf30', 'df48a4', '7ad8a0', '7ad0c0', '7ab4a0'], index)
        image.cpu.hook_add(UC_HOOK_CODE, image.dispatch, begin=0x610710, end=0x61a03c)
        for index in (8004, 8007, 8024, 8025, 8026, 8028, 8035, 8036, 8059, 8060,
                      8416, 8417, 8418, 8419, 8700):
            image.selected = None
            image.call(0x610710, 0, index, 0)
            self.assertEqual(image.selected, (0x610bd3, 0x439ea0), index)

    def test_custom(self):
        """实际运行两类 CUSTOM 入口及其 AE34A0，隔离随机源，保留原取余和游标。"""
        for monster, low, high in [(True, 0, 3), (False, 4, 7)]:
            for draw in range(4):
                m = PassiveActionMachine()
                if monster:
                    m.write(m.obj, 0xdf48a4)
                row = m.obj + 0x10000
                ptr = row + 0x100
                frame = row + 0x1000
                m.write(row + 0x28, ptr, ptr + 12)
                m.write(ptr, 1, low, high)
                m.write(frame - 0x7c, 0)
                m.write(frame - 0x24, m.action, m.obj)
                m.stub(0x92b830, 0, result=draw)
                for reg, value in [(UC_X86_REG_ESI, row), (UC_X86_REG_EDI, m.obj),
                                   (UC_X86_REG_ESP, m.stack), (UC_X86_REG_EBP, frame)]:
                    m.cpu.reg_write(reg, value)
                if monster:
                    m.cpu.reg_write(UC_X86_REG_EBX, m.obj)
                    m.run(0x514b62, 0x514b78)
                    m.run(0xaed638, 0xaed655)
                else:
                    m.run(0xaeda81, 0xaedaa1)
                self.assertEqual(m.read(frame + 8), 17 if monster else 2)
                self.assertEqual(m.read(frame - 0x44), low + draw % (high - low))
                self.assertEqual(m.read(frame - 0x7c), 3)

    def test_creation_numbers(self):
        """覆盖来回端点、负坐标、最大合法值和上限回绕。"""
        for a, b in [(8000, 8005), (-400, 400), (150, -150)]:
            for draw in (0, abs(a - b) - 1, abs(a - b)):
                m = PassiveActionMachine()
                row = m.obj + 0x10000
                ptr, cursor = row + 0x100, row + 0x200
                m.write(row + 0x28, ptr, ptr + 12)
                m.write(ptr, 1, a, b)
                m.write(cursor, 0)
                m.stub(0x92b830, 0, result=draw)
                value = m.call(0xae34a0, m.action, row, cursor)
                self.assertEqual(value, (min(a, b) + draw % abs(a - b)) & 0xffffffff)
                self.assertEqual(m.read(cursor), 3)

    @staticmethod
    def block(m, offset, records):
        """以原 1Ch 组、34h 指令和 +28 整数表构造一组触发器或行为。"""
        base = m.obj + 0x11000 + (offset - 0x90) * 0x100
        cursor = base + 0x2000
        m.write(m.action + offset, base, base + 0x1c)
        m.write(base + 4, cursor, cursor + len(records) * 0x34)
        m.write(base + 0x18, 1)
        for code, *values in records:
            m.write(cursor, code)
            ptr = cursor + 0x2000
            m.write(cursor + 0x28, ptr, ptr + 4 * len(values))
            m.write(ptr, *values)
            cursor += 0x34

    def test_empty_motion_enter(self):
        """AE6250 在主动画为空时仍派发 ON SET ACTION，只有控制席进入 AFDB50。"""
        for owner in (False, True):
            m = PassiveActionMachine()
            m.write(m.action + 0x20, 0)
            m.write(0x10dc134, int(owner))
            m.write(m.obj + 0x158, 1)
            self.block(m, 0x90, [(0xd,), (0, 0, 0, 0)])
            m.stub(0xafdb50, 4, 4)
            m.call(0xae6250, m.action)
            dispatched = [args[-1] for pc, _, args in m.log if pc == 0xafdb50]
            self.assertEqual(dispatched, [0] if owner else [])

    def test_three_behaviors(self):
        """同一触发器三次 DO BEHAVIOR ME 0，原派发入口应给出三份相同的 33h。"""
        m = PassiveActionMachine()
        m.write(0x10dc134, 1)
        m.write(m.obj + 0x158, 1)
        self.block(m, 0x90, [(0, 0, 0, 0)] * 3)
        self.block(m, 0xa0, [(0x12, 10, 0, 0, 11)])
        m.call(0xae4fa0, m.action, 0)
        self.assertEqual(m.packet, [0x33, 1, 0xf001, 7, 0, 0, 0, 0, 1, 0xf001, 7,
                                    5, 2, 0xf001, 7, 2, 0] * 3)

    def test_combat(self):
        """分别运行自然 AI、六组距离和种子、每个原攻击槽左右朝向以及实战双席。"""
        cases = [[61, room, row, mob, 56, 3 if mob == 61328 else 0] for room, row, mob, _ in ROWS]
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / 'cases.json').write_text(json.dumps(cases))
            subprocess.run(['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
                            'test', '--locked', '--offline', '-p', 'dnf-game', '--lib', '--',
                            '--include-ignored', 'grozni', 'monster_action_audit',
                            'monster_act_index_range', 'monster_salvo_conditionals'],
                           cwd=ROOT, check=True,
                           env=dict(os.environ, MONSTER_AUDIT=tmp, UNDERFOOT_PROBES='1'))
            reports = [json.loads(line) for line in (Path(tmp) / 'combat.jsonl').read_text().splitlines()]
        self.assertEqual([r['case'] for r in reports], cases)
        self.check_attacks(reports)

    def check_attacks(self, reports):
        """逐槽核对回放结果，区分命中触发和无需命中的直接创建。"""
        for (_, _, mob, count), r in zip(ROWS, reports, strict=True):
            with self.subTest(mob=mob):
                self.assertNotIn('error', r)
                self.assertEqual([s['slot'] for s in r['slots']], list(range(count)))
                self.assertTrue(any(p['states'] for p in [r['natural'], *r['probes']])
                                or r['natural']['objects'])
                for slot in r['slots']:
                    self.assertEqual(len(slot['plays']), 2)
                    for p in slot['plays']:
                        self.assertTrue(p['exited'], slot)
                        objects = [o[0] for o in p['objects']]
                        expected = {(61321, 1): [8059], (56302, 3): [8060], (61304, 0): [8004],
                                    (61307, 0): [8007], (61328, 0): [8024], (61328, 1): [8026],
                                    (61328, 2): [8028], (61328, 5): [8035] * 15,
                                    (56034, 0): [8700], (56034, 6): [8418], (56034, 7): [8419]}
                        key = mob, slot['slot']
                        if key in expected:
                            self.assertEqual(objects, expected[key])
                        if mob == 56034 and slot['slot'] in range(1, 6):
                            self.assertEqual(len(objects), 3 if slot['slot'] == 3 else 5)
                            self.assertTrue(set(objects) <= {8416, 8417})
                        if key == (56034, 9):
                            self.assertEqual(len(objects), 24)
                            self.assertEqual(objects.count(8700), 4)
                            self.assertEqual(objects[-6:], [8418, 8419] * 3)


if __name__ == '__main__':
    unittest.main()
