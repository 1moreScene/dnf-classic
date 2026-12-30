"""在本机原映像上执行 777406 与 777416，分开核对 +750 的控制权和施法者次数。"""
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from mage_evidence import Archive, decode, registry
from reference_game_windows_exe import ROOT, OriginalGameWindows
from version_manifest import load_sources


class PriestFountain(unittest.TestCase):
    """原场景、附加构造、冷却求值与容器作为边界。职业分派、控制归属及计次使用原指令。"""

    def limits(self):
        """在两个 50325 归档中比对实际正文，从四个技能的次数表选择首级、各成长断点及最高等级。"""
        a = Archive.open(ROOT / 'dnf-client/Script.pvf')
        b = Archive.open(load_sources()['client'] / 'Script.pvf')
        self.assertEqual((a.version, b.version), (50325, 50325))
        result = {}
        for entry in registry(a, 'skill/priestskill.lst'):
            ident = entry['id']
            if ident not in (21, 51, 55, 26):
                continue
            data = a.read(entry['path'])
            self.assertEqual(data, b.read(entry['path']))
            rows = decode(data)[1].splitlines()
            for key in ('[auto limit count reduce]', '[auto cooltime apply]'):
                self.assertEqual(int(rows[rows.index(key) + 1]), 0)
            maximum = int(rows[rows.index('[maximum level]') + 1])
            values = list(map(int, rows[rows.index('[limit count]') + 1:rows.index('[/limit count]')]))
            self.assertEqual(len(values), maximum)
            result[ident] = values
        self.assertEqual(set(result), {21, 26, 51, 55})
        return result

    def test_native_release_cost(self):
        """空目标和挂接结果均不能绕过出手结算。再对照两种愈合及圣愈之风的调用实参。"""
        limits = self.limits()
        m = OriginalGameWindows()
        table = m.manager
        owner, skill, recipient = table + 0x1000, table + 0x6000, table + 0x7000
        timer = m.read(0xdf389c + 0x750)
        self.assertEqual(timer, 0x4db550)
        m.write(owner, table)
        m.write(owner + 12, skill)
        m.write(0x10dc134, owner)
        m.write(table + 0x750, timer)
        m.write(m.stack + 12, skill)
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        # +16C 取控制者，+6A0 找实例，+104/+108 是两次动作附层调用。
        for n, (offset, code) in enumerate((
            (0x16c, '8b4108c3'), (0x6a0, '8b410cc20400'),
            (0x104, 'c22800'), (0x108, 'c20400'), (0x50, 'c21000'),
        )):
            pc = m.stop + 0x100 + n * 32
            m.write(table + offset, pc)
            m.cpu.mem_write(pc, bytes.fromhex(code))
        # +750、4A8E70、5635D0、4F5F90 与 771C81 的计次内联保持原样。
        for pc, code in ((0x563460, '8b4110c20800'), (0x5613a0, 'c20400'),
                         (0x4f41f0, '8b4114c20400'), (0x4f5f30, 'c20800')):
            m.cpu.mem_write(pc, bytes.fromhex(code))
        calls = []

        def trace(cpu, pc, size, user):
            """按实际 thiscall 参数记录附加、当级冷却求值与写回。不同附加返回值覆盖失败和成功。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            this = cpu.reg_read(UC_X86_REG_ECX)
            arg = m.read(sp + 4)
            if pc == 0x777264:
                cpu.reg_write(UC_X86_REG_EBX, table)
                cpu.reg_write(UC_X86_REG_EIP, 0x7773e0)
            elif pc == m.read(table + 0x50):
                calls.append(('attach', arg, m.read(sp + 8)))
                cpu.reg_write(UC_X86_REG_EAX, m.read(owner + 24))
            elif pc == 0x771bd7:
                # 跳过 26 的名单打包和发送，控制端和非控制端于 771C6B 重新汇合。
                cpu.reg_write(UC_X86_REG_EIP, 0x771c6b)
            elif pc == timer:
                calls.append(('start', this, arg, m.read(sp + 8), m.read(sp + 12)))
            elif pc == 0x563460:
                calls.append(('rate', this, arg, m.read(sp + 8)))
            elif pc == 0x5613a0:
                calls.append(('clock', this, arg))
            elif pc == 0x4f41f0:
                calls.append(('read', this, arg))
            elif pc == 0x4f5f30:
                calls.append(('write', this, arg, m.read(sp + 8)))

        for pc in (0x777264, m.read(table + 0x50), 0x771bd7, timer,
                   0x563460, 0x5613a0, 0x4f41f0, 0x4f5f30):
            m.cpu.hook_add(UC_HOOK_CODE, trace, begin=pc, end=pc)
        for ident, entry, end in ((21, 0x77720e, 0x77741b), (51, 0x778f44, 0x778fbc),
                                  (55, 0x778f44, 0x778fbc), (26, 0x771bc8, 0x771c91)):
            values = limits[ident]
            m.write(skill + 0x20, len(values))
            for controlled in (False, True):
                for target, accepted in ([(0, 0), (recipient, 0), (owner, 1), (recipient, 1)]
                                         if ident == 21 else [(0, 0)]):
                    for level, limit in enumerate(values, 1):
                        if level not in (1, len(values)) and limit == values[level - 2]:
                            continue
                        with self.subTest(ident=ident, local=controlled, target=target,
                                          accepted=accepted, level=level):
                            calls.clear()
                            m.write(owner + 8, owner if controlled else recipient)
                            m.write(owner + 20, limit - 1, accepted)
                            m.write(owner + 0x2cf0, 1)
                            m.write(owner + 0x2cfc, ident)
                            m.write(owner + 0x2d28, target)
                            # 模拟不同等级求值的返回值，真实冷却表与修正链另有 Rust 回归。
                            m.write(skill + 16, 1003 + level)
                            m.write(m.stack - 0x24, level)
                            for reg, value in ((UC_X86_REG_ESI, owner), (UC_X86_REG_EDI, level),
                                               (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 256)):
                                m.cpu.reg_write(reg, value)
                            m.cpu.emu_start(entry, end, count=200)
                            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
                            expected = [('attach', target, owner)] if target else []
                            expected.append(('start', owner, ident, level, 0xffffffff))
                            if controlled:
                                expected.extend([('rate', skill, owner, level), ('clock', skill, 1003 + level)])
                            expected.extend([('read', owner, ident), ('write', owner, ident, limit)])
                            self.assertEqual(calls, expected)
                            self.assertEqual(m.cpu.reg_read(UC_X86_REG_ESP), m.stack - 256)
        for phase in (0, 2):
            calls.clear()
            m.write(owner + 0x2cf0, phase)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 256)
            m.cpu.reg_write(UC_X86_REG_ESI, owner)
            m.cpu.emu_start(0x77720e, 0x77742b, count=12)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x77742b)
            self.assertFalse(calls)


if __name__ == '__main__':
    unittest.main()
