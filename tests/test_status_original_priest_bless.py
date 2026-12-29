"""仅复核原版圣职者九项技能的附加与受体，不假设项目实现了这些技能。"""
import re
import unittest

from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_game_windows_exe import OriginalGameWindows, ROOT
from mage_evidence import Archive, decode, registry


class PriestBless(unittest.TestCase):
    """在隔离 CPU 中执行原版选帧、同队过滤和挂接参数传递。"""

    def test_source(self):
        """核对职业 4 指令和地下城一级行，天使祝福的末两项均为零。"""
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        expected = {
            7: (120000, 6, 5), 19: (52, 42, 120000), 20: (120000, 520, 520, 14, 14, 280),
            21: (200000, 60, 120, 10, 10, 20), 22: (7500, 248),
            23: (120000, 620, 0, 756, 100, 25, 5000, 212, 252, 0, 0, 0, 0),
            26: (5000, 239, 95, 79, 6000), 45: (120000, 30, 30), 53: (120000, 6, 15, 0, 0),
        }
        for entry in registry(pvf, registry(pvf, 'skill/skilllist.lst')[4]['path']):
            if entry['id'] not in expected:
                continue
            text = ' '.join(decode(pvf.read(entry['path']))[1].split())
            self.assertRegex(text, r'\[command\][^[]*\(BUFF\)[^[]*\[/command\]')
            fields = re.search(r'\[level info\] ([^\[]+)\[', text)[1].split()
            self.assertEqual(tuple(map(int, fields[1:int(fields[0]) + 1])), expected.pop(entry['id']))
        self.assertEqual(expected, {})

    def test_vtables_and_frames(self):
        """专用附加挂接和通用属性登记分开验证。原函数按有符号整数选帧。"""
        m = OriginalGameWindows()
        self.assertEqual(m.read(0xD20144 + 0x50), 0x5B5FC0)
        for table in (0xDE4B24, 0xD34AFC, 0xDE46C4, 0xDE53EC, 0xDE4804, 0xDE4764,
                      0xD1FE4C, 0xD1FEEC):
            self.assertEqual(m.read(table + 0x50), 0x578F40)
        for ability, frame in (
            ((4, 6), 1), ((10, 1), 0x37), ((11, 1), 0x36), ((34, 20), 0x39),
            ((0, 30), 1), ((1, 30), 2), ((31, 6), 2), ((3, 0), 3), ((2, 0), 4),
        ):
            self.assertEqual(m.call(0xA42BD0, m.manager, *ability), frame)

    def test_fountain_filter(self):
        """替换队伍与 +400 外部查询，以原逻辑检查生命源泉的范围受体。"""
        m = OriginalGameWindows()
        self.assertEqual(m.read(0xDE53C0 + 4), 0x5DEBF0)
        self.assertEqual(m.read(0xDE53C0 + 8), 0x5DE7E0)
        self.assertEqual(m.read(0xDE53C0 + 12), 0x5DE060)
        owner, other, table, aura = (m.manager + n * 0x1000 for n in range(4))
        m.write(aura - 0x6C, owner)
        m.write(table + 0x1D0, m.stop + 0x100)
        m.write(table + 0x400, m.stop + 0x200)
        m.cpu.mem_write(m.stop + 0x100, bytes.fromhex('8b4104c3'))
        m.cpu.mem_write(m.stop + 0x200, bytes.fromhex('8b4108c3'))
        m.write(owner, table, 4, 0)
        # 77C6A4 传 11h，577F6D 存至光环 +0C。外层检查同一对象是否应排除。
        self.assertEqual(m.cpu.mem_read(0x77C6A4, 2), bytes.fromhex('6a11'))
        for flags, accepted in [(0x11, True), (0x13, False)]:
            m.write(aura + 4, owner, 0, flags)
            m.cpu.reg_write(UC_X86_REG_ESI, owner)
            m.cpu.reg_write(UC_X86_REG_EBX, aura)
            m.cpu.emu_start(0x5783C5, 0x5783D4, count=6)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x5783D4 if accepted else 0x578412)
        self.assertEqual(m.call(0x5DE060, aura, owner) & 255, 1)
        for team, blocked, allowed in [(4, 0, 1), (4, 1, 0), (1, 0, 0)]:
            m.write(other, table, team, blocked)
            self.assertEqual(m.call(0x5DE060, aura, other) & 255, allowed)

    def test_personal(self):
        """只用帧序号替代图像指针，执行 +50 前的压栈，区分 +2D28 的受体和施法者。"""
        m = OriginalGameWindows()
        actor, target, obj, img, table = (m.manager + n * 0x4000 for n in range(5))
        m.write(actor + 0x2D28, target)
        m.write(0x108C65C, img)
        m.write(img, table)
        m.write(table + 0x10, m.stop + 0x100)
        m.cpu.mem_write(m.stop + 0x100, bytes.fromhex('c20400'))
        m.cpu.mem_write(0xBAC6E0, bytes.fromhex('8b442404c20400'))
        for start, call, category, frame in (
            (0x77578D, 0x7757C6, 0x1E, 41), (0x776E5E, 0x776E83, 0x26, 42),
            (0x7773C9, 0x7773EE, 0x27, 40), (0x778074, 0x778098, 0x48, 44),
            (0x775E5A, 0x775E7E, 0x2D, 39),
        ):
            m.write(m.stack + 12, obj)
            for reg, value in ((UC_X86_REG_EAX, table if start != 0x77578D else obj),
                               (UC_X86_REG_ECX, img), (UC_X86_REG_EDI, obj),
                               (UC_X86_REG_ESI, actor), (UC_X86_REG_EBP, m.stack),
                               (UC_X86_REG_ESP, m.stack - 256)):
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(start, call, count=48)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), call)
            sp = m.cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual([m.read(sp + n * 4) for n in range(6)],
                             [target, actor, 1, frame, category, 0xFFFFFFFF])


if __name__ == '__main__':
    unittest.main()
