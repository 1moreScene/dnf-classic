"""隔离执行 8D3360 的直接属性分支；数字词法器由输入夹具提供，保留原对象写入。"""
import struct

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI,
                               UC_X86_REG_ESP, UC_X86_REG_FPCW)

from reference_skill_exe import OriginalSkills


# 原 VA、对象偏移、原读取函数及参数个数；由固定版本反汇编逐条复核。
FIELDS = {
    '[hp max]': (0x8D3392, 0x0C, 0x899580, 1),
    '[physical attack]': (0x8D34D7, 0x28, 0x899580, 1),
    '[mp max rate]': (0x8D3491, 0x20, 0x899E60, 1),
    '[equipment physical attack]': (0x8D5816, 0x50, 0x899580, 2),
    '[equipment physical defense]': (0x8D5872, 0x60, 0x899580, 2),
    '[equipment magical attack]': (0x8D58CE, 0x70, 0x899580, 2),
    '[equipment magical defense]': (0x8D592A, 0x80, 0x899580, 2),
    '[all activestatus resistance]': (0x8D5E60, 0x190, 0x899580, 1),
    '[mp regen speed rate]': (0x8D6046, 0x1B0, 0x899610, 1),
    '[physical critical hit]': (0x8D769F, 0x1F0, 0x899610, 1),
    '[magical critical hit]': (0x8D76D5, 0x1F8, 0x899610, 1),
    '[stuck]': (0x8D770B, 0x2FC, 0x899610, 1),
    '[room list move speed rate]': (0x8D7B62, 0x35C, 0x899610, 1),
    '[anti evil]': (0x8D7B98, 0x36C, 0x899580, 1),
    '[rigidity]': (0x8D7BCE, 0x374, 0x899580, 1),
    '[fire attack]': (0x8D7C04, 0x37C, 0x899580, 1),
}


class OriginalEquipmentParser(OriginalSkills):
    """复用同版本映像和双副本保护整数，边界仅为标签匹配和数值词法器。"""

    def __init__(self):
        """创建原公共属性对象，不调用文件、窗口或网络。"""
        super().__init__()
        self.output = self.allocate(0x500)
        self.float_input = self.allocate(4)
        self.cpu.mem_write(0x899610, b'\xd9\x05' + struct.pack('<I', self.float_input) + b'\xc3')
        self.cpu.hook_add(UC_HOOK_CODE, self.external)

    def return_value(self, value, pop=0):
        """外部比较与读整数只替换返回，原调用方指令仍负责其约定的栈清理。"""
        stack = self.cpu.reg_read(UC_X86_REG_ESP)
        self.cpu.reg_write(UC_X86_REG_EAX, value & 0xFFFFFFFF)
        self.cpu.reg_write(UC_X86_REG_EIP, self.read_i(stack) & 0xFFFFFFFF)
        self.cpu.reg_write(UC_X86_REG_ESP, stack + 4 + pop)

    def external(self, cpu, address, size, data):
        """在已定位的单分支固定标签匹配；记录实际调用的原整数或浮点读取入口。"""
        if address == 0x4048D0:
            self.return_value(1)
        elif address == 0xC5ABCD:
            self.return_value(len(self.tag))
        elif address == 0x403FD0:
            self.return_value(0, 16)
        elif address in (0x899580, 0x899610):
            self.readers.append(address)
            value = self.parameters.pop(0)
            if address == 0x899580:
                self.return_value(value)
            else:
                self.cpu.mem_write(self.float_input, struct.pack('<f', value))
        elif address == 0x899E60:
            self.readers.append(address)

    def evaluate(self, tag, parameters):
        """执行到原成功出口之前，验证读取次数及原保护对象中的全部参数位模式。"""
        start, offset, reader, count = FIELDS[tag]
        self.tag, self.parameters, self.readers = tag, list(parameters), []
        for index in range(count):
            self.protect(self.output + offset + index * 8, 0)
        if tag == '[hp max]':
            # 此字段只保存池下标；8D33CF 和 8D33E4 直接取该下标，不走通用包装器。
            self.write_i(self.output + offset, self.protected_indexes[self.output + offset])
        frame = 0x200E000
        self.write_i(frame + 8, self.output)
        self.write_i(frame + 12, self.actor)
        for register, value in ((UC_X86_REG_EBP, frame), (UC_X86_REG_ESP, frame - 0x300),
                                (UC_X86_REG_ESI, self.actor), (UC_X86_REG_EBX, 0),
                                (UC_X86_REG_EDI, 7), (UC_X86_REG_FPCW, 0x27F)):
            self.cpu.reg_write(register, value)
        self.cpu.emu_start(start, 0x8D800D, count=10000)
        if self.cpu.reg_read(UC_X86_REG_EIP) != 0x8D800D:
            raise AssertionError('原属性分支未到达成功出口')
        expected = [0x899E60, 0x899610] if reader == 0x899E60 else [reader] * count
        if self.readers != expected or self.parameters:
            raise AssertionError('原参数读取入口或次数不符')
        if tag == '[hp max]':
            index = self.read_i(self.output + offset)
            copies = [(self.read_i(pool + index * 4) ^ (pool + index * 4) ^ self.key) & 0xFFFFFFFF
                      for pool in self.pool]
            if copies[0] != copies[1]:
                raise AssertionError('原 HP 双副本不一致')
            values = [struct.unpack('<i', struct.pack('<I', copies[0]))[0]]
        else:
            values = [self.call(0x402180, [], receiver=self.output + offset + index * 8)
                      for index in range(count)]
        if reader != 0x899580:
            values = [struct.unpack('<f', struct.pack('<I', value & 0xFFFFFFFF))[0] for value in values]
        return values
