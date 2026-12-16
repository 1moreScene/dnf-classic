"""原 EQU 元素数值读取、整数安装及 4FD500→4FF120 封送；不在 Python 重写公式。"""
import struct

from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_ESI,
                               UC_X86_REG_ESP, UC_X86_REG_EIP, UC_X86_REG_FPCW)
from reference_equipment_parser_exe import OriginalEquipmentParser
from exe_disasm import ROOT, load_pe


FIELDS = {
    '[fire resistance]': (0x8D5ACA, 0xE0),
    '[water resistance]': (0x8D5B00, 0xE8),
    '[dark resistance]': (0x8D5B36, 0xF0),
    '[light resistance]': (0x8D5B6C, 0xF8),
    '[all elemental resistance]': (0x8D5BA2, 0x100),
    '[fire attack]': (0x8D7C04, 0x37C),
    '[water attack]': (0x8D7C3A, 0x384),
    '[dark attack]': (0x8D7C70, 0x38C),
    '[light attack]': (0x8D7CA6, 0x394),
}


class OriginalElementalAttributes(OriginalEquipmentParser):
    """输入词法、对象及虚表是边界，原双副本读写、f32 换算及 CRT 继续执行。"""

    def __init__(self):
        """恢复原保护浮点 getter，准备原角色所有者与属性查询虚接口。"""
        super().__init__()
        raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        self.cpu.mem_write(0x438B60, raw[offset(0x438B60):offset(0x438BCC)])
        self.target = 0x20D6000
        self.target_attributes = 0x20D8000
        self.write_i(self.actor, self.actor_table)
        self.write_i(self.target, self.actor_table)
        self.write_i(self.actor + 4, self.attributes)
        self.write_i(self.actor + 8, self.actor)
        self.write_i(self.target + 4, self.target_attributes)
        self.write_i(self.actor_table + 0x368, self.code + 0x9000)
        self.cpu.mem_write(self.code + 0x9000, bytes.fromhex('8b4104 c20400'))
        self.write_i(self.actor_table + 0x2B8, self.code + 0x9040)
        self.cpu.mem_write(self.code + 0x9040, bytes.fromhex('8b4108 c3'))

    def block(self, start, end, source=None, destination=None):
        """从完整指令边界进入原片段，不替换循环、属性读取、运算或写回。"""
        frame = 0x200E000
        for register, value in [(UC_X86_REG_EBP, frame), (UC_X86_REG_ESP, frame - 0x400),
                                (UC_X86_REG_ESI, self.output if source is None else source),
                                (UC_X86_REG_EDI, self.attributes if destination is None else destination),
                                (UC_X86_REG_FPCW, 0x27F)]:
            self.cpu.reg_write(register, value)
        self.cpu.emu_start(start, end, count=100000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == end

    def parse_field(self, tag, value):
        """读取原分支实际写出的整数，不按传入值回填期待结果。"""
        start, offset = FIELDS[tag]
        self.tag, self.parameters, self.readers = tag, [value], []
        self.protect(self.output + offset, 0)
        frame = 0x200E000
        self.write_i(frame + 8, self.output)
        self.block(start, 0x8D800D)
        assert not self.parameters and self.readers == [0x899580]
        return self.call(0x402180, [], receiver=self.output + offset)

    def install(self, resistances, reinforcement, additions):
        """原 45B969 与 45C357 分别执行四抗性/全部抗性和四强化的逐来源整数追加。"""
        for index in range(4):
            self.protect(self.attributes + 0x68 + index * 8, resistances[index])
            self.protect(self.attributes + 0xA8 + index * 8, reinforcement[index])
        for addition in additions:
            for tag, (_, offset) in FIELDS.items():
                self.protect(self.output + offset, addition.get(tag, 0))
            self.block(0x45B969, 0x45BA8D)
            self.block(0x45C357, 0x45C545)
        return dict(resistance=[self.call(0x402180, [], receiver=self.attributes + 0x68 + i * 8) for i in range(4)],
                    reinforcement=[self.call(0x402180, [], receiver=self.attributes + 0xA8 + i * 8) for i in range(4)])

    def dispatch(self, resistances, reinforcement, elements, resistance_rates=None, attack_rates=None):
        """原构造先清零，再执行整个四元素封送循环和原强化 getter；包含所有整数回绕。"""
        frame = 0x200E000
        packet = frame - 0x1E4
        self.call(0x459A50, [], receiver=packet)
        self.write_i(frame + 0x14, self.target)
        for index in range(4):
            self.cpu.mem_write(packet + 0xA + index, bytes([index in elements]))
            self.protect(self.target_attributes + 0x68 + index * 8, resistances[index])
            self.protect(self.attributes + 0xA8 + index * 8, reinforcement[index])
            for base, offset, rates in [(self.target_attributes, 0x88, resistance_rates), (self.attributes, 0xC8, attack_rates)]:
                bits, = struct.unpack('<I', struct.pack('<f', rates[index] if rates else 1.))
                self.protect(base + offset + index * 8, bits)
        self.block(0x4FD4E6, 0x4FD5CC, source=self.actor)
        return [self.read_i(packet + 0x77 + i * 4) for i in range(4)]
