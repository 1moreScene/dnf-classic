"""隔离执行 Citris 原快捷键采样和冷却绘制，仅提供输入与图形边界。"""
from reference_game_windows_exe import OriginalGameWindows
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP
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

    def press(self, *held):
        """连续调用同一原管理器，取两排本帧有效边沿。"""
        self.held = held
        self.call(0x56A810, self.manager)
        flags = self.cpu.mem_read(self.manager+0x27, 6) + self.cpu.mem_read(self.manager+0x33, 6)
        return [i for i, flag in enumerate(flags) if flag]

    def cooldown(self, duration, remaining):
        """执行原计算并返回裁剪高度、透明度和结束动画帧号。"""
        self.mask = self.alpha = self.flash = None
        self.call(0x483A20, 0, 378, 441, duration, remaining)
        return self.mask, self.alpha, self.flash
