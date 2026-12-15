"""隔离执行本地原 EXE 的 STK 类型分支；不运行游戏、文件词法器或交易流程。"""
from __future__ import annotations

import hashlib
import struct
import sys
from pathlib import Path

from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from exe_disasm import load_pe
from npk_img_probe import EXE_HASH


class OriginalStackableTypes:
    """保留原比较分支及 +A4/+E0 赋值，仅用夹具代替外部读词、比较和读整数。"""

    def __init__(self):
        """映射固定哈希的只读来源快照，全部执行发生在 Unicorn 内存。"""
        raw, base, sections, _ = load_pe(ROOT / "raw-exe/DNF.exe")
        if hashlib.sha256(raw).hexdigest() != EXE_HASH:
            raise ValueError("原 EXE 版本变化")
        self.cpu = Uc(UC_ARCH_X86, UC_MODE_32)
        end = max(rva + max(virtual, size) for _, virtual, rva, size, _ in sections)
        self.cpu.mem_map(base, (end + 0xFFF) & ~0xFFF)
        for _, _, rva, size, start in sections:
            self.cpu.mem_write(base + rva, raw[start:start + size])
        self.stack, self.object = 0x3008000, 0x3100000
        self.cpu.mem_map(0x3000000, 0x10000)
        self.cpu.mem_map(self.object, 0x1000)
        self.cpu.hook_add(UC_HOOK_CODE, self.external)

    def word(self, address):
        """读取夹具中的原格式小端四字节。"""
        return struct.unpack("<I", self.cpu.mem_read(address, 4))[0]

    def wide(self, address):
        """按原 UTF-16 字符串指针读取类型名。"""
        data = bytearray()
        for _ in range(128):
            pair = bytes(self.cpu.mem_read(address + len(data), 2))
            if pair == b"\0\0":
                return data.decode("utf-16le")
            data += pair
        raise ValueError("未结束的原字符串")

    def return_value(self, value):
        """只代替外部调用的返回值，调用方原 add esp 仍由原指令执行。"""
        stack = self.cpu.reg_read(UC_X86_REG_ESP)
        self.cpu.reg_write(UC_X86_REG_EAX, value & 0xFFFFFFFF)
        self.cpu.reg_write(UC_X86_REG_EIP, self.word(stack))
        self.cpu.reg_write(UC_X86_REG_ESP, stack + 4)

    def external(self, cpu, address, size, data):
        """固定标签匹配、提供指定类型文本和整数；原分支跳转与对象写入不作替换。"""
        if address == 0x4048D0:
            self.return_value(1)
        elif address == 0x89A4B0:
            self.return_value(1)
        elif address == 0x40E870:
            pointer = self.word(cpu.reg_read(UC_X86_REG_ESP) + 4)
            self.return_value(int(self.wide(pointer) == self.value))
        elif address == 0x899580:
            self.return_value(self.parameter)

    def evaluate(self, value, parameter):
        """执行 8D8427 至 8D9E06，只返回原对象内类型编号与原始参数。"""
        self.value, self.parameter = value, parameter
        self.cpu.mem_write(self.object, bytes(0x1000))
        self.cpu.mem_write(self.object + 0xA4, struct.pack("<I", 0xFFFFFFFF))
        for register, number in ((UC_X86_REG_ESP, self.stack), (UC_X86_REG_EBP, self.stack + 0x100),
                                 (UC_X86_REG_ESI, self.object), (UC_X86_REG_EDI, 0), (UC_X86_REG_EBX, 7)):
            self.cpu.reg_write(register, number)
        self.cpu.emu_start(0x8D8427, 0x8D9E06, count=10000)
        if self.cpu.reg_read(UC_X86_REG_EIP) != 0x8D9E06:
            raise AssertionError("原类型分支未到达公共结束位置")
        return self.word(self.object + 0xA4), self.word(self.object + 0xE0)
