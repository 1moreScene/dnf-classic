"""直接执行原 C5C294 的 x87→整数返回链，不用 Python 转换公式生成期待值。"""
from __future__ import annotations
import struct
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP, UC_X86_REG_FPCW
from reference_physics_exe import OriginalPhysics


class OriginalNumeric(OriginalPhysics):
    """固定来源机器码，输入通过完整 f64 位模式写入私有内存。"""
    def __init__(self):
        """构造只加载测试浮点数并调用原转换器的入口，不替换任何转换指令。"""
        super().__init__()
        self.entry = 0x2067000
        self.value = 0x2070000
        self.end = self.entry + 11
        self.cpu.mem_write(self.entry, b'\xdd\x05' + struct.pack('<I', self.value) + b'\xe8' +
                           struct.pack('<i', 0xc5c294 - self.end) + b'\xf4')

    def convert(self, bits):
        """读取原 EAX 的有符号低位结果，包括无效和溢出转换。"""
        self.cpu.mem_write(self.value, struct.pack('<Q', bits))
        self.cpu.reg_write(UC_X86_REG_ESP, 0x200f000)
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        self.cpu.emu_start(self.entry, self.end, count=10000)
        value = self.cpu.reg_read(UC_X86_REG_EAX)
        return value if value < 0x80000000 else value - 0x100000000
