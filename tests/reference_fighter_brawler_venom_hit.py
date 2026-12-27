"""在隔离的原 x86 映像中重放 21019 的 13h 回调、伤害入口和两类烟层注销。"""

import struct

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
    UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_EIP,
)
from reference_game_windows_exe import OriginalGameWindows


class BlastOracle:
    """只提供现成角色、目标表行、控制权及虚表边界，保留实际计数和保护字段读写。"""

    def __init__(self):
        """装配 21019 原虚表，夹具替代所属角色查询、容器查找与外围回调。"""
        self.m = m = OriginalGameWindows()
        self.end = None
        base = m.manager
        self.obj, self.owner, self.target = base + 0x1000, base + 0x3000, base + 0x8000
        self.table, self.row, self.frame = base + 0xC000, base + 0xD000, m.stack + 0x400
        self.mirrors = [base + 0x12000, base + 0x13000]
        m.write(0x1298BC8, base + 0x11000, 0)
        m.write(base + 0x11044, *self.mirrors)
        m.write(self.obj, 0xD68964)
        m.write(self.target, self.table)
        m.write(self.table + 0x40C, 0x4BE060)
        m.write(0xD68964 + 0x198, m.stop + 0x20)
        m.cpu.mem_write(m.stop + 0x20, b'\xb8' + struct.pack('<I', self.owner) + b'\xc3')
        m.cpu.mem_write(0x578520, bytes.fromhex('8b442404c700') + struct.pack('<I', self.row) + bytes.fromhex('c20800'))
        for addr, code in [(0xC5BA03, '8b442404c3'), (0x4AA6D0, 'c20c00'),
                           (0x4A8E70, 'b801000000c3'), (0x4BBE00, 'c3'), (0x4A24B0, 'c20400')]:
            m.cpu.mem_write(addr, bytes.fromhex(code))
        for slot, code in [(0x270, 'c20c00'), (0x274, 'c20c00'), (0x278, 'c20c00'),
                           (0x240, 'b839300000c3'), (0x400, '31c0c3'), (0x410, 'c20c00'), (0x64, 'c20400')]:
            m.write(self.table + slot, m.stop + slot)
            m.cpu.mem_write(m.stop + slot, bytes.fromhex(code))
        m.cpu.hook_add(UC_HOOK_CODE, self.record)

    def record(self, cpu, addr, size, user):
        """仅记录实际分派、HP 写回值、14h 入口和 +64 注销，未自行判断超限。"""
        if addr == self.end:
            cpu.emu_stop()
            return
        if addr in (0x653720, 0x653780, 0x652B80, self.m.stop + 0x270,
                    self.m.stop + 0x274, self.m.stop + 0x278):
            self.callbacks.append(self.m.read(cpu.reg_read(UC_X86_REG_ESP) + 12) & 255)
        if addr == self.m.stop + 0x410:
            self.hp.append(self.m.read(cpu.reg_read(UC_X86_REG_ESP) + 4))
        if addr == 0x4BBE00:
            self.reports += 1
        if addr == self.m.stop + 0x64:
            self.removed += 1

    def run(self, start, end, ebx=0, esi=0):
        """运行原代码段，并防止跳至无关分支或超时被误认为到达出口。"""
        m = self.m
        self.end = end
        for reg, value in [(UC_X86_REG_EBP, self.frame), (UC_X86_REG_ESP, m.stack),
                           (UC_X86_REG_EAX, self.target), (UC_X86_REG_EDI, self.obj),
                           (UC_X86_REG_EBX, ebx), (UC_X86_REG_ESI, esi)]:
            m.cpu.reg_write(reg, value)
        m.cpu.emu_start(start, end, count=3000)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == end, hex(m.cpu.reg_read(UC_X86_REG_EIP))

    def field(self, addr, index, value):
        """提供原 402180、438B60 读取的两份一致夹具字段。"""
        self.m.write(addr, addr + index, index)
        for mirror in self.mirrors:
            slot = mirror + 4*index
            self.m.write(slot, slot ^ value)

    def current_attack(self):
        """读取原 +264 暂改和 +26C 恢复后的两份定伤与反应。"""
        values = [self.m.read(addr + 4) ^ (addr + 4) for addr in self.mirrors]
        assert values[0] == values[1]
        return [int(struct.unpack('<f', struct.pack('<I', values[0]))[0]), self.m.read(self.obj + 0x320)]

    def contact(self, before, limit, damage, stuck):
        """在目标 +274 处取样，分段执行实际伤害门槛、零结算时 HP 与 14h 分支，再恢复攻击。"""
        m = self.m
        self.callbacks, self.hp, self.reports = [], [], 0
        obj, atk = self.obj, self.obj + 0x234
        self.field(atk, 1, struct.unpack('<I', struct.pack('<f', damage))[0])
        self.field(atk + 8, 2, 0)
        self.field(atk + 0x1C, 3, 0)
        self.field(obj + 0x87C, 4, damage)
        self.field(self.target + 0x1AE4, 5, 12345)
        self.field(self.target + 0x1E78, 6, 0)
        m.write(obj + 0x320, 2)
        m.write(obj + 0x884, 2)
        m.write(self.owner + 0x3900, limit)
        m.write(self.row + 12, before)
        m.write(self.frame + 11, int(stuck))
        self.run(0x9446EB, 0x944757)
        row = dict(before=before, stuck=stuck, active=self.current_attack(), after=m.read(self.row + 12))
        row['has_damage'] = m.call(0x4700D0, atk)
        if not stuck:
            # 对照组也提供 0 点结算值，检验带定伤的攻击仍会进入 14h。
            settlement = 0
            if not row['has_damage']:
                settlement = m.call(0x4FD290, self.target, 0, 0, 100, obj, 0, 0)
                m.write(self.frame + 16, obj)
                self.run(0x4BE449, 0x4BE758, esi=self.target)
                row['reaction'] = m.read(self.frame - 4)
            m.write(self.frame - 0x18, atk, settlement)
            self.run(0x4C1D60, 0x4C1E16, esi=self.target)
            row.update(hp=self.hp, reports_if_zero=self.reports)
        self.run(0x944757, 0x94478D, esi=self.target)
        assert self.callbacks == [int(stuck)] * 6
        row.update(callbacks=len(self.callbacks), restored=self.current_attack())
        return row

    def smoke_end(self):
        """比较小烟层按透明度注销与双层烟 +1D0、+1D4 的原有符号时间比较方向。"""
        m = self.m
        m.write(self.target, self.table)
        now = 5000
        m.cpu.mem_write(0xBC3B90, b'\xb8' + struct.pack('<I', now) + b'\xc3')
        rows = []
        for elapsed in (-1000, -999, 996, 997, 999, 1000, 1499):
            m.write(self.target + 0x1D0, now - elapsed, now - elapsed)
            m.write(self.target + 0x194, 0xFFFFFFFF)
            self.removed = 0
            self.run(0x654153, 0x6541F8, esi=self.target)
            small = self.removed
            self.removed = 0
            self.run(0x6549A6, 0x6549F0, self.target + 0x50, self.target)
            rows.append([elapsed, m.read(self.target + 0x194) >> 24, small, self.removed])
        return rows

    def smoke_release(self):
        """652930、6529B0 接受确定的时钟与随机值，核验两组登记指针何时清空和较早时间优先。"""
        m = self.m
        small, big, area = self.target, self.target + 0x2000, self.owner
        m.write(area + 0x908, small)
        m.write(area + 0x920, big)
        m.write(small + 0x1D4, -1)
        m.write(big + 0x1D0, -1, -1)
        m.cpu.mem_write(0xBC3B90, b'\xb8' + struct.pack('<I', 5000) + b'\xc3')
        m.cpu.mem_write(0x92B830, b'\xa1' + struct.pack('<I', m.manager) + b'\xc3')
        rows = []
        for rng, layer in [(999, 0), (25, 0), (48, 0), (503, 1)]:
            m.write(m.manager, rng)
            m.call(0x652930, area)
            m.call(0x6529B0, area, layer)
            rows.append([rng, layer, bool(m.read(area + 0x908)), bool(m.read(area + 0x920)),
                         m.read(small + 0x1D4), m.read(big + 0x1D0), m.read(big + 0x1D4)])
        return rows
