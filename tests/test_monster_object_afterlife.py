"""执行 Citris-60 的普通攻击物件归属、运动终点和控制席发包路径。"""
from unittest import TestCase, main
from unicorn.x86_const import UC_X86_REG_EBX, UC_X86_REG_ESI, UC_X86_REG_ESP
from reference_passive_action import PassiveActionMachine


class MonsterObjectAfterlife(TestCase):
    """保持物件和怪物原虚表，隔离对象编号、房主查询、消息写入和附加表现。"""

    def flight(self, table):
        """按 4AA360 写入的直接父物件布置 211h 怪物，PTL 使用原 +34 存活位查询。"""
        m = PassiveActionMachine()
        monster, motion, particle = (m.obj + offset for offset in (0x10000, 0x14000, 0x15000))
        # 50062 的 CNGoblinBullsEye 与 61303 的 CNAIMonster 对应各自的实际创建者。
        mob = 0xE06834 if table == 0xD564B4 else 0xDF48A4
        m.write(monster, mob)
        m.write(monster + 0xB4, 0x211)
        m.write(m.obj, table)
        m.write(m.obj + 0x528, monster)
        m.write(m.obj + 0xC8, motion)
        m.write(motion + 0x78, particle)
        m.write(particle, 0xD22D94)
        self.assertEqual(m.read(0xD22D94 + 0x34), 0x4A23F0)
        self.assertEqual([m.read(table + off) for off in (0x16C, 0x170, 0x198, 0x2B8, 0x364)],
                         [0x4A9980, 0x4ABA40, 0x43ED20, 0x43EE30, 0x4AA360])
        self.assertEqual([m.read(mob + off) for off in (0x16C, 0x2B8)], [0x4BB110, 0x7A7E30])
        m.stub(0x402180, 0, result=1)
        return m, monster, particle

    def test_controlled_removal(self):
        """换主后的同一运动块仅由现控制席发送一次 17，旧控制者和未分配时都不发送。"""
        for table in (0xD4CB04, 0xD564B4):
            m, monster, particle = self.flight(table)
            for master, local, active, sends in [
                (11, 11, True, False), (22, 11, False, False), (0, 22, False, False),
                (22, 22, False, True), (22, 22, False, False),
            ]:
                m.write(monster + 0x4C8, master)
                m.write(0x10DC134, local)
                m.write(particle + 0xB0, int(active))
                m.packet.clear()
                m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.run(0x4AAED8, 0x4AAF05)
                self.assertEqual(m.packet, [0x17, 2, 0xF001, 7] if sends else [])
            self.assertEqual(m.read(m.obj + 0x1BC), 1)

    def test_creator_departure(self):
        """4ADB77 只在收到创建者的移除通知后解开 +528，此后 4A998C 查询房主。"""
        for table in (0xD4CB04, 0xD564B4):
            m, monster, _ = self.flight(table)
            m.write(monster + 0x4C8, 22)
            m.write(m.obj + 0x52C, monster)
            m.stub(0x4FC500, 0)
            self.assertEqual(m.call(0x4A9980, m.obj), 22)
            for other in (monster + 8, monster):
                m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
                m.cpu.reg_write(UC_X86_REG_EBX, other)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.run(0x4ADB77, 0x4ADBC1)
                self.assertEqual(m.call(0x4A9980, m.obj), 1 if other == monster else 22)
            self.assertEqual([m.read(m.obj + off) for off in (0x528, 0x52C, 0x1BC)], [0, 0, 0])
            for local in (22, 1):
                m.write(0x10DC134, local)
                m.packet.clear()
                m.call(0x4A5DD0, m.obj, 0)
                self.assertEqual(m.packet, [0x17, 2, 0xF001, 7] if local == 1 else [])

    def test_rolling_shot(self):
        """6BB93C 再查当前控制者。落地时提交 09，身份不因控制者变化而改号。"""
        m, monster, _ = self.flight(0xD564B4)
        for slot, count in [(0x34, 2), (0x2C, 1)]:
            address = m.stop + 0x200 + slot
            m.write(m.obj + 0x6100 + slot, address)
            m.stub(address, count, count)
        for slot, value in [(0x98, 480), (0x9C, 200), (0xA0, 0)]:
            m.stub(m.read(0xD564B4 + slot), 0, result=value)
        m.write(0x10DC134, 22)
        for master in (11, 22):
            m.write(monster + 0x4C8, master)
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.run(0x6BB93A, 0x6BBA12 if master == 22 else 0x6BBA33)
            self.assertEqual(m.packet, [9, 2, 0xF001, 7, 1] if master == 22 else [])
        [(ptr, length)] = [args for pc, _, args in m.log if pc == m.stop + 0x234]
        self.assertEqual((length, m.read(ptr + 0x4C)), (103, 0))
        self.assertEqual([args for pc, _, args in m.log if pc == m.stop + 0x22C], [[0]])


if __name__ == '__main__':
    main()
