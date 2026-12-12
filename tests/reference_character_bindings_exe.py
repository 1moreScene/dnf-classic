"""执行整个原 4E8140；仅替换容器追加、释放和虚注册接口，记录真实声明及注册顺序。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP
from reference_physics_exe import OriginalPhysics


class OriginalCharacterBindings(OriginalPhysics):
    """原指令决定键编号、间隔、重复组及注册顺序，Python 不重写这些决策。"""
    def __init__(self):
        """构造记录用的角色内存与无分配器容器接口。"""
        super().__init__()
        self.character = 0x2070000
        self.checker = 0x2075000
        self.checker_table = 0x2076000
        self.key_buffer = 0x2090000
        self.bind_key = 0x2064000
        self.bind_command = 0x2064040
        self.cpu.mem_write(self.checker, struct.pack('<I', self.checker_table))
        for slot, address, pop in ((0x14, self.bind_key, 12), (0x50, self.bind_command, 4)):
            self.write_i(self.checker_table + slot, address)
            self.cpu.mem_write(address, b'\xc2' + struct.pack('<H', pop))
        self.cpu.mem_write(0xb47280, b'\xc3')
        for address in (0x93ae60, 0x4f5b30):
            self.cpu.mem_write(address, b'\xc2\x04\x00')
            self.cpu.hook_add(UC_HOOK_CODE, self.record, begin=address, end=address)
        self.cpu.mem_write(0xc5b6da, b'\xc3')
        for address in (self.bind_key, self.bind_command):
            self.cpu.hook_add(UC_HOOK_CODE, self.record, begin=address, end=address)

    def record(self, cpu, address, size, data):
        """存储接口如实复制调用参数，不替代原初始化函数的控制流。"""
        stack, target = cpu.reg_read(UC_X86_REG_ESP), cpu.reg_read(UC_X86_REG_ECX)
        parameter = self.read_i(stack + 4)
        if address == 0x93ae60:
            self.write_i(self.key_buffer, self.read_i(parameter))
            self.cpu.mem_write(target + 4, struct.pack('<III', self.key_buffer, self.key_buffer + 4, self.key_buffer + 4))
        elif address == 0x4f5b30:
            start, end = self.read_i(parameter + 4), self.read_i(parameter + 8)
            self.units.setdefault(target, []).append(dict(keys=[self.read_i(at) for at in range(start, end, 4)],
                                                         hold_ms=self.read_i(parameter + 16), interval_ms=self.read_i(parameter + 20)))
        elif address == self.bind_key:
            self.keys.append(tuple(self.read_i(stack + at) for at in (4, 8, 12)))
        else:
            self.registered.append(parameter)

    def initialize(self):
        """选择原固定键绑定分支并运行完整初始化入口，返回实际容器内容和注册地址。"""
        self.units, self.registered, self.keys = {}, [], []
        self.cpu.mem_write(self.character, bytes(0x4000))
        stack = 0x200f000
        self.cpu.mem_write(stack, struct.pack('<III', self.stop, self.checker, 1))
        self.cpu.reg_write(UC_X86_REG_ESP, stack)
        self.cpu.reg_write(UC_X86_REG_ECX, self.character)
        self.cpu.emu_start(0x4e8140, self.stop, count=100000)
        return dict(commands=[self.units[address] for address in self.registered],
                    unregistered=[units for address, units in self.units.items() if address not in self.registered],
                    physical_keys=self.keys)
