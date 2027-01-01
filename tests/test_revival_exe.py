"""执行同版原指令的死亡计时、本人复活分派和付款写包，不连接运行中的客户端。"""
import unittest

from reference_dungeon_exe import DungeonMachine
from unicorn.x86_const import UC_X86_REG_ECX


class RevivalExe(unittest.TestCase):
    """仅替换外部时钟、属性读数、最终发送和界面调用。"""

    def test_dead(self):
        """4ED210 对透明度掩码的写入和一秒后只上报一次的门槛。"""
        m = DungeonMachine()
        m.cpu.mem_write(0xBC3B90, bytes.fromhex('8b01 c3'))
        m.write_i(m.owner, m.owner_table)
        m.write_i(m.owner_table + 0x70C, m.code + 0x500)
        m.cpu.mem_write(m.code + 0x500, bytes.fromhex('ff8160300000 c3'))
        for age, hidden in [(0, False), (199, False), (200, True), (399, True), (400, False),
                            (600, True), (799, True), (800, False), (999, False), (1000, False), (1100, False)]:
            m.write_i(m.owner + 0x1E28, age)
            m.run(0x4ED210, 0x4ED28C if age == 1000 else 0x4EDAD8)
            self.assertEqual(m.read_i(m.owner + 0x198) & 0xffffffff, 0xff000000 if hidden else 0, age)
            self.assertEqual(m.read_i(m.owner + 0x3060), int(age >= 1000))
            self.assertEqual(m.read_i(m.owner + 0x2DB4), int(age >= 1000))

    def test_send(self):
        """94E740 检查本机已死。验证零币价格门槛、保护失败、目标小端编号及同一请求的互斥。"""
        m = DungeonMachine()
        m.parts = []
        user, inventory, bag, item = 0x2090000, 0x2091000, 0x2092000, 0x2093000
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.cpu.mem_write(0xB3DB10, b'\xc3')
        m.cpu.mem_write(0xA9FEB0, bytes.fromhex('31c0 c3'))
        m.cpu.mem_write(0xA89110, bytes.fromhex('ff01 c3'))
        m.write_i(m.owner + 0x1920, m.vector)
        m.write_i(0x10DC134, user)
        m.write_i(user, m.owner_table)
        m.write_i(m.owner_table + 0x6DC, m.code + 0x500)
        m.write_i(m.owner_table + 0x44, m.code + 0x510)
        m.write_i(m.owner_table + 0x34, m.code + 0x520)
        for offset, member in [(0x500, 4), (0x510, 8), (0x520, 4)]:
            m.cpu.mem_write(m.code + offset, bytes([0x8b, 0x41, member, 0xc3]))
        m.write_i(user + 8, 0x7531)
        m.write_i(0x108C6F4, inventory)
        m.write_i(inventory + 0x20, bag)
        m.write_i(bag + 4, item)
        m.write_i(item, m.owner_table)
        m.write_i(inventory + 0x28, m.table)
        m.write_i(inventory + 0x2C, m.table)
        m.write_i(inventory + 0x30, m.table + 4)
        m.write_i(0x108C708, bag + 0x100)
        m.write_i(bag + 0x104, 0xffff)
        m.write_i(0x108C6F0, m.owner)
        m.write_i(0x1068B88, 150)

        def press():
            """通过本人输入入口运行，保留 489370 的前置条件和 422A50 的等待队列写入。"""
            m.cpu.reg_write(UC_X86_REG_ECX, m.owner)
            m.integer(0x94E740)

        m.write_i(0x10DC188, 150)
        press()
        self.assertEqual(m.read_i(m.vector), 0)
        m.write_i(user + 4, 1)
        m.write_i(0x10DC188, 149)
        press()
        self.assertEqual(m.read_i(m.vector), 0)
        m.write_i(0x10DC188, 150)
        press()
        self.assertEqual(m.read_i(m.vector), 1)
        m.write_i(item + 4, 1)
        m.write_i(0x108E480, 1)
        press()
        self.assertEqual(m.parts, [])
        m.write_i(0x108E480, 0)
        press()
        press()
        self.assertEqual(m.read_i(m.table), 10)
        self.assertEqual(m.parts[0][:3], bytes([1, 44, 0]))
        self.assertEqual(m.parts[1:], [bytes([0x31, 0x75])])
        self.assertEqual(m.read_i(m.vector), 1)


if __name__ == '__main__':
    unittest.main()
