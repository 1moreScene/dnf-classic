"""隔离执行 Citris 原快捷键采样和冷却绘制，仅提供输入与图形边界。"""
from reference_game_windows_exe import OriginalGameWindows
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP, UC_X86_REG_ECX, UC_X86_REG_EIP
from unicorn import UC_HOOK_CODE
import struct

class QuickSlotMachine(OriginalGameWindows):
    """保留 56A810 与 483A20 原分支，设备与图形边界仅提供按键和记录绘制调用。"""

    def __init__(self):
        """装入检查器虚表，替换隔离 CPU 中的按键接口和绘图末端。"""
        super().__init__()
        self.write(self.manager + 0x1c, self.manager + 0x100)
        self.write(self.manager + 0x100, self.manager + 0x200)
        self.write(self.manager + 0x230, self.stop + 0x100)
        for address, pop in [(self.stop+0x100, 4), (0x401280, 0), (0x4012D0, 0),
                             (0xBCBBE0, 36), (0xBA9E40, 0), (0xBA9EB0, 0),
                             (0xBAC6E0, 4), (0xBCBAF0, 12)]:
            self.cpu.mem_write(address, b'\xc2' + struct.pack('<H', pop))
            self.cpu.hook_add(UC_HOOK_CODE, self.record, begin=address, end=address)

    def record(self, cpu, address, size, user):
        """读原调用栈。两组键盘表在映像中连续，每项 16 字节。"""
        args = cpu.reg_read(UC_X86_REG_ESP) + 4
        if address == self.stop + 0x100:
            index = (self.read(args) - 0xFB5A90) // 16
            cpu.reg_write(UC_X86_REG_EAX, int(index in self.held))
        elif address == 0x401280:
            self.mask = self.read(args+12) - 441
        elif address == 0xBAC6E0:
            self.flash = self.read(args)
        elif address == 0xBCBBE0:
            self.alpha = self.read(args+24) >> 24

    def level_label(self, learned, effective, passive=False, disabled=False, explicit=-1):
        """保留原图组注册、普通模式选色和取值，仅替换图像指针与受保护整数读取。"""
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ESI, UC_X86_REG_EDI
        self.cpu.mem_write(0x402180, bytes.fromhex("8b01c3"))
        self.cpu.mem_write(0xBAC6E0, bytes.fromhex("8b442404c20400"))
        skill, mode = self.manager + 0x3000, self.manager + 0x4000
        self.write(0x108BDD8, mode)
        self.write(mode + 0x330, 0)
        self.write(skill + 0x314, learned)
        self.write(skill + 0x31c, effective)
        self.write(skill + 0x68, int(passive))
        self.write(self.stack + 0x14, explicit)
        for reg, val in [(UC_X86_REG_ESI, skill), (UC_X86_REG_ESP, self.stack - 0x100),
                         (UC_X86_REG_EBP, self.stack), (UC_X86_REG_EBX, int(disabled))]:
            self.cpu.reg_write(reg, val)
        for start, end in [(0x560DCB, 0x560E16), (0x561B97, 0x561CE1)]:
            self.cpu.emu_start(start, end, count=200)
            assert self.cpu.reg_read(UC_X86_REG_EIP) == end
        group = self.cpu.reg_read(UC_X86_REG_EDI)
        return self.read(0x10DABA0 + group * 4), self.cpu.reg_read(UC_X86_REG_EBX)

    def press(self, *held):
        """连续调用同一原管理器，取两排本帧有效边沿。"""
        self.held = held
        self.call(0x56A810, self.manager)
        flags = self.cpu.mem_read(self.manager+0x27, 6) + self.cpu.mem_read(self.manager+0x33, 6)
        return [i for i, flag in enumerate(flags) if flag]

    def character_section(self, account, name, job):
        """执行 B2DB10 到格式化调用，保留原宽字符长度、校验、替换与参数顺序。"""
        self.write(0x1164310, 0)
        self.write(0x1164ac0, 0x1164ac0)
        # 固定私有 CPU 的掩码为零，按 CFD550、CFD570 的原立即数建立校验表初值。
        for addr, pointer in [(0x1164ec8, 0xcfd580), (0x1164ecc, 0xcfd560)]:
            self.write(addr, addr + self.read(pointer))
        source = self.manager + 0x1000
        self.cpu.mem_write(source, (name + '\0').encode('utf-16-le'))
        self.cpu.mem_write(self.manager + 8, (account + '\0').encode('utf-16-le'))
        self.write(self.stack, self.stop, source, job)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.reg_write(UC_X86_REG_ECX, self.manager)
        self.cpu.emu_start(0xb2db10, 0xb2dbce, count=100000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0xb2dbce
        stack = self.cpu.reg_read(UC_X86_REG_ESP)
        fmt, user, character, crc, kind = struct.unpack('<IIIii', self.cpu.mem_read(stack + 8, 20))

        def wide(address):
            """从原缓冲区读取以零结尾的字符串。"""
            return self.cpu.mem_read(address, 128).decode('utf-16-le', 'surrogatepass').split('\0')[0]

        return wide(fmt) % (wide(user), wide(character), crc, kind)

    def cooldown(self, duration, remaining):
        """执行原计算并返回裁剪高度、透明度和结束动画帧号。"""
        self.mask = self.alpha = self.flash = None
        self.call(0x483A20, 0, 378, 441, duration, remaining)
        return self.mask, self.alpha, self.flash
