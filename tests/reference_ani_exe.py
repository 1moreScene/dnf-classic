"""仅在隔离 x86 内执行固定版本 ANI 读取片段，不启动游戏，不调用图像或声音接口。"""
import hashlib
import struct
from pathlib import Path

from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from tools.exe_disasm import load_pe


class OriginalAni:
    """原处理器的输入、帧与栈均映射至独立内存，仅替换已分词的整数输入。"""

    def __init__(self):
        """检查来源哈希，载入带分派表的原始指令页和公共缓冲区。"""
        raw, _, _, offset = load_pe(Path(__file__).resolve().parents[1] / "raw-exe/DNF.exe")
        if hashlib.sha256(raw).hexdigest() != "93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a":
            raise ValueError("unexpected DNF.exe")
        self.cpu = Uc(UC_ARCH_X86, UC_MODE_32)
        self.cpu.mem_map(0xADB000, 0x3000)
        self.cpu.mem_write(0xADB000, raw[offset(0xADB000):offset(0xADE000)])
        self.cpu.mem_map(0x1163000, 0x1000)
        self.cpu.mem_map(0x2000000, 0x4000)
        self.payload, self.frame, self.stack = 0x2000000, 0x2001000, 0x2003000
        self.cpu.mem_map(0x899000, 0x1000)
        self.cpu.mem_write(0x899580, b"\xc3")
        self.cpu.hook_add(UC_HOOK_CODE, self.read_integer, begin=0x899580, end=0x899580)

    def read_integer(self, cpu, address, size, data):
        """仅为原 899580 提供本次处理器的输入整数。"""
        cpu.reg_write(UC_X86_REG_EAX, next(self.integers))

    def run(self, start, end, integers=()):
        """执行到精确边界并检查所有整数都被消费，超限或错误分支均失败。"""
        self.integers = iter(integers)
        for register, value in [(UC_X86_REG_EBX, self.payload if not integers else 0),
                                (UC_X86_REG_ESI, self.frame), (UC_X86_REG_EDI, self.frame),
                                (UC_X86_REG_ESP, self.stack - 0x200), (UC_X86_REG_EBP, self.stack)]:
            self.cpu.reg_write(register, value)
        self.cpu.emu_start(start, end, count=1000)
        if self.cpu.reg_read(UC_X86_REG_EIP) != end or list(self.integers):
            raise ValueError("ANI instruction range did not complete")

    def sound_bytes(self, declared):
        """原 ADC015 在调用字符串转换函数前已推进 EBX，零长度直接转到下一个参数。"""
        self.cpu.mem_write(self.payload, struct.pack("<i", declared))
        self.run(0xADC015, 0xADC062 if declared else 0xADC132)
        return self.cpu.reg_read(UC_X86_REG_EBX) - self.payload - 4

    def binary_loop_end(self, payload):
        """读取二进制处理器实际消费的字节数与 +7C 的有符号值。"""
        self.cpu.mem_write(self.payload, payload)
        self.run(0xADC0DC, 0xADC132)
        return (self.cpu.reg_read(UC_X86_REG_EBX) - self.payload,
                struct.unpack("<i", self.cpu.mem_read(self.frame + 0x7C, 4))[0])

    def text_loop_end(self, count):
        """文本分支从原整数读取器返回处取值，检查写入的完整字段。"""
        self.run(0xADD986, 0xADD9A1, [count])
        return struct.unpack("<i", self.cpu.mem_read(self.frame + 0x7C, 4))[0]

    def color(self, numbers, spectrum=False):
        """比较文本 RGBA 与 SPECTRUM COLOR 在原内存里的四个字节。"""
        if spectrum:
            self.cpu.mem_write(self.frame + 4, struct.pack("<I", self.frame + 0x100))
            self.run(0xADCD26, 0xADCD74, numbers)
            return list(self.cpu.mem_read(self.frame + 0x10C, 4))
        self.run(0xADD2CD, 0xADD315, numbers)
        return list(self.cpu.mem_read(self.frame + 0x1C, 4))
