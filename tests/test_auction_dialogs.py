"""直接执行 raw-exe/DNF.exe 的拍卖筛选、登记、报价和帮助提示窗口分支。"""
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI, UC_X86_REG_EIP,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_skill_exe import OriginalSkills


class OriginalAuctionDialogs(unittest.TestCase):
    """用原虚表和指令确定窗口用的编号、位置和状态，绘制及系统调用只记录输入。"""

    def run_part(self, machine, begin, end, owner, left=0, top=0):
        """保留中段使用的局部变量、窗口寄存器和原点，检查确实到达末端。"""
        stack = 0x200f000
        for reg, value in [(UC_X86_REG_EBP, stack), (UC_X86_REG_ESP, stack-0x1000),
                           (UC_X86_REG_ESI, owner), (UC_X86_REG_EBX, left), (UC_X86_REG_EDI, top)]:
            machine.cpu.reg_write(reg, value)
        machine.write_i(stack+8, left)
        machine.cpu.emu_start(begin, end, count=5000)
        self.assertEqual(machine.cpu.reg_read(UC_X86_REG_EIP), end)

    def test_search_gate(self):
        """9603A0 读取 296 占位符、关键词长度和 268 所指的类别框当前值。"""
        m = OriginalSkills()
        box, edit, category = (m.allocate(300) for _ in range(3))
        m.write_i(m.skill+232, box)
        m.write_i(box+196, edit)
        m.write_i(m.skill+268, category)
        m.cpu.mem_write(0xba2cd0, bytes.fromhex('89c8 c3'))
        m.cpu.mem_write(0xc5abcd, bytes.fromhex('8b442404 8b00 c3'))
        for initial, length, group, allowed in [(1, 10, -1, 0), (0, 0, -1, 0), (0, 1, -1, 0),
                                                (0, 2, -1, 1), (1, 10, 0, 1), (0, 1, 121, 1)]:
            m.write_i(m.skill+296, initial)
            m.write_i(edit, length)
            m.write_i(category+136, group)
            self.assertEqual(m.call(0x9603a0, []) & 255, allowed)

    def test_rarity(self):
        """9648EC 循环跳过 4 和 5，保留原分派 9600E0 及参数次序。"""
        m = OriginalSkills()
        items = []
        m.cpu.mem_write(0xb2eb90, bytes.fromhex('8b442404 c3'))
        m.cpu.mem_write(0xb92510, bytes.fromhex('c21c00'))

        def capture(cpu, address, size, data):
            """记录组合框实际添加的词条编号和筛选值。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            items.append((m.read_i(sp+4), m.read_i(sp+8)))

        m.cpu.hook_add(UC_HOOK_CODE, capture, begin=0xb92510, end=0xb92510)
        self.run_part(m, 0x9648ec, 0x96495a, m.skill)
        self.assertEqual(items, [(60064, 6), (60093, 0), (60094, 1), (60095, 2), (60096, 3)])

    def test_registration_labels(self):
        """962E69..963137 捕获原绘制标签和实参。类型位由 483810 读取，数量不参与单价判断。"""
        m = OriginalSkills()
        font, table, item = (m.allocate(256) for _ in range(3))
        m.write_i(0x116a524, font)
        m.write_i(font, table)
        m.write_i(table+76, m.code+0xe00)
        m.write_i(table+84, m.code+0xe20)
        m.cpu.mem_write(m.code+0xe00, bytes.fromhex('c20400'))
        m.cpu.mem_write(m.code+0xe20, bytes.fromhex('c21000'))
        m.cpu.mem_write(0xb2eb90, bytes.fromhex('8b442404 c3'))
        m.cpu.mem_write(0x401cd0, b'\xc3')
        labels, args, styles = [], [], []

        def capture(cpu, address, size, data):
            """只替换字体与字符串格式化，实际绘制坐标和模板编号来自原指令。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            if address == 0x401cd0:
                args.append((m.read_i(sp+12), m.read_i(sp+16)))
            elif address == m.code+0xe00:
                styles.append(bytes(cpu.mem_read(m.read_i(sp+4), 6)))
            else:
                labels.append((m.read_i(sp+4), m.read_i(sp+8)))

        for function in (0x401cd0, m.code+0xe00, m.code+0xe20):
            m.cpu.hook_add(UC_HOOK_CODE, capture, begin=function, end=function)
        for kind, number, amount, price in [(0, 0, 0, 0), (2, 27106, 1, 99000),
                                            (1, 3171, 1, 0), (1, 3171, 4, 250)]:
            args.clear()
            labels.clear()
            styles.clear()
            m.write_i(m.skill+244, item if kind else 0)
            m.write_i(m.skill+240, price)
            m.write_i(item, 0xd29dfc if kind == 2 else 0xd377d4)
            m.write_i(item+4, kind)
            m.write_i(item+16, number)
            m.write_i(item+0x124, amount)
            self.run_part(m, 0x962e69, 0x963137, m.skill, 61, 170)
            self.assertEqual(styles, [bytes.fromhex('0001 0e01 0100')])
            self.assertEqual([key for key, value in args[:5]], list(range(60133, 60138)))
            self.assertEqual(args[5:], [(60138 if kind == 1 else 60139, price),
                                        (60139, 10000), (60140, 5)])
            self.assertEqual(labels, [(101, 200), (65, 230), (65, 257), (65, 282),
                                      (65, 306), (142, 230), (111, 306), (196, 306)])

    def test_register_button(self):
        """96260D 从两个编辑框长度判断禁用，零长度与字符串“0”分开。"""
        m = OriginalSkills()
        controls = [m.allocate(64) for _ in range(3)]
        for offset, ctl in zip([220, 224, 228], controls):
            m.write_i(m.skill+offset, ctl)
        m.cpu.mem_write(0xba2cd0, bytes.fromhex('89c8 c3'))
        m.cpu.mem_write(0xc5abcd, bytes.fromhex('8b442404 8b00 c3'))
        for left, right in [(0, 0), (0, 1), (2, 0), (1, 1), (0, 0)]:
            m.write_i(controls[0], left)
            m.write_i(controls[1], right)
            self.run_part(m, 0x96260d, 0x962653, m.skill)
            self.assertEqual(m.read_i(controls[2]+17) & 255, int(left + right > 0))

    def test_help_rectangles(self):
        """原版使用包含端点的矩形，跨过报价说明底边一像素即进入押金说明。"""
        m = OriginalSkills()
        panel, table, deposit, prices, bid = (m.allocate(128) for _ in range(5))
        m.write_i(m.skill+8, panel)
        m.write_i(panel+20, 61)
        m.write_i(panel+24, 170)
        m.write_i(panel+32, 72)
        m.write_i(table+16, m.code+0xe00)
        m.cpu.mem_write(m.code+0xe00, bytes.fromhex('8b44240489411cc20400'))
        m.cpu.mem_write(0xbc9630, bytes.fromhex('8b4424048941148b442408894118c20800'))
        for offset, control in [(256, deposit), (260, prices), (228, bid)]:
            m.write_i(m.skill+offset, control)
            m.write_i(control, table)
        for dx, dy, show in [(3,87,0), (4,87,prices), (74,135,prices), (75,135,0),
                             (4,136,deposit), (228,152,deposit), (229,152,0), (4,153,0)]:
            m.write_i(0x12907c4, 61+dx)
            m.write_i(0x12907c8, 170+dy)
            self.run_part(m, 0x9626f5, 0x9627bf, m.skill)
            for control, y in [(deposit,156), (prices,87)]:
                self.assertEqual(m.read_i(control+28), int(control == show))
                if control == show:
                    self.assertEqual((m.read_i(control+20), m.read_i(control+24)), (161, 170+y))
        for dx, dy, show in [(-1,0,0), (0,0,1), (25,72,1), (26,0,0), (10,73,0)]:
            m.write_i(0x12907c4, 61+dx)
            m.write_i(0x12907c8, 170+dy)
            self.run_part(m, 0x960f65, 0x960fb5 if show else 0x960fc9, m.skill)
            self.assertEqual(m.read_i(bid+28), show)
            if show:
                self.assertEqual((m.read_i(bid+20), m.read_i(bid+24)), (66,180))

    def test_average_reply(self):
        """保留 961B90 的数量乘法、单精度常量和 C5C294 转整数，记录编辑框赋值和焦点。"""
        m = OriginalSkills()
        item, itable, table, opening, instant = (m.allocate(128) for _ in range(5))
        for offset, control in [(220, opening), (224, instant), (244, item)]:
            m.write_i(m.skill+offset, control)
            m.write_i(control, itable if control == item else table)
            m.write_i(control+12, control+32)
        m.write_i(itable+52, m.code+0xe00)
        m.cpu.mem_write(m.code+0xe00, bytes.fromhex('8b4104c3'))
        m.write_i(table+48, m.code+0xe20)
        m.write_i(table+52, m.code+0xe20)
        m.cpu.mem_write(m.code+0xe20, b'\xc3')
        m.cpu.mem_write(0x401cd0, b'\xc3')
        amounts = []

        def capture(cpu, address, size, data):
            """仅在格式化入口读取实际传入的两个十进制金额。"""
            amounts.append(m.read_i(cpu.reg_read(UC_X86_REG_ESP)+16))

        m.cpu.hook_add(UC_HOOK_CODE, capture, begin=0x401cd0, end=0x401cd0)
        for count, price, values in [(1,-1,[]), (1,0,[0,0]), (4,251,[803,1004]),
                                     (1,100010001,[80008001,100010001])]:
            m.write_i(item+4, count)
            m.write_i(0x107f0bc, 0)
            m.write_i(0x107f0c4, 0)
            amounts.clear()
            m.call(0x961b90, [price])
            self.assertEqual(amounts, values)
            for control in (opening, instant):
                self.assertEqual(m.read_i(control+17)&255, 1)
            for addr in (0x107f0bc, 0x107f0c4):
                self.assertEqual(m.read_i(addr), opening+32)

    def test_search_ranges(self):
        """分别执行 960400、960560 表单校验和 965668 分类发包准备，检查编辑文字与发出的值。"""
        m = OriginalSkills()
        controls = [m.allocate(80) for _ in range(4)]
        table = m.allocate(64)
        for i, control in enumerate(controls):
            m.write_i(m.skill + 236 + 4*i, control)
            m.write_i(control, table)
        m.write_i(table+52, m.code+0xe00)
        m.cpu.mem_write(0xba2cd0, bytes.fromhex('8d4108 c3'))
        m.cpu.mem_write(m.code+0xe00, bytes.fromhex('8b442404 8b542408 8b0a 894808 8b4a04 89480c c3'))
        for addr in (0xc5bc83, 0xc5cd26):
            m.cpu.mem_write(addr, b'\xc3')

        def string_at(addr):
            """输入限制为两位，保留末尾结束符。"""
            return bytes(m.cpu.mem_read(addr, 8)).decode('utf-16le').split('\0')[0]

        def convert(cpu, address, size, data):
            """只替换系统库的宽字符十进制转换，保留原程序的范围判断与编辑框回写。"""
            from unicorn.x86_const import UC_X86_REG_EAX
            stack = cpu.reg_read(UC_X86_REG_ESP)
            arg = m.read_i(stack+4)
            if address == 0xc5bc83:
                cpu.reg_write(UC_X86_REG_EAX, int(string_at(arg)))
            else:
                cpu.mem_write(m.read_i(stack+8), (str(arg)+'\0').encode('utf-16le'))

        for addr in (0xc5bc83, 0xc5cd26):
            m.cpu.hook_add(UC_HOOK_CODE, convert, begin=addr, end=addr)
        for fields, validation, texts, wire in [
                (['00', '01', '00', '99'], (2, 5), ['', '1', '0', '99'], (0,31,1,1)),
                (['', '60', '', '32'], (2, 5), ['', '60', '', '32'], (0,31,0,0)),
                (['61', '', '32', ''], (1, 4), ['61', '', '32', ''], (31,31,60,60)),
                (['', '61', '03', '02'], (11, 12), ['', '61', '3', '2'], None),
                (['05', '00', '02', '00'], (1, 12), ['5', '', '2', '0'], None)]:
            for control, value in zip(controls, fields):
                m.cpu.mem_write(control+8, value.encode('utf-16le').ljust(8, b'\0'))
            self.assertEqual((m.call(0x960400, []), m.call(0x960560, [])), validation)
            self.assertEqual([string_at(c+8) for c in controls], texts)
            if wire:
                self.run_part(m, 0x965668, 0x965701, m.skill)
                self.assertEqual(tuple(m.cpu.mem_read(m.skill+399, 4)), wire)
