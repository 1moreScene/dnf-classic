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
