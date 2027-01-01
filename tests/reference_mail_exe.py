"""在隔离的原版映像中运行信箱页创建循环、邮件格底图和悬停分支。"""
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_game_windows_exe import OriginalGameWindows


class OriginalMailRows(OriginalGameWindows):
    """沿用固定哈希映像和私有堆，截取原控件的定位、帧号和最终绘制参数。"""

    def __init__(self):
        """仅替换分配、控件库和渲染边界，跳过文字、时间和说明框。"""
        super().__init__()
        self.children = []
        self.draws = []
        for entry, pop in [(0x401E80, 0), (0xA00240, 0), (0xBC9630, 8), (0xBC9870, 4),
                           (0xBAC6E0, 4), (0xBCBAF0, 12), (0xBA9E40, 0), (0xBA9EB0, 0),
                           (0x9FCCA0, 0), (0x9FB760, 0), (0x9FBB10, 0)]:
            self.cpu.mem_write(entry, bytes([0xC2, pop, 0]))
        self.cpu.hook_add(UC_HOOK_CODE, self.boundary)

    def boundary(self, cpu, address, size, user):
        """让原函数写入行指针数组，用原调用参数定位并依次登记子控件。"""
        if address == 0x401E80:
            self.allocate(cpu, address, size, user)
        elif address == 0xA00240:
            cpu.reg_write(UC_X86_REG_EAX, cpu.reg_read(UC_X86_REG_ECX))
        elif address in (0xBC9630, 0xBC9870, 0xBAC6E0, 0xBCBAF0):
            args = cpu.reg_read(UC_X86_REG_ESP) + 4
            first = self.read(args)
            if address == 0xBC9630:
                self.write(cpu.reg_read(UC_X86_REG_ECX) + 0x14, first, self.read(args + 4))
            elif address == 0xBC9870:
                self.children.append(first)
            elif address == 0xBAC6E0:
                cpu.reg_write(UC_X86_REG_EAX, first)
            else:
                self.draws.append((first, self.read(args + 4), self.read(args + 8)))

    def rows(self, x, y):
        """使用邮件页左上角作为传入坐标，执行 9FDD50 循环直至原函数退出循环。"""
        frame = self.stack + 0x100
        self.write(self.manager + 0x90, self.manager + 0x200)
        self.write(frame - 0x14, x)
        self.children.clear()
        for register, value in [(UC_X86_REG_EBP, frame), (UC_X86_REG_ESP, self.stack),
                                (UC_X86_REG_EBX, y), (UC_X86_REG_EDI, 0), (UC_X86_REG_ESI, self.manager)]:
            self.cpu.reg_write(register, value)
        self.cpu.emu_start(0x9FDD50, 0x9FDDB5, count=1000)
        return [self.paint(row) for row in self.children]

    def paint(self, row, occupied=False, hover=False):
        """逐格执行 9FD350，设置启用位、信件指针及鼠标当前指向的控件。"""
        self.write(0x11610B0, self.manager)
        self.write(row + 0x74, self.manager if occupied else 0)
        self.write(row + 0x7C, 6, 6)
        self.write(row + 0x0C, row, 0x101)
        self.write(0x107F0A0, 0, 0, row if hover else 0)
        self.draws = []
        self.call(0x9FD350, row)
        return self.draws

    def compose(self, x, y):
        """执行 9FEE51 的坐标与行数设置，停在原字体高度查询之前。"""
        page, edit, frame = self.manager, self.manager+0x400, self.stack+0x100
        self.write(frame-0x10, y)
        self.write(page+0x14, x, y)
        self.call(0x9FB080,page)
        self.cpu.mem_write(0xBB53E0,bytes.fromhex('c2 08 00'))
        for reg,value in [(UC_X86_REG_EBX,x),(UC_X86_REG_EAX,edit),(UC_X86_REG_ESI,page),
                          (UC_X86_REG_EBP,frame),(UC_X86_REG_ESP,self.stack)]:
            self.cpu.reg_write(reg,value)
        self.cpu.emu_start(0x9FEE51,0x9FEE64,count=40)
        origin=[self.read(self.stack-8), self.read(self.stack-4)]
        self.cpu.emu_start(0x9FEE64,0x9FEE94,count=40)
        return origin, self.read(edit+0x11C), self.read(edit+0xFC)

    def attachment_hit(self, x, y):
        """仅代入两个鼠标坐标，执行 9FB260 读取初始化后的附件槽。"""
        for addr,value in [(0xBCF120,x),(0xBCF130,y)]:
            data = self.manager + 0x900 + (addr - 0xBCF120)
            self.write(data,value)
            self.cpu.mem_write(addr,b'\xa1'+data.to_bytes(4,'little')+b'\xc3')
        return bool(self.call(0x9FB260,self.manager)&255)


