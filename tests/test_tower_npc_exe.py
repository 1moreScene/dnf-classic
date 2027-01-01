"""隔离运行原版地图 NPC 注册和点击分派，保留场景类型、对象域和服务登记判断。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EBX, UC_X86_REG_EBP, UC_X86_REG_ESP,
                               UC_X86_REG_EIP, UC_X86_REG_ESI)

from reference_game_windows_exe import OriginalGameWindows


class MapNPC(OriginalGameWindows):
    """只代替场景依赖、脚本查询和显示调用，记录原循环传递的参数。"""

    def __init__(self):
        """装好场景、地图记录、NPC 对象和与原版相同的物品店角色索引。"""
        super().__init__()
        self.map, self.rows = 0x2020000, 0x2021000
        self.npc, self.vtable, self.script = 0x2030000, 0x2031000, 0x2032000
        self.events = []
        self.write(self.npc, self.vtable)
        self.write(self.npc + 0xB4, 0x22)
        self.write(self.vtable + 0xC8, 0x2040000)
        self.write(self.vtable + 0x8C, 0x2040100)
        self.write(self.vtable + 0x2C, 0x4A5CA0)
        self.write(self.vtable + 0x19C, 0x4A4E80)
        self.record(0x4A4A50, 1, 0, self.npc)
        self.record(0x51F090, 7, 7)
        self.record(0x2040000, 1, 1)
        self.record(0x2040100, 3, 3)
        self.write(0x108BDD8, self.manager)
        self.write(0x108C6F0, self.manager)
        self.write(0x108C6E8, self.manager)
        self.cpu.mem_write(0x402180, b'\x8b\x01\xc3')
        self.write(self.manager, 0x2040200)
        self.write(0x2040200 + 0x8C, 0x2040300)
        self.write(self.manager + 0x90, self.manager)
        self.write(self.manager + 0x30, 0x2040400, 0x2040404)
        self.write(0x2040400, self.npc)
        self.record(0x2040300, 0, 0, self.manager)
        self.record(0xBCF120, 0, 0)
        self.record(0xBCF130, 0, 0)
        self.record(0x4A2D10, 2, 2, 1)
        self.record(0x560590, 1, 0, self.script)
        self.record(0xA79470, 1, 1)
        self.record(0xA70EB0, 2, 2)
        self.write(self.npc + 0x1D8, 13)
        self.write(self.script + 0xCC, 0x2040500)
        self.write(self.script + 0xD8, 0x2040600)
        self.write(self.script + 0xE4, 0, 1)
        self.write(0x2040600, 0x2040700, 0x2040500)
        self.write(0x2040700, 0x2040500, 0, 0, 1001)

    def record(self, address, count, clean, result=0):
        """在外部调用处截取入参，按其调用约定释放栈空间。"""
        self.cpu.mem_write(address, b'\xb8' + struct.pack('<I', result) + b'\xc2' + struct.pack('<H', 4 * clean))
        self.cpu.hook_add(UC_HOOK_CODE, self.observe, count, begin=address, end=address)

    def observe(self, cpu, address, size, count):
        """按顺序读出调用命令及参数。"""
        stack = cpu.reg_read(UC_X86_REG_ESP)
        self.events.append((address, [self.read(stack + 4 * (1 + i)) for i in range(count)]))

    def install(self, kind, rows):
        """运行整个 [NPC] 循环，脚本条目按编号、朝向、X、Y、Z 排列。"""
        self.events.clear()
        self.write(self.map + 0x10, kind)
        self.write(self.map + 0x88, self.rows, self.rows + len(rows) * 20)
        for index, row in enumerate(rows):
            self.write(self.rows + index * 20, *row)
        self.write(self.stack + 8, self.map)
        self.cpu.reg_write(UC_X86_REG_EBX, self.map)
        self.cpu.reg_write(UC_X86_REG_EBP, self.stack)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack - 0x100)
        self.cpu.emu_start(0x52006E, 0x520148, count=2000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x520148
        return self.events

    def click(self, mode, index):
        """在普通频道给出命中 NPC 的输入，保留 51C6E0 对象筛选和 4A3C90 角色分派。"""
        self.events.clear()
        self.write(self.manager + 0x18, mode)
        self.write(self.npc + 0x1D0, index)
        self.write(self.script, index)
        self.write(self.stack, 0, 0, 0, self.stop)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.emu_start(0x953B33, self.stop, count=2000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        return [params for address, params in self.events if address == 0xA70EB0]


class TestTowerNPC(unittest.TestCase):
    """比较普通层和首领图，并复核 1001 的 NPC 菜单是否能被调用。"""

    def test_map_rows(self):
        """同时覆盖空表、编号边界、三轴坐标、朝向以及多个 NPC 的对象号。"""
        machine = MapNPC()
        self.assertEqual(machine.install(0, []), [])
        rows = [(1001, 0, 335, 150, 0), (999, 1, 300, 201, 5), (1000, 0, 249, 200, 0),
                (1999, 0, 260, 300, 9), (2000, 1, 401, 270, 2)]
        for kind in (0, 1, 2):
            calls = machine.install(kind, rows)
            self.assertEqual(len(calls), 4 * len(rows))
            for n, (index, direction, x, y, z) in enumerate(rows):
                height = z + (1000 if kind == 1 and 1000 <= index < 2000 else 0)
                self.assertEqual(calls[4 * n:4 * n + 4], [
                    (0x4A4A50, [index]), (0x51F090, [0, 0x22, n, machine.npc, 0, 0, 0]),
                    (0x2040000, [direction]), (0x2040100, [x, y, height])])
            self.assertEqual(machine.read(machine.npc + 0x1C9) & 0xFF, 1)

    def test_fade(self):
        """验证构造函数默认略过淡入，物品召唤另行启动独立计时。"""
        machine = MapNPC()
        machine.cpu.reg_write(UC_X86_REG_ESI, machine.npc)
        machine.cpu.reg_write(UC_X86_REG_EBX, 0)
        machine.cpu.emu_start(0x4A4E17, 0x4A4E51, count=20)
        self.assertEqual(machine.read(machine.npc + 0x228), 1)
        machine.record(0xBC3B90, 0, 0, 147)
        machine.call(0x4A2600, machine.npc)
        self.assertEqual(machine.read(machine.npc + 0x228), 0)
        self.assertEqual(machine.read(machine.npc + 0x22C), 147)

    def test_menu(self):
        """查验物品店角色存在且无教学时，塔内交互能否到达 NPC 菜单入口。"""
        machine = MapNPC()
        self.assertEqual(machine.call(0x4A4D40, machine.script, 0), 1)
        self.assertEqual(machine.click(4, 1001), [])
        for mode in (10, 3):
            for index in (999, 1000, 1001, 1999, 2000):
                expected = [[machine.npc, 1]] if 1000 <= index < 2000 else []
                self.assertEqual(machine.click(mode, index), expected, (mode, index))


if __name__ == '__main__':
    unittest.main()
