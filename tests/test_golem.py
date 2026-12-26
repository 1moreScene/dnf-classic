"""石巨人塔的房间范围、注销通知和受击倍率。"""
import unittest
from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_EBP, UC_X86_REG_EIP
from pathlib import Path

from audit_skycastle_expellers import load_inputs, monster_rows
from test_monster_slot_evidence import Constructors, dispatch
from reference_game_windows_exe import OriginalGameWindows
from reference_passive_action import PassiveActionMachine
import test_expeller


def removal(image, index, master, controller=True):
    """保留 +168 的登记号判断和 +6F0 的召唤参数，隔离场景、渲染和网络出口。"""
    m = OriginalGameWindows()
    obj, removed = m.manager, 0x2030000
    vt = int(dispatch(image, index)[2], 16)
    m.write(obj, vt)
    m.write(obj + 0x1d8, index)
    m.write(removed + 0x1d8, master)
    calls = []
    stub = test_expeller.Expeller.record_stubs(m, calls)
    stub(0x505d10, 1)
    stub(0xc5ba03, 0, removed)
    stub(0x4bb120)
    stub(0x4a8e70, 0, int(controller))
    for slot, value in [(0xcc, 1), (0x98, 123), (0x9c, 234), (0xa0, 0), (0x1dc, 25), (0x1d0, 101)]:
        stub(m.read(vt + slot), 0, value)
    stub(0x4fab70, 16)
    stub(0x50b870)
    stub(m.read(vt + 0x118), 4)
    if index==3001:
        stub(0x806870, 1)
    m.call(m.read(vt + 0x168), obj, removed)
    return [r for r in calls if r[0] in (0x4fab70, 0x50b870, 0x806870)]


def percent(image, index, kind, state):
    """运行 +32C 的角色状态判断及物理倍率，基础伤害固定为一百。"""
    m = OriginalGameWindows()
    obj, attacker, attack, out = m.manager, 0x2030000, 0x2040000, 0x2050000
    vt = int(dispatch(image, index)[2], 16)
    m.write(obj, vt)
    m.write(attacker, vt)
    m.write(attack + 0x18, kind)
    m.write(out, 100)
    stub = test_expeller.Expeller.record_stubs(m, [])
    stub(0x5067a0, 2)
    stub(0xc5ba03, 0, attacker)
    stub(m.read(vt + 0x1a8), 0, attack)
    stub(m.read(vt + 0x23c), 0, state)
    m.call(m.read(vt + 0x32c), obj, out, attacker)
    return m.read(out)


