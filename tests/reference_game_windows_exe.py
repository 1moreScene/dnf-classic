"""在隔离 x86 CPU 执行原窗口分层、焦点及子链命中；仅替换 CRT 分配器边界。"""
from __future__ import annotations
import hashlib
from pathlib import Path
import struct
import sys
from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from exe_disasm import load_pe


class OriginalGameWindows:
    """原指令和常量保持完整，输入数据及私有对象不连接真实进程。"""

    def __init__(self):
        """映射固定版本来源映像、测试对象和调用栈。"""
        raw, base, sections, _ = load_pe(ROOT / "raw-exe/DNF.exe")
        assert hashlib.sha256(raw).hexdigest() == "93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a"
        self.cpu = Uc(UC_ARCH_X86, UC_MODE_32)
        last = max(base + rva + max(virtual, size) for _, virtual, rva, size, _ in sections)
        self.cpu.mem_map(base, (last - base + 4095) & -4096)
        for _, _, rva, size, offset in sections:
            self.cpu.mem_write(base + rva, raw[offset:offset + size])
        self.cpu.mem_map(0x2000000, 0x100000)
        self.cpu.mem_map(0, 0x10000)
        self.manager, self.stack, self.stop = 0x2010000, 0x20E0000, 0x20F0000
        self.cursor = 0x2080000
        self.cpu.mem_write(0xC487D4, b"\xc3")
        self.cpu.mem_write(0xC5ABE3, b"\xc3")
        self.cpu.hook_add(UC_HOOK_CODE, self.allocate, begin=0xC487D4, end=0xC487D4)

    def allocate(self, cpu, address, size, user):
        """只替换 CRT 内存分配，不替换原链表插入、删除或命中判定。"""
        cpu.reg_write(UC_X86_REG_EAX, self.cursor)
        self.cursor += 0x100
        assert self.cursor < self.stack

    def write(self, address, *values):
        """按 PE32 ABI 写入整数及指针位模式。"""
        self.cpu.mem_write(address, struct.pack("<" + "I" * len(values), *(value & 0xFFFFFFFF for value in values)))

    def read(self, address):
        """读取原指令写入的三十二位字段。"""
        return struct.unpack("<I", self.cpu.mem_read(address, 4))[0]

    def call(self, entry, receiver, *arguments):
        """使用原 thiscall 入口执行至受控返回地址。"""
        self.write(self.stack, self.stop, *arguments)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.reg_write(UC_X86_REG_ECX, receiver)
        self.cpu.emu_start(entry, self.stop, count=100000)
        return self.cpu.reg_read(UC_X86_REG_EAX)

    def popup_group(self, type_id):
        """直接执行 95127B 的分组分支，不在 Python 重写两个边界比较。"""
        self.cpu.reg_write(UC_X86_REG_EBP, self.stack)
        self.write(self.stack + 8, type_id)
        self.cpu.emu_start(0x95127B, 0x951292, count=30)
        return self.cpu.reg_read(UC_X86_REG_ESI)

    def focus_on_open(self, type_id):
        """执行 9512A6 的三种说明框例外和真正的 94DE50 焦点消费者。"""
        self.cpu.mem_write(self.manager, bytes(0x2000))
        self.cpu.reg_write(UC_X86_REG_EBP, self.stack)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack - 0x100)
        self.cpu.reg_write(UC_X86_REG_EBX, 0x2020000)
        self.cpu.reg_write(UC_X86_REG_EDI, self.manager)
        self.write(self.stack + 8, type_id)
        self.cpu.emu_start(0x9512A6, 0x9512C0, count=80)
        return self.read(self.manager + 0x1A38) != 0

    def children(self, parent):
        """读取原链表最终顺序，用于比对 Rust 层内调整。"""
        head = self.read(parent + 0x60)
        node, values = self.read(head), []
        while node != head:
            assert len(values) < 32
            values.append(self.read(node + 8))
            node = self.read(node)
        return values

    def control(self, address, rect, children=(), kind=2):
        """创建原 IControl 头部、可见门和双向子链。"""
        self.cpu.mem_write(address, bytes(0x80))
        self.write(address + 8, kind, address)
        self.cpu.mem_write(address + 0x10, b"\x01\x01")
        self.write(address + 0x14, *rect)
        head = self.cursor
        self.cursor += 0x100
        self.write(head, head, head, 0)
        self.write(address + 0x60, head, 0)
        for child in children:
            self.call(0xBC9870, address, child)

    def hit(self, parent, pointer):
        """执行原反向递归命中和 CNWindow 本体移到父容器末端的逻辑。"""
        for address in [0x107F0AC, 0x107F0BC]:
            self.write(address, -1)
        self.write(0x12907C4, *pointer, 1, 0)
        return self.call(0xBC9960, parent)
