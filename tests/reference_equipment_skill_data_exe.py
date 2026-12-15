"""执行原 89C230/89BB00；边界仅为词法输入、字符串比较和容器追加。"""
import struct

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_EIP, UC_X86_REG_ESP)
from reference_skill_exe import OriginalSkills


class OriginalEquipmentSkillData(OriginalSkills):
    """保留原职业/模式/来源分支、忽略下标行为、运算符和保护字段写入。"""

    def __init__(self):
        """建立公共记录与只读原映像，不运行来源进程。"""
        super().__init__()
        self.cpu.hook_add(UC_HOOK_CODE, self.external)

    def return_value(self, value, pop=0):
        """按原调用约定返回词法器与容器边界。"""
        stack = self.cpu.reg_read(UC_X86_REG_ESP)
        self.cpu.reg_write(UC_X86_REG_EAX, value & 0xffffffff)
        self.cpu.reg_write(UC_X86_REG_EIP, self.read_i(stack) & 0xffffffff)
        self.cpu.reg_write(UC_X86_REG_ESP, stack + 4 + pop)

    def string(self, pointer):
        """按原 UTF-16LE 字符串终止符读取本地映像或夹具字符串。"""
        value = bytearray()
        while True:
            part = self.cpu.mem_read(pointer, 2)
            if part == b'\0\0':
                return value.decode('utf-16le')
            value.extend(part)
            pointer += 2

    def write_string(self, pointer, value):
        """构造原 std::wstring 的短串和堆串布局，内存分配属于输入边界。"""
        encoded = (value + '\0').encode('utf-16le')
        self.cpu.mem_write(pointer, bytes(28))
        if len(value) <= 7:
            self.cpu.mem_write(pointer + 4, encoded)
        else:
            buffer = self.allocate(len(encoded))
            self.cpu.mem_write(buffer, encoded)
            self.write_i(pointer + 4, buffer)
        self.write_i(pointer + 20, len(value))
        self.write_i(pointer + 24, max(7, len(value)))

    def local_string(self, pointer):
        """复原 std::wstring 正文地址，不替代原解析器的判断。"""
        return self.string(self.read_i(pointer + 4) if self.read_i(pointer + 24) >= 8 else pointer + 4)

    def external(self, cpu, address, size, data):
        """输入与 std 容器隔离；枚举匹配、字段赋值和循环仍执行原指令。"""
        stack = cpu.reg_read(UC_X86_REG_ESP)
        if address == 0x89ace0:
            if not self.values:
                self.return_value(0)
            else:
                value = self.values.pop(0)
                assert isinstance(value, str)
                self.write_string(self.read_i(stack + 4), value)
                self.return_value(1)
        elif address == 0xc5abcd:
            self.return_value(len(self.string(self.read_i(stack + 4))))
        elif address == 0xc5bbed:
            a, b = [self.string(self.read_i(stack + offset)) for offset in (4, 8)]
            self.return_value((a > b) - (a < b))
        elif address == 0x403fd0:
            from unicorn.x86_const import UC_X86_REG_ECX
            a = self.local_string(cpu.reg_read(UC_X86_REG_ECX))
            b = self.string(self.read_i(stack + 12))
            self.return_value((a > b) - (a < b), 16)
        elif address == 0x4048d0:
            a = self.local_string(self.read_i(stack + 4))
            b = self.string(self.read_i(stack + 8))
            self.return_value(int(a == b))
        elif address == 0xbc78a0:
            self.number = self.values.pop(0)
            assert isinstance(self.number, int)
            self.return_value(0)
        elif address == 0x9301a0:
            self.return_value(2)
        elif address == 0x930220:
            self.return_value(self.number)
        elif address in (0xbc78e0, 0x9577f0, 0xc5abe3):
            self.return_value(0)
        elif address == 0x89dc90:
            pointer = self.read_i(stack + 4)
            record = dict(job=self.read_i(pointer), index=self.read_i(pointer + 12),
                          source=self.read_i(pointer + 32), mode=self.read_i(pointer + 36))
            for name, offset in [('skill', 4), ('operation', 16), ('amount', 24)]:
                index = self.read_i(pointer + offset + 4)
                copies = [(self.read_i(pool + index * 4) ^ (pool + index * 4) ^ self.key) & 0xffffffff for pool in self.pool]
                assert copies[0] == copies[1]
                record[name] = copies[0] if copies[0] < 0x80000000 else copies[0] - 0x100000000
            self.records.append(record)
            self.return_value(0, 4)

    def evaluate(self, records):
        """从首条职业字符串已读取的位置进入原函数，读到段结束后停止。"""
        self.reset()
        self.records = []
        self.values = list(records)
        frame = 0x200e000
        self.protect(frame - 0x4c, 0)
        self.protect(frame - 0x40, 0)
        self.protect(frame - 0x38, 0)
        self.write_string(frame - 0x28, self.values.pop(0))
        self.cpu.reg_write(UC_X86_REG_EBP, frame)
        self.cpu.reg_write(UC_X86_REG_ESP, frame - 0x200)
        self.cpu.reg_write(UC_X86_REG_EBX, 8)
        self.cpu.emu_start(0x89c286, 0x89c826, count=1000000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x89c826
        assert not self.values
        return self.records