class TowerGolem(unittest.TestCase):
    """独立执行 Citris-60 指令，不以 Rust 实现推导预期。"""

    def test_follow(self):
        """在原指令内分别跨过 AI 和普通方向截止时刻，保留跟随距离比较。"""
        vt = int(dispatch(Constructors(), 50094)[2], 16)
        for elapsed, distance, follow in [(333, 271, False), (334, 270, False), (334, 271, True),
                                          (334, 300, True), (334, 301, False), (335, 271, True)]:
            with self.subTest(elapsed=elapsed, distance=distance):
                m = OriginalGameWindows()
                obj, ally = m.manager, 0x2030000
                m.write(obj, vt)
                m.write(obj + 0x3020, ally)
                m.write(obj + 0x22dc, 4)
                m.write(obj + 0x2430, ally)
                m.write(obj + 0x2440, 334)
                calls = []
                stub = test_expeller.Expeller.record_stubs(m, calls)
                stub(0xbc3b90, 0, elapsed)
                stub(0x402180)
                stub(0x50b180)
                stub(0x4a8e70, 0, 1)
                stub(0x7f98f0)
                stub(0x5019f0, 0, 300)
                stub(m.read(vt + 0x23c))
                stub(m.read(vt + 8), 2, distance)
                stub(m.read(vt + 0xe8))
                stub(m.read(vt + 0xec))
                stub(0x5065b0, 3)
                stub(m.read(vt + 0x4c4), 3)
                stub(m.read(vt + 0x6b8))
                m.cpu.reg_write(UC_X86_REG_ESI, obj)
                m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
                m.cpu.emu_start(0x5018d5, 0x501963, count=2000)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x501963)
                self.assertEqual([c[0] for c in calls if c[0] in (0x5004f0, 0x7f93a0)],
                                 [0x5004f0] * follow + [0x7f93a0] * (elapsed > 334))
                self.assertEqual(m.read(obj + 0x3020), 0 if distance > 300 else ally)

    def test_spiner_collision(self):
        """执行 CNSpiner 的 +288，记录运动参数、状态请求和基础碰撞的先后。"""
        self.assertEqual(PassiveActionMachine().factory(270), 0x6109de)
        for control, draw in [(0, 0), (1, 0), (1, 1), (1, 2), (1, 3)]:
            m = PassiveActionMachine()
            vt, physics, path, block = 0xda0c9c, 0x2030000, 0x2040000, 0x2050000
            m.write(m.obj, vt)
            m.write(m.obj + 0x890, 800)
            m.write(physics + 0x78, path)
            m.write(path, path + 0x100)
            m.write(path + 0x110, m.stop + 0x300)
            m.write(block + 76, 270)
            m.stub(m.stop + 0x300, 0, result=block)
            for offset, count, result in [(0x68, 0, 1), (0x4c, 0, physics), (0x98, 0, 274),
                                          (0x9c, 0, 359), (0xa0, 0, 50), (0xb8, 3, 1), (0x2a0, 5, 0)]:
                m.stub(m.read(vt + offset), count, count, result=result)
            m.stub(0x4a8e70, 0, result=control)
            m.stub(0x4496a0, 0)
            m.stub(0x92b830, 0, result=draw)
            m.stub(0x407070, 1, 1)
            m.stub(0x4ab330, 3, 3)
            for offset, count in [(0x34, 2), (0x2c, 1)]:
                address = m.stop + 0x100 + offset
                m.write(m.obj + 0x6100 + offset, address)
                m.stub(address, count, count)
            m.call(m.read(vt + 0x288), m.obj, 10, 20, 30)
            self.assertEqual(m.log[-1][::2], (0x4ab330, [10, 20, 30]))
            self.assertEqual(m.read(m.obj + 0x890), 800)
            if not control:
                self.assertFalse(m.packet)
                continue
            self.assertEqual(m.packet[:2], [9, 2])
            writes = [(pc, args) for pc, _, args in m.log
                      if pc in (m.stop + 0x134, m.stop + 0x12c, m.read(vt + 0x2a0))]
            self.assertEqual([pc for pc, _ in writes], [m.stop + 0x134, m.stop + 0x12c, m.read(vt + 0x2a0)])
            data, size = writes[0][1]
            self.assertEqual((size, writes[1][1], writes[2][1][0]), (103, [0], 4))
            self.assertEqual([m.read(data + i) for i in (0, 4, 8, 18, 22, 76)],
                             [274, 359, 50, 100, 100, draw * 45])

    def test_rooms(self):
        """迷宫、指定房及封印房全部按原始 MAP 行枚举。"""
        example = Path(__file__).resolve().parents[1] / 'target/debug/examples/dungeon_object_audit.exe'
        pvf, census = load_inputs(example if example.exists() else None)
        layout = census['dungeons']['13']
        self.assertFalse(layout['errors'])
        maps = set(layout['rooms'] + layout['specified'] + layout['seals'])
        self.assertEqual(maps, set(range(2001, 2017)) | {60003})
        placed = {}
        for room in maps:
            raw = pvf.read(census['maps'][str(room)]['path']).decode('cp949', 'replace')
            for n, (index, *_, kind) in enumerate(monster_rows(raw)):
                placed.setdefault(index, []).append((room, n, kind))
        self.assertEqual(sorted(placed), [33, 34, 37, 38, 39, 75, 76, 77, 78, 3001, 50008, 50094])
        self.assertEqual({kind for rows in placed.values() for _, _, kind in rows}, {'[normal]', '[boss]'})
        self.assertEqual(sorted(placed[50008]), [(2009, 2, '[normal]')])
        self.assertEqual(sorted(placed[3001]), [(2005, 3, '[boss]'), (2011, 2, '[boss]')])

    def test_removal(self):
        """原版所有石巨人收到同一次通知，控制权、变体及被移除的登记号决定分支。"""
        image = Constructors()
        for index in [31, 32, 33, 34, 35, 75, 76, 78, 50008, 61123, 61124]:
            master, soul = (56109, 61140) if index in (61123, 61124) else (50094, 77)
            with self.subTest(index = index):
                self.assertEqual(removal(image, index, master), [
                    (0x4fab70, soul, 101, 25, 123, 234, 0, 1, 0, 0, 0, 65535, 1, 1, 0, 0, 0), (0x50b870, )
                ])
                self.assertEqual(removal(image, index, master, False), [])
                self.assertEqual(removal(image, index, 56109 if master==50094 else 50094), [])
        self.assertEqual(removal(image, 77, 50094), [])
        self.assertEqual(removal(image, 3001, 50094), [(0x806870, 0)])
        self.assertEqual(removal(image, 3001, 37), [])
        self.assertEqual(image.read(int(dispatch(image, 50094)[2], 16) + 0x6f0), 0x7f9cc0)

    def test_damage(self):
        """状态 23 和 24 的倍率先于泥土和青铜分支的单精度乘法。"""
        image = Constructors()
        for index, physical, special in [(33, 69, 104), (34, 60, 90), (3001, 100, 150), (50008, 100, 150), (77, 100, 150)]:
            with self.subTest(index = index):
                self.assertEqual([percent(image, index, k, s) for k, s in [(0, 0), (1, 0), (0, 23), (1, 24)]],
                                 [physical, 100, special, 150])


if __name__ == '__main__':
    unittest.main()