class OriginalGuildMail(OriginalGameWindows):
    """执行原寄信提交分支，记录命令 97 的字符串、整数写入和权限拒绝。"""

    def __init__(self):
        """替换字符集转换、对象成员读取和封包边界，职级比较和参数拼装使用原指令。"""
        super().__init__()
        self.label = self.manager + 0x4000
        self.personal = self.manager + 0x4100
        self.body = self.manager + 0x4200
        self.local = self.manager + 0x4300
        self.write(0x108C6BC, self.manager)
        self.write(0x10DC134, self.manager)
        self.write(self.manager + 0x2C, self.local)
        self.cpu.mem_write(self.label, '全体公会成员\0'.encode('utf-16le'))
        self.cpu.mem_write(self.personal, '乙方\0'.encode('utf-16le'))
        self.cpu.mem_write(self.body, '集合\0'.encode('gbk'))
        for entry, pop in [(0xB2EB90, 0), (0xC5BBED, 0), (0x402180, 0), (0x951100, 12),
                           (0xB3CA20, 4), (0x43F6B0, 4), (0xB3CB00, 8), (0xB71110, 0),
                           (0x43F640, 4), (0xB3DB10, 0)]:
            self.cpu.mem_write(entry, bytes([0xC2, pop, 0]))
            self.cpu.hook_add(UC_HOOK_CODE, self.boundary, begin=entry, end=entry)

    def boundary(self, cpu, address, size, user):
        """在原取值出口注入职级和公会编号，按写包函数入参保存原始正文。"""
        args = cpu.reg_read(UC_X86_REG_ESP) + 4
        first = self.read(args)
        if address == 0xB2EB90:
            cpu.reg_write(UC_X86_REG_EAX, self.label if first == 6586 else first)
        elif address == 0xC5BBED:
            cpu.reg_write(UC_X86_REG_EAX, int(first != self.read(args + 4)))
        elif address == 0x402180:
            assert cpu.reg_read(UC_X86_REG_ECX) == self.local + 0x1B8
            cpu.reg_write(UC_X86_REG_EAX, self.read(self.local + 0x1B8))
        elif address == 0x951100:
            self.notice = self.read(args + 4)
        elif address == 0xB3CA20:
            self.opcode = first
        elif address == 0x43F6B0:
            name = bytes(cpu.mem_read(first, 32)).decode('utf-16le', 'surrogatepass').split('\0')[0]
            self.packet.extend(self.wire(name.encode('gbk')))
        elif address == 0xB3CB00:
            self.packet.extend(cpu.mem_read(first, self.read(args + 4)))
        elif address == 0xB71110:
            cpu.reg_write(UC_X86_REG_EAX, first)
        elif address == 0x43F640:
            self.packet.extend(self.wire(bytes(cpu.mem_read(first, 32)).split(b'\0')[0]))

    @staticmethod
    def wire(raw):
        """编码边界按原字符集换算成线字符串字节数。"""
        return len(raw).to_bytes(4, 'little') + raw

    def send(self, guild, grade, group=True):
        """从正文检查后执行到一次发送或拒绝，比较群发标签和单个角色两条路径。"""
        frame = self.stack + 0x100
        name = self.label if group else self.personal
        self.opcode, self.notice, self.packet = None, None, bytearray()
        self.write(frame - 0xC, name, self.body)
        self.write(self.local + 0x1B8, guild)
        self.write(self.manager + 0x2FDC, grade)
        for reg, value in [(UC_X86_REG_EDI, name), (UC_X86_REG_EBP, frame), (UC_X86_REG_ESP, self.stack)]:
            self.cpu.reg_write(reg, value)
        self.cpu.emu_start(0x9FF7F3, 0x9FFA0C, count=220)
        return self.opcode, bytes(self.packet), self.notice
