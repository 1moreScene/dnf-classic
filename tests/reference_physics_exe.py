"""在隔离 x86 CPU 中执行原 0x520B50；只替换向量存储与外部通行回调，不重写积分算法。"""
from __future__ import annotations
import hashlib
import struct
import sys
from pathlib import Path

from unicorn import Uc, UC_ARCH_X86, UC_MODE_32, UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_FPCW

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from exe_disasm import load_pe


class OriginalPhysics:
    """固定同版本原指令与常量，内存中不载入操作系统、网络、文件或窗口接口。"""
    def __init__(self):
        """映射只读来源映像的私有副本，并提供确定性的向量及通行接口。"""
        raw, base, sections, _ = load_pe(ROOT / 'raw-exe/DNF.exe')
        if hashlib.sha256(raw).hexdigest() != '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a':
            raise ValueError('original EXE hash differs')
        self.cpu = Uc(UC_ARCH_X86, UC_MODE_32)
        last = max(base + rva + max(virtual, size) for _, virtual, rva, size, _ in sections)
        self.cpu.mem_map(base, (last - base + 4095) & -4096)
        for _, _, rva, size, offset in sections:
            self.cpu.mem_write(base + rva, raw[offset:offset + size])
        self.cpu.mem_map(0, 0x10000)
        self.cpu.mem_map(0x2000000, 0x100000)
        self.obj = 0x2010000
        self.vector = 0x2020000
        self.table = 0x2030000
        self.owner = 0x2040000
        self.owner_table = 0x2050000
        self.code = 0x2060000
        self.stop = self.code + 0x1000
        self.cpu.mem_write(self.stop, b'\xf4')
        # 原积分器通过四个虚函数访问位置和速度，替换的是存储接口，不是计算。
        getter = bytes.fromhex('8b442404 d90485')
        setter = bytes.fromhex('8b442404 8b542408 891485')
        for index, data in enumerate((getter + struct.pack('<I', self.vector) + bytes.fromhex('c20400'),
                                      setter + struct.pack('<I', self.vector) + bytes.fromhex('c20800'),
                                      getter + struct.pack('<I', self.vector + 12) + bytes.fromhex('c20400'),
                                      setter + struct.pack('<I', self.vector + 12) + bytes.fromhex('c20800'))):
            address = self.code + index * 0x40
            self.cpu.mem_write(address, data)
            self.write_i(self.table + index * 4, address)
        self.check_xy = self.code + 0x200
        self.check_z = self.code + 0x240
        self.flags = self.code + 0x280
        for offset, address, pop in ((0xb8, self.check_xy, 12), (0xb4, self.check_z, 4), (0x2c, self.flags, 4)):
            self.write_i(self.owner_table + offset, address)
            self.cpu.mem_write(address, b'\xc2' + struct.pack('<H', pop))
        # 原 0x449F70 的固定 0.5 被加密包装；此桩只替换包装值读取，其余原舍入指令照常执行。
        self.write_i(0x108d90c, 1)
        self.cpu.mem_write(self.vector + 0x100, struct.pack('<f', 0.5))
        self.cpu.mem_write(0x438b60, b'\xd9\x05' + struct.pack('<I', self.vector + 0x100) + b'\xc3')
        self.cpu.hook_add(UC_HOOK_CODE, self.callback, begin=self.check_xy, end=self.flags)

    def write_i(self, address, value):
        """把有符号或地址位模式写入模拟内存。"""
        self.cpu.mem_write(address, struct.pack('<I', value & 0xffffffff))

    def read_i(self, address):
        """读取原函数的有符号参数或返回状态。"""
        return struct.unpack('<i', self.cpu.mem_read(address, 4))[0]

    def callback(self, cpu, address, size, data):
        """为原扫描循环记录整数候选点，并返回测试声明的通行结果。"""
        if address == self.flags:
            cpu.reg_write(UC_X86_REG_EAX, 0)
        elif address in (self.check_xy, self.check_z):
            stack = cpu.reg_read(UC_X86_REG_ESP)
            value = self.read_i(stack + (8 if self.axis == 1 else 4))
            self.visited.append(value)
            cpu.reg_write(UC_X86_REG_EAX, int(self.allowed[0] <= value <= self.allowed[1]))

    def advance(self, case, axis=0):
        """直接调用原逐轴函数，返回存储结果、EAX 原返回码及查询顺序。"""
        self.axis = axis
        self.allowed = case.get('allowed')
        self.visited = []
        self.cpu.mem_write(self.obj, bytes(0x200))
        self.cpu.mem_write(self.vector, bytes(24))
        self.write_i(self.obj + 8, self.table)
        state = case['axis']
        self.cpu.mem_write(self.vector + axis * 4, struct.pack('<f', state['position']))
        self.cpu.mem_write(self.vector + 12 + axis * 4, struct.pack('<f', state['velocity']))
        self.write_i(self.obj + 36 + axis * 4, state['acceleration'])
        self.write_i(self.obj + 48 + axis * 4, state['acceleration_remaining_ms'])
        if self.allowed is not None:
            self.write_i(self.obj + 0x74, self.owner)
            self.write_i(self.owner, self.owner_table)
        stack = 0x200f000
        self.cpu.mem_write(stack, struct.pack('<III', self.stop, axis, case['elapsed_ms']))
        self.cpu.reg_write(UC_X86_REG_ESP, stack)
        self.cpu.reg_write(UC_X86_REG_ECX, self.obj)
        # 原 CRT C6057A → C5C363 → __fpmath → C65614 设置 53 位有效精度。
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        self.cpu.emu_start(0x520b50, self.stop, count=300000)
        return dict(axis=dict(position=struct.unpack('<f', self.cpu.mem_read(self.vector + axis * 4, 4))[0],
                              velocity=struct.unpack('<f', self.cpu.mem_read(self.vector + 12 + axis * 4, 4))[0],
                              acceleration=self.read_i(self.obj + 36 + axis * 4),
                              acceleration_remaining_ms=self.read_i(self.obj + 48 + axis * 4)),
                    state=self.cpu.reg_read(UC_X86_REG_EAX), visited=self.visited)

    def lift_velocity(self, power, weight, jump_speed):
        """直接执行原 0x4C8BB0，将返回的 x87 值按调用者原方式写为单精度。"""
        store = self.stop + 0x20
        output = self.vector + 0x104
        self.cpu.mem_write(store, b'\xd9\x1d' + struct.pack('<I', output) + b'\xf4')
        stack = 0x200f000
        self.cpu.mem_write(stack, struct.pack('<Iiii', store, power, weight, jump_speed))
        self.cpu.reg_write(UC_X86_REG_ESP, stack)
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        self.cpu.emu_start(0x4c8bb0, store + 6, count=10000)
        return struct.unpack('<f', self.cpu.mem_read(output, 4))[0]
