"""直接执行原 0x4FC6C0 状态参数编码与 0x4FC870 解码，不重写原七位组算法。"""
from __future__ import annotations
import struct
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP
from reference_physics_exe import OriginalPhysics


class OriginalStateArguments(OriginalPhysics):
    """沿用原映像和函数，只预分配 vector 容量以避开操作系统分配器。"""
    def __init__(self):
        """为原字节和整数容器提供各自独立且足够的容量。"""
        super().__init__()
        self.byte_vector = 0x2070000
        self.int_vector = 0x2070100
        self.byte_data = 0x2080000
        self.int_data = 0x2090000

    def call_native(self, address, receiver, argument):
        """按原 thiscall 调用单参数函数，保留同版本原辅助函数。"""
        stack = 0x200f000
        self.cpu.mem_write(stack, struct.pack('<II', self.stop, argument & 0xffffffff))
        self.cpu.reg_write(UC_X86_REG_ESP, stack)
        self.cpu.reg_write(UC_X86_REG_ECX, receiver)
        self.cpu.emu_start(address, self.stop, count=500000)

    def setup_vector(self, receiver, start):
        """预置空 vector 的首、尾、容量指针，编码时保持原追加分支。"""
        self.cpu.mem_write(receiver, struct.pack('<4I', 0, start, start, start + 0x10000))

    def encode(self, arguments):
        """逐个执行原编码函数，输出原函数追加的所有字节。"""
        self.setup_vector(self.byte_vector, self.byte_data)
        for argument in arguments:
            self.call_native(0x4fc6c0, self.byte_vector, argument)
        length = self.read_i(self.byte_vector + 8) - self.byte_data
        return bytes(self.cpu.mem_read(self.byte_data, length))

    def decode(self, data):
        """执行原批量解码函数，读取其直接写入的有符号整数。"""
        self.setup_vector(self.byte_vector, self.byte_data)
        self.cpu.mem_write(self.byte_data, data)
        self.write_i(self.byte_vector + 8, self.byte_data + len(data))
        self.setup_vector(self.int_vector, self.int_data)
        self.call_native(0x4fc870, self.byte_vector, self.int_vector)
        count = (self.read_i(self.int_vector + 8) - self.int_data) // 4
        return list(struct.unpack(f'<{count}i', self.cpu.mem_read(self.int_data, count * 4)))
