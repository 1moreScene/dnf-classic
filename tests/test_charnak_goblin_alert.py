"""哥布林的 1Dh、0Bh 同伴通知，原程序和房间两席分别验证。"""
import subprocess
import unittest
from pathlib import Path
from reference_passive_action import PassiveActionMachine

ROOT = Path(__file__).resolve().parents[1]


class GoblinAlert(unittest.TestCase):
    """使用本机固定版本原映像执行状态入口、组包循环和接收回调。"""

    def test_slots(self):
        """验证实际工厂构造、派生虚表和回调，不以 MOB 名称判定。"""
        from monster_reaction_evidence import Constructors
        from test_monster_slot_evidence import dispatch
        factory = Constructors()
        m = PassiveActionMachine()
        for index, table, constructor, slots in (
            (3, 0xE03744, 0x7B5B40, (0x84B450, 0x84B1C0, 0x84B220)),
            (8, 0xE05334, 0x7B60D0, (0x84F4E0, 0x84E5B0, 0x84E610)),
            (1021, 0xE05334, 0x7B60D0, (0x84F4E0, 0x84E5B0, 0x84E610)),
        ):
            row = dispatch(factory, index)
            self.assertEqual((int(row[1], 16), int(row[2], 16)), (constructor, table))
            self.assertEqual(tuple(m.read(table + k) for k in (0x238, 0x274, 0x610)), slots)
            self.assertEqual(tuple(m.read(table + k) for k in (0x644, 0x6CC, 0x650, 0x63C)),
                             (0x500F50, 0x503C70, 0x503BF0, 0x503D50))

    def test_entry(self):
        """保留原概率比较、旧模式判定、控制权分支和 +2434 入参。"""
        for fn, count, state, roll, local, retry, wanted in (
            (0x84F050, 4, 5, 49, True, False, True),
            (0x84F050, 4, 5, 50, True, False, False),
            (0x84F050, 4, 5, 0, False, False, False),
            (0x84B450, 4, 5, 0, False, False, True),
            (0x84E5B0, 3, 0, 9, True, False, True),
            (0x84E5B0, 3, 0, 10, True, False, False),
            (0x84B1C0, 3, 0, 0, False, False, False),
            (0x84E610, 1, 6, 0, True, True, True),
            (0x84B220, 1, 6, 0, True, False, False),
            (0x84E610, 1, 5, 0, True, True, False),
        ):
            m = PassiveActionMachine()
            m.write(m.obj + 0x2434, m.action)
            m.write(m.obj + 0x300C, int(retry))
            for addr, n, value in ((0x402180, 0, 0), (0x92B830, 0, roll), (0x4A8E70, 0, int(local)),
                                   (0x50EF20, 4, 0), (0x50A220, 3, 0), (0x50BE40, 1, 0)):
                m.stub(addr, n, result=value)
            m.stub(0x847060, 2, 2)
            m.call(fn, m.obj, state, *([0]*(count-1)))
            actual = [r for r in m.log if r[0] == 0x847060]
            self.assertEqual(actual, [(0x847060, m.obj+0x3008, [m.obj, m.action])] if wanted else [])

    def test_observer_owner(self):
        """执行 84B1C0 的来袭通知直到 501600，在观察席也保存死亡前的攻击归属。"""
        for damaging, dead, stuck in ((1, 0, 0), (1, 0, 1), (0, 0, 0), (1, 1, 0)):
            m = PassiveActionMachine()
            m.write(m.obj, 0xE03744)
            attacker, atk = m.obj + 0x10000, m.obj + 0x11000
            m.write(attacker, m.slots)
            for offset, result in ((0x1C0, 0), (0x1A8, atk), (0x2B8, attacker),
                                   (0x44, 11), (0x2BC, 0)):
                entry = m.stop + 0x1000 + offset
                m.write(m.slots + offset, entry)
                m.stub(entry, 0, result=result)
            m.stub(0x402180, 0, result=dead)
            m.stub(0x4A8E70, 0, result=0)
            # 同版公共属性夹具提供 ATK 三个伤害来源的只读值。命中框沿用当前快照。
            cells = m.read(0x1298BC8)
            for index, (offset, value) in enumerate(((0x1C, damaging), (0, 0), (8, 0)), 1):
                m.write(atk + offset, atk + offset + index, index)
                for field in (0x44, 0x48):
                    address = m.read(cells + field) + index * 4
                    m.write(address, address ^ value)
            # 赋值以后的仇恨、硬直与伤害回调在此隔离，保留外层 84B1DE 的控制权判断。
            m.skip(0x50A9DE, 0x50A625)
            m.skip(0x50AADD, 0x50A625)
            m.call(0x84B1C0, m.obj, attacker, m.obj + 0x26BE, stuck)
            self.assertEqual(m.read(m.obj + 0x2434), attacker if damaging and not dead else 0)
            self.assertEqual([a for a, _, _ in m.log if a == 0x4A8E70], [0x4A8E70])

    def test_send(self):
        """隔离场景枚举、属性表、距离和分类查询，执行原始插值、筛选、计数和网络写入。"""
        for mob, lv, dist, role, n in (
            (1021, 8, 800, 0, 7), (8, 8, 801, 0, 0), (1021, 16, 1200, 0, 7),
            (1021, 12, 1001, 0, 0), (8, 12, 1000, 3, 0), (8, 12, 1000, 8, 0),
            (3, 3, 800, 0, 4), (3, 6, 1000, 0, 5), (3, 9, 1200, 0, 7),
        ):
            m = PassiveActionMachine()
            target, world, objects, props = [m.obj + i for i in (0x10000, 0x20000, 0x21000, 0x22000)]
            m.write(m.obj, m.slots)
            m.write(m.obj + 0x1D8, mob)
            m.write(m.obj + 0x300C, 0x100)
            m.write(m.obj + 0x2620, 0)
            m.write(target, m.slots)
            m.write(target + 0x2268, role)
            m.write(world + 0x10, objects, objects + 4*11)
            m.write(objects, m.obj, *([target]*10))
            m.write(props + 0x2C, *((3, 9) if mob == 3 else (8, 16)))
            for slot, argc, value in (
                (8, 2, dist), (0x2C, 1, 1), (0x40, 0, 0x211), (0x44, 0, 10017),
                (0x60, 0, world), (0x16C, 0, target), (0x1D0, 0, 100), (0x2B8, 0, target),
                (0x368, 1, props), (0x5D8, 0, props),
            ):
                getter = m.stop + 0x1000 + slot
                m.write(m.slots + slot, getter)
                m.stub(getter, argc, result=value)
            m.stub(0x470BD0, 1, 1, result=1)
            m.stub(0x402180, 0, result=lv)
            m.stub(0x40FA20, 0, 2)
            m.call(0x847060, m.obj + 0x3008, m.obj, target)
            self.assertEqual([a for pc, _, a in m.log if pc == m.stop + 0x108], [[29, 2]] * n)
            self.assertEqual([a[0] for pc, _, a in m.log if pc == m.stop + 0x124],
                             [0x211, 10017, 10017, 11, 0x211, 10017] * n)
            self.assertTrue(all(a == [21] for pc, _, a in m.log if pc == 0x470BD0))
            self.assertEqual([a for pc, _, a in m.log if pc == 0x40FA20], [[1, 0]] * n)

    def test_receive(self):
        """501AA0 和 503C70 接收四个余下的 WORD。旧模式豁免时也要执行 501B7F。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        for controller, script, exempt, read, speech in (
            (22, False, True, 4, True), (11, False, False, 1, False),
            (22, True, False, 2, False), (22, False, False, 4, True)
        ):
            m = PassiveActionMachine()
            reader = m.stop + 0x800
            m.write(m.read(m.read(0x108C6E8)) + 0x54, reader)
            m.cpu.mem_write(reader, b'\xc2\x04\x00')
            words = [controller, 0x0B, 0x111, 11]

            def next_word(cpu, pc, size, data):
                """按原 +54 约定只写当前 WORD。"""
                out = m.read(cpu.reg_read(UC_X86_REG_ESP)+4)
                cpu.mem_write(out, words.pop(0).to_bytes(2, 'little'))

            m.cpu.hook_add(UC_HOOK_CODE, next_word, begin=reader, end=reader)
            m.write(m.obj, m.slots)
            m.write(m.obj + 0x4C8, m.obj)
            m.write(m.slots + 0x6CC, 0x503C70)
            for slot, value in ((0x44, 22), (0x38, int(script)), (0x61C, int(exempt))):
                getter = m.stop + 0x1000 + slot
                m.write(m.slots + slot, getter)
                m.stub(getter, 0, result=value)
            m.stub(0x51CC50, 2, 2, result=0)
            m.stub(0xC5BA03, 0, result=0)
            m.stub(0x501530, 2, 2)
            m.call(0x501AA0, m.obj)
            self.assertEqual(len(words), 4-read)
            self.assertEqual([a for pc, _, a in m.log if pc == 0x501530],
                             [[23, 0xFFFFFFFF]] if speech else [])
            self.assertEqual([a for pc, _, a in m.log if pc == 0x51CC50],
                             [[0x111, 11]] if read == 4 and not exempt else [])

    def test_unanswered(self):
        """84733B 的无人响应、生命条件、旧模式和抽签门。进入退避后保存 +300C 和 ETC 下标。"""
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_ESP

        for unanswered, hp, mode, roll, asked in (
            (1, -1, 4, 49, True), (1, 1, 4, 48, True), (1, 2, 4, 50, False),
            (1, 0, 4, 0, False), (1, 2, 6, 0, False), (0, 1, 4, 0, False)
        ):
            m = PassiveActionMachine()
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x500)
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.write(m.stack-0x14, m.obj + 0x3008)
            m.write(m.stack+0xF, unanswered)
            m.write(m.obj+0x2620, hp)
            m.write(m.obj+0x22DC, mode)
            m.write(m.obj, m.slots)
            m.write(m.slots+0x644, 0x500F50)
            m.stub(0x92B830, 0, result=roll)
            m.stub(0x500F50, 2, 2)
            m.stub(0x501530, 2, 2)
            m.run(0x84733B, 0x8473B3)
            self.assertEqual(m.read(m.obj+0x300C) & 255, int(asked))
            self.assertEqual([a for pc, _, a in m.log if pc == 0x500F50],
                             [[0xFFFFFFFF, 0xFFFFFFFF]] if asked else [])
            self.assertEqual([a for pc, _, a in m.log if pc == 0x501530],
                             [[24, roll & 1]] if asked else [])

    def test_retreat(self):
        """500F50 的两个坐标比较和 5089ED 的逐轴停止均在原虚表调用边界执行。"""
        from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_ESP)

        for target, goal, dirs in (((400, 350), (0, 350), (0, 3)),
                                   ((100, 200), (600, 250), (1, 2)),
                                   ((300, 300), (600, 250), (1, 2))):
            m = PassiveActionMachine()
            m.write(m.obj, m.slots, 300, 300)
            m.write(m.action, m.slots, *target)
            m.write(m.obj + 0x2430, m.action)
            for k in (0, 1):
                getter = m.stop + 0x1000 + k * 16
                m.write(m.slots + 0x98 + k*4, getter)
                # 隔离场景对象的位置查询，坐标字段位于测试对象 +4 和 +8。
                m.cpu.mem_write(getter, bytes([0x8B, 0x41, 4 + k * 4, 0xC3]))
            m.write(m.slots + 0x618, m.stop + 0x200)
            m.stub(m.stop + 0x200, 1, 1)
            m.call(0x500F50, m.obj, -1, -1)
            self.assertEqual((m.read(m.obj+0x265C), m.read(m.obj+0x2658)), goal)
            self.assertEqual((m.read(m.obj+0x2664), m.read(m.obj+0x2660)), (300, 300))
            m.skip(0x508AEB, m.stop)
            for at, expected in (((300, 300), dirs), ((300, goal[1]), (dirs[0], 4)),
                                 (goal, (4, 4))):
                m.write(m.obj+4, *at)
                m.write(m.stack+8, m.last, m.last+4)
                m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack-0x500)
                m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
                m.run(0x5089ED, m.stop if at == goal else 0x509701)
                self.assertEqual((m.read(m.last), m.read(m.last+4)), expected)
            self.assertEqual([a[0] for pc, _, a in m.log if pc == m.stop+0x200], [6, 13])

    def test_battle(self):
        """由 Rust 战斗实例执行两席发送、接收与无人响应的退避。"""
        subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-game', '--lib',
                        'charnak_goblin_alert', '--', '--nocapture'], cwd=ROOT, check=True)
