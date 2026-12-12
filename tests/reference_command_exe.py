"""隔离调用原 CNCommandChecker::指令匹配函数 0xB46990；历史和指令为显式输入。"""
from __future__ import annotations
import struct
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP
from reference_physics_exe import OriginalPhysics


class OriginalCommands(OriginalPhysics):
    """复用固定哈希映像，不运行原输入驱动、窗口、文件或网络。"""
    def __init__(self):
        """在独立内存装入原虚表，并为标准容器提供有效的测试存储。"""
        super().__init__()
        self.checker = 0x2070000
        self.spec = 0x2080000
        self.history_data = 0x2090000
        self.unit_data = 0x20a0000
        self.key_data = 0x20b0000
        self.time_data = self.key_data + 0xff00
        # 时钟桩只读数据；逐次改写机器码可能复用模拟器翻译缓存中的旧立即数。
        self.cpu.mem_write(0xbc3b90, b'\xa1' + struct.pack('<I', self.time_data) + b'\xc3')

    def write_vector(self, address, data, count, stride):
        """写入原 nstl::vector 的首尾及容量指针，数据由测试显式控制。"""
        self.write_i(address + 4, data)
        self.write_i(address + 8, data + count * stride)
        self.write_i(address + 12, data + count * stride)

    def evaluate(self, command, history, now_ms):
        """调用原整条匹配算法和原按住查询，只有时钟读取被替换为给定毫秒数。"""
        self.cpu.mem_write(self.checker, bytes(0x100))
        self.write_i(self.checker, 0xd0a68c)
        self.write_vector(self.checker + 0x40, self.history_data, len(history), 16)
        for index, row in enumerate(history):
            self.cpu.mem_write(self.history_data + index * 16, struct.pack('<iiiBB2x', row['key'], row['pressed_at_ms'], row['duration_ms'], row['down'], row['changed']))
        self.cpu.mem_write(self.spec, bytes(0x100))
        self.write_vector(self.spec, self.unit_data, len(command['units']), 24)
        cursor = self.key_data
        for index, row in enumerate(command['units']):
            unit = self.unit_data + index * 24
            self.cpu.mem_write(unit, bytes(24))
            self.write_vector(unit, cursor, len(row['keys']), 4)
            for key in row['keys']:
                self.write_i(cursor, key)
                cursor += 4
            self.write_i(unit + 16, row['hold_ms'])
            self.write_i(unit + 20, row['interval_ms'])
        self.write_vector(self.spec + 0x10, cursor, len(command['required_held_keys']), 4)
        for key in command['required_held_keys']:
            self.write_i(cursor, key)
            cursor += 4
        self.write_i(self.spec + 0x20, ['DOWN', 'DOWN_ONCE', 'UP', 'UP_ONCE'].index(command['trigger']))
        self.write_i(self.spec + 0x24, command['state'])
        self.cpu.mem_write(self.spec + 0x28, bytes([command['enabled']]))
        self.write_i(self.time_data, now_ms)
        stack = 0x200f000
        self.cpu.mem_write(stack, struct.pack('<II', self.stop, self.spec))
        self.cpu.reg_write(UC_X86_REG_ESP, stack)
        self.cpu.reg_write(UC_X86_REG_ECX, self.checker)
        self.cpu.emu_start(0xb46990, self.stop, count=300000)
        return self.read_i(self.spec + 0x24)
