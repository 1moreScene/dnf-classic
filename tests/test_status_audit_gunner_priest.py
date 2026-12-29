"""以同版指令核对神枪手头顶附加和圣职者范围属性。"""
import struct
import unittest

from unicorn.x86_const import (
    UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_game_windows_exe import OriginalGameWindows


class GunnerPriest(unittest.TestCase):
    """保留查表、参数入栈、属性换算和可驱散字段写入。"""

    def test_gunner(self):
        """给两个实装入口提供头顶 IMG 索引，运行至 +50，继续执行基类字段写入和 +74。"""
        m = OriginalGameWindows()
        source, recipient = m.manager, m.manager+0x100
        effect, holder = m.manager+0x200, m.manager+0x300
        img, table = m.manager+0x400, m.manager+0x500
        m.write(0x108c65c, img)
        m.write(img, table)
        m.write(table+0x10, m.stop+0x100)
        m.cpu.mem_write(m.stop+0x100, b'\xc2\x04\x00')
        m.cpu.mem_write(0xbac6e0, b'\x8b\x44\x24\x04\xc2\x04\x00')
        for icon, enabled in ((15, 0), (17, 1), (18, 1)):
            vt = 0xd1fdac if enabled else 0xdd5824
            self.assertEqual([m.read(vt + x) for x in (0x40, 0x50, 0x74, 0x84)],
                             [0x9a00b0, 0x578f40, 0x4712d0, 0x471310])
            m.write(effect, vt)
            m.write(holder, effect)
            m.write(m.stack+8, holder, icon, recipient, effect)
            m.write(m.stack-16, icon)
            m.cpu.reg_write(UC_X86_REG_ESI, source)
            m.cpu.reg_write(UC_X86_REG_EBX, effect)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack-0x100)
            start, end = (0x728a09, 0x728a39) if enabled else (0x719dd7, 0x719e05)
            m.cpu.emu_start(start, end, count=64)
            sp = m.cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_ECX), effect)
            self.assertEqual([m.read(sp+4*i) for i in range(6)],
                             [source if enabled else recipient, source, enabled, icon, 0, 0xffffffff])
            m.cpu.reg_write(UC_X86_REG_EBP, sp-8)
            m.cpu.reg_write(UC_X86_REG_EDI, effect)
            m.cpu.emu_start(0x57908d, 0x5790a4, count=16)
            self.assertEqual(m.read(effect+0x54), icon)
            self.assertEqual(m.call(m.read(vt+0x74), effect) & 255, enabled)

    def test_retake(self):
        """执行收回武器的附加初始化与各通道插值，由 +98 写入带子层的两份不同颜色。"""
        m = OriginalGameWindows()
        e, layers, parent, child, node = [m.manager+i*0x1000 for i in range(1, 6)]
        self.assertEqual(m.read(0x77bf5a), 0xde4a84)
        m.write(e, 0xde4a84)
        self.assertEqual([m.read(m.read(e)+k) for k in (0x10, 0x50, 0x98)],
                         [0x5b6790, 0x578f40, 0x77bf70])
        m.call(0x5b65b0, e)
        self.assertEqual(m.read(e+0x88), 0xffffffff)
        m.cpu.reg_write(UC_X86_REG_EBX, 0xffffffff)
        m.cpu.reg_write(UC_X86_REG_EDI, e)
        m.cpu.reg_write(UC_X86_REG_ESI, m.manager)
        m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack-256)
        m.cpu.emu_start(0x761455, 0x76148a, count=64)
        sp = m.cpu.reg_read(UC_X86_REG_ESP)
        self.assertEqual([m.read(sp+4*i) for i in range(7)],
                         [m.manager, m.manager, 0, 0, 0, 0xffffffff, 0])
        self.assertEqual(m.read(0x761444), 500)
        self.assertEqual([m.read(e+i) for i in (0x78, 0x7c, 0x80)], [0xffffff, 0xffffffff, 500])
        m.write(e+0xb0, layers, layers+4)
        m.write(layers, parent)
        m.write(parent+0x134, node, 1)
        # ADAC97 的动画同步位已就绪，ADACB4 跳过时钟推进。
        m.write(parent+0x168, 16)
        m.write(child+0x168, 16)
        m.write(node, node+32)
        m.write(node+32, node)
        m.write(node+48, child)
        for elapsed, alpha in [(0, 0), (125, 63), (250, 127), (375, 191), (499, 254)]:
            m.write(parent+0x88, 0xaa112233)
            m.write(child+0x88, 0xbb223344)
            m.cpu.reg_write(UC_X86_REG_EBX, e)
            m.cpu.reg_write(UC_X86_REG_ESI, e+0x70)
            m.cpu.reg_write(UC_X86_REG_EDI, elapsed)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack-256)
            m.cpu.emu_start(0x5b684a, 0x5b69da, count=2048)
            self.assertEqual(m.read(parent+0x88), alpha << 24 | 0x112233)
            self.assertEqual(m.read(child+0x88), alpha << 24 | 0x223344)

    def test_priest(self):
        """将一级的五列分别交给 6B3D80 的两张跳转表，再以实际种类和截断值询问 A42BD0。"""
        m = OriginalGameWindows()
        field, effect = m.manager+0x1000, m.manager+0x2000
        m.write(effect, 0xd20144)
        m.cpu.mem_write(0x438b60, b'\xd9\x01\xc3')
        rows = [(50, 15, 5, 1), (25, 0, 25, 1), (30, 10, 30, 0x37),
                (30, 11, 30, 0x36), (30, 33, -3, 0x6e)]
        for weapon, (column, kind, amount, frame) in enumerate(rows):
            m.write(field+8, weapon)
            m.cpu.mem_write(field+12, struct.pack('<f', column))
            m.write(m.stack+8, m.manager)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack-0x100)
            m.cpu.reg_write(UC_X86_REG_EDI, field)
            m.cpu.reg_write(UC_X86_REG_ESI, effect)
            m.cpu.emu_start(0x6b3dc9, 0x6b3e50, count=32)
            sp = m.cpu.reg_read(UC_X86_REG_ESP)
            ability, percent, value = struct.unpack('<IIf', m.cpu.mem_read(sp, 12))
            self.assertEqual((ability, percent, value), (kind, 0, amount))
            m.cpu.reg_write(UC_X86_REG_ESP, sp+12)
            m.cpu.emu_start(0x6b3e56, 0x6b3ea6, count=32)
            sp = m.cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual([m.read(sp+4*i) for i in range(7)],
                             [m.manager, field-0x87c, 0, 0, 0x20+weapon, 0xffffffff, 0])
            self.assertEqual(m.read(0xfd63d8+(0x20+weapon)*4), 0)
            self.assertEqual(m.call(0xa42bd0, m.manager, ability, int(value)), frame)


if __name__ == '__main__':
    unittest.main()
