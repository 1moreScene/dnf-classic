"""隔离执行索西雅委托列表右侧的详情按钮，检查接取应答之前的常驻窗口。"""
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EIP, UC_X86_REG_ESP

from reference_game_windows_exe import OriginalGameWindows


class QuestAcceptWindow(unittest.TestCase):
    """使用原按钮判断、接取上限、详情关闭回调和常驻窗口切换。"""

    def replay(self, button, count):
        """模拟左槽 15、右槽 9，点击后不注入任何服务器应答。"""
        game = OriginalGameWindows()
        cpu, manager = game.cpu, game.manager
        detail, active, offers = 0x2020000, 0x2021000, 0x2022000
        buttons, quest, catalog = 0x2030000, 0x2040000, 0x2050000
        game.write(0x108C6F0, manager)
        game.write(0x108C70C, catalog)
        game.write(catalog + 8, catalog + 0x100, catalog + 0x100 + count * 12)
        game.write(manager + 0x94, detail)
        game.write(manager + 0xA8, active, offers)
        game.write(manager + 0xD0, 15, 9)
        game.write(manager + 0x1A44, *[manager + 0x2000 + i * 32 for i in range(5)])
        for kind in (9, 15):
            cpu.mem_write(manager + 0xD8 + kind, b"\x01")
        game.write(detail, 0xEAD3DC, detail + 0x200, manager, 1)
        game.write(detail + 0xA4, buttons, buttons + 16)
        game.write(detail + 0xB8, quest)
        game.write(quest, 1059)  # quest/Shusia/4.qst
        game.write(offers + 0xB8, 5)
        game.write(active, 0xEAD94C, active + 0x200, manager, 1)
        for offset in (0xE0, 0xEC):
            head = active + 0x300 + offset * 4
            game.write(active + offset, head)
            game.write(head, head, head, head)
            cpu.mem_write(head + 0x15, b"\x01")
        for i in range(4):
            control = buttons + 0x100 * (i + 1)
            game.write(buttons + 4 * i, control)
            game.write(control + 0xC, i + 1)
            cpu.mem_write(control + 0x11, b"\x01")
        game.write(0x107F0A0, button + 1)

        # 隔离通用输入更新、正文滚动、频道、提示框、控件挂卸、声音和 NPC 查询。
        for address, pop in (
            (0x98F750, 0), (0xBBA750, 0), (0xBC2DC0, 4),
            (0x449930, 0), (0x422A50, 4), (0xB3CA20, 4), (0xB3CB00, 8),
            (0xB3DB10, 0), (0xB2EB90, 0), (0x401CD0, 0), (0x951100, 12),
            (0xBC95B0, 4), (0xBC9870, 4), (0x4498C0, 0), (0x560590, 0),
        ):
            cpu.mem_write(address, bytes([0xC2, pop, 0]))
        # 略过 14 号窗的标题格式化，仍由 989175 返回打开结果。
        events = []

        def record(machine, address, size, data):
            """记录原调用顺序及参数，不改写按钮选择、槽位和窗口启用位。"""
            stack = machine.reg_read(UC_X86_REG_ESP)
            if address == 0x9890F7:
                machine.reg_write(UC_X86_REG_ESP, stack + 4)
                machine.reg_write(UC_X86_REG_EIP, 0x989175)
            elif address == 0xB3CB00:
                events.append(("quest", game.read(game.read(stack + 4)), game.read(stack + 8)))
            elif address in (0xB3CA20, 0x951100, 0x953440):
                events.append((address, game.read(stack + 4)))
            elif address in (0xB3DB10, 0x986100):
                events.append(address)

        cpu.hook_add(UC_HOOK_CODE, record)
        game.call(game.read(game.read(detail) + 0x30), detail)
        self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), game.stop)
        self.assertEqual(cpu.reg_read(UC_X86_REG_ESP), game.stack + 4)
        self.assertEqual((game.read(manager + 0xD0), game.read(manager + 0xD4)), (15, 14))
        self.assertEqual([cpu.mem_read(manager + 0xD8 + k, 1)[0] for k in (15, 9, 14)], [1, 0, 1])
        self.assertEqual(game.read(active + 0xC4), 5)
        return events

    def test_accept(self):
        """命令 33 写入双字节任务号并提交，随后关闭详情，恢复进行中的任务。"""
        self.assertEqual(self.replay(1, 9), [
            (0xB3CA20, 33), ("quest", 1059, 2), 0xB3DB10, 0x986100, (0x953440, 14),
        ])

    def test_full(self):
        """十项已满时只请求提示框，不发送命令，仍进入同一关闭回调。"""
        self.assertEqual(self.replay(1, 10), [(0x951100, 43), 0x986100, (0x953440, 14)])

    def test_close(self):
        """对照组点击关闭，不发送接取命令。"""
        self.assertEqual(self.replay(0, 9), [0x986100, (0x953440, 14)])


if __name__ == "__main__":
    unittest.main()
