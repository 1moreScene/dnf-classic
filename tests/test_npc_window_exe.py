"""隔离执行 60 版 CNRDPopupMenu 和常驻窗的同帧分派，不连接进程或渲染画面。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP

from reference_game_windows_exe import OriginalGameWindows


class NpcWindows(OriginalGameWindows):
    """保留原菜单、角色表查询、侧槽、焦点及控件链，隔离场景、商品加载和各窗逐帧业务。"""

    def __init__(self, left, right):
        """按 9559D1 的独立菜单及 95A84D、95AD4D、955B13、95C7D1 的构造参数布置两侧。"""
        super().__init__()
        self.trace = []
        self.menu, self.root = 0x2020000, 0x2021000
        self.control(self.root, [0, 0, 854, 480], kind=0)
        self.write(self.manager + 0x68, self.menu, self.root)
        self.write(self.manager + 0xD0, left, right)
        self.windows = {}
        for index, table, side in [(0, 0xEACD2C, 1), (4, 0xEACECC, 0),
                                   (5, 0xEACF34, 1), (7, 0xEAD87C, 0)]:
            obj = 0x2030000 + index * 0x1000
            self.windows[index] = obj
            self.write(self.manager + 0x70 + 4 * index, obj)
            self.write(obj, table, obj + 0x500, self.manager, side)
            self.control(obj + 0x500, [80, 70, 100, 100])
            # 只观察 +30h 的接收者，+38h、+3Ch 仍执行真实开关回调。
            self.stub(self.read(table + 0x30))
        for index in (left, right):
            if index != 24:
                obj = self.windows[index]
                self.cpu.mem_write(self.manager + 0xD8 + index, b"\x01")
                self.write(obj + 0x10, 1)
                self.call(0xBC9870, self.root, self.read(obj + 4))
        self.call(0x94DE10, self.manager, self.windows[left if left != 24 else right])
        self.prepare_menu()
        self.cpu.hook_add(UC_HOOK_CODE, self.observe)

    def stub(self, address, result=0, cleanup=0):
        """仅在隔离映像内替换无关调用，按原调用约定返回。"""
        self.cpu.mem_write(address, struct.pack("<BIBH", 0xB8, result, 0xC2, cleanup))

    def prepare_menu(self):
        """给出已弹出的菜单和一条 [item shop] 角色，保留 A6F28B 的启用位、控件编号判断。"""
        npc, script, field, table = 0x2022000, 0x2023000, 0x2024000, 0x2025000
        title, button, hidden = 0x2026000, 0x2026100, 0x2027000
        self.write(0x108C6F0, self.manager)
        self.write(0x108C6E8, field)
        self.write(0x10DC134, field)
        self.write(field, table)
        self.write(field + 0x90, field)
        self.write(table + 0x8C, table + 0x200)
        self.stub(table + 0x200, field)
        self.stub(0x49DE20, 0, 4)  # 场地中的目标在有效范围。
        self.write(0x116A514, hidden)  # 无键盘菜单操作。
        self.write(self.manager + 0x1A44, *([hidden] * 5))
        self.write(self.menu, 0xEAD06C, self.manager, npc)
        self.write(self.menu + 0x34, 7)
        self.write(self.menu + 0x58, title)
        self.write(title, table)
        self.write(table + 0x10, table + 0x210)
        self.stub(table + 0x210, 0, 4)
        for command in range(0x22, 0x40):
            self.write(self.menu + 0x5C + command * 4, button if command == 0x23 else hidden)
        self.write(button + 0x0C, button, 0x0101)
        self.button = button
        # 4A5CA0 验证 NPC 对象域，4A4E80 查脚本，4A4D80 取角色 0 的商店编号。
        self.write(npc, 0xD22F94)
        self.write(npc + 0xB4, 0x22)
        self.write(npc + 0x1D0, 1005)
        self.stub(0x560590, script)
        self.write(script + 0xCC, script + 0x500)
        self.write(script + 0xD8, script + 0x600)
        self.write(script + 0xE4, 0, 1)
        self.write(script + 0x600, script + 0x700, script + 0x500)
        self.write(script + 0x700, script + 0x500, 0, 0, 7000)
        self.stub(0x97C140, 0, 4)  # 不加载 SHP、商品与标题。
        self.stub(0xBC2DC0, 0, 4)  # 不构造店铺滚动条。
        self.stub(0x4498C0)  # 不播放音效。

    def observe(self, cpu, pc, size, user):
        """观察真实调用先后，物品栏保留定位和返回分支，跳过构建标题及页签的区间。"""
        if pc == 0x97633B:
            cpu.reg_write(UC_X86_REG_EIP, 0x9763E1)
        elif pc in (0xA6E530, 0x97C140, 0x953440, 0x951000):
            self.trace.append((pc, self.read(cpu.reg_read(UC_X86_REG_ESP) + 4)))
        elif pc == 0x954A96:
            self.trace.append((pc, cpu.reg_read(UC_X86_REG_ECX)))
        elif pc in (0xA6EFE0, 0x97A770, 0x976310, 0x98BBB0, 0x989EF0, 0xA6DC80):
            self.trace.append(pc)

    def dispatch(self, hit=True):
        """从管理器对菜单的调用运行到 24 个常驻槽处理结束，检查实际到达区间终点。"""
        self.write(0x107F0A0, self.button if hit else 0)
        self.cpu.reg_write(UC_X86_REG_ESI, self.manager)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.emu_start(0x954A74, 0x954AA2, count=10000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x954AA2


class NpcWindowTests(unittest.TestCase):
    """核对菜单命令、两侧槽位、控件排列及焦点，点击由已命中的控件编号注入。"""

    def assert_shop(self, native):
        """物品栏先加入、商店最后聚焦，同帧仅向仍在活动的常驻窗分派。"""
        self.assertEqual(native.read(native.menu + 8), 0)
        self.assertEqual(native.read(native.manager + 0xD0), 7)
        self.assertEqual(native.read(native.manager + 0xD4), 0)
        self.assertEqual(native.read(native.manager + 0x1A34), native.windows[7])
        self.assertEqual(native.children(native.root), [native.read(native.windows[i] + 4) for i in (0, 7)])
        self.assertEqual(native.trace[-3:], [0xA6DC80, (0x954A96, native.windows[0]),
                                            (0x954A96, native.windows[7])])

    def test_open_shop_while_learning(self):
        """命中物品店时先分派菜单，再嵌套打开物品栏，由技能栏卸载回调关闭学习栏。"""
        native = NpcWindows(4, 5)
        native.dispatch()
        self.assert_shop(native)
        self.assertEqual(native.trace[:-3], [
            0xA6EFE0, (0xA6E530, 0x23), (0x97C140, 7000), (0x953440, 7), 0x97A770,
            (0x953440, 0), 0x976310, 0x98BBB0, 0x989EF0, (0x951000, 32),
            *((0x951000, kind) for kind in (100, 101, 114) * 2),
        ])

    def test_inventory_already_open(self):
        """953440(0, 0) 不重开已移动的物品栏，也不重新执行 976310 的位置初始化。"""
        native = NpcWindows(24, 0)
        native.dispatch()
        self.assert_shop(native)
        self.assertIn((0x953440, 0), native.trace)
        self.assertNotIn(0x976310, native.trace)
        control = native.read(native.windows[0] + 4)
        self.assertEqual((native.read(control + 0x14), native.read(control + 0x18)), (80, 70))

    def test_no_matching_button(self):
        """没有命中命令时保留菜单及学习两窗，按原登记顺序继续处理常驻窗。"""
        native = NpcWindows(4, 5)
        native.dispatch(hit=False)
        self.assertNotEqual(native.read(native.menu + 8), 0)
        self.assertEqual(native.trace, [0xA6EFE0, (0x954A96, native.windows[4]),
                                        (0x954A96, native.windows[5])])

    def test_disabled_button(self):
        """即使点击编号尚未清除，已禁用的原命令按钮也不能触发开窗。"""
        native = NpcWindows(4, 5)
        native.cpu.mem_write(native.button + 0x11, b"\0")
        native.dispatch()
        self.assertNotEqual(native.read(native.menu + 8), 0)
        self.assertEqual(native.trace, [0xA6EFE0, (0x954A96, native.windows[4]),
                                        (0x954A96, native.windows[5])])


if __name__ == "__main__":
    unittest.main()
