"""女枪弹药支援 82 的受体筛选和选人。施法封印、空中库存另见目录回归。"""
import unittest

from unicorn.x86_const import (
    UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_EIP,
    UC_X86_REG_ESP,
)
from reference_game_windows_exe import OriginalGameWindows


class AtSpitfireSupport(unittest.TestCase):
    """使用本机原程序对同一批队员过滤职业和生存资格，再分配方向。"""

    def setUp(self):
        """虚方法只提供每个队员的职业、阵营、退出状态或距离，保留原判定、索引与确认。"""
        self.m = m = OriginalGameWindows()
        self.owner = m.manager + 0x1000
        self.members = [m.manager + 0x5000 + i*0x3000 for i in range(4)]
        for i, ch in enumerate([self.owner, *self.members]):
            m.write(ch, m.manager, i, 1, 0, 0, 0)
        for slot, field in [(0x370, 4), (0x1d0, 8), (0x400, 12), (0x34, 16)]:
            fn = m.stop + 4*slot
            m.write(m.manager + slot, fn)
            m.cpu.mem_write(fn, bytes((0x8b, 0x41, field, 0xc3)))
        m.cpu.mem_write(0x402180, bytes.fromhex("8b01c3"))
        m.write(m.manager + 8, m.stop + 0x20)
        m.cpu.mem_write(m.stop + 0x20, bytes.fromhex("8b4114c20800"))

    def test_release_target(self):
        """执行 4E8E77、51CCE0 的接收分支，保留本次 05h 实参和场景编号查询，只替换 RTTI 转型。"""
        m = self.m
        room, vec, data = (m.manager + i for i in (0x14000, 0x14100, 0x14200))
        m.write(self.owner + 0xd4, room)
        m.write(room + 0x10, room+0x80, room+0x90)
        m.write(room + 0x80, *self.members)
        m.write(m.manager + 0x48, m.stop + 0x30)
        m.cpu.mem_write(m.stop + 0x30, bytes.fromhex('8b4104c3'))
        m.cpu.mem_write(0xc5ba03, bytes.fromhex('8b442404c3'))
        for uid in (4, 2, 3, 1):
            for length, limit, expected in [(2, 1, self.members[uid-1]), (1, 1, self.owner), (1, -1, 0)]:
                m.write(vec, 0, data, data+length*4)
                m.write(data, 1, uid)
                m.write(self.owner + 0x2d20, limit)
                m.write(self.owner + 0x2d28, 0xffffffff)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.cpu.reg_write(UC_X86_REG_EBX, vec)
                m.cpu.reg_write(UC_X86_REG_ESI, self.owner)
                m.cpu.emu_start(0x4e8e77, 0x4e8d7e, count=180)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_ESP), m.stack)
                self.assertEqual(m.read(self.owner + 0x2d28), expected)

    def test_eligibility(self):
        """执行 6FDFE0 和 4DBD00，非弹药技能走普通分支，职业 2 和 5 仍须经过同队存活检查。"""
        m = self.m
        other = self.members[0]
        for skill in (1, 2, 30, 31, 38, 57):
            for job in range(6):
                m.write(other + 4, job)
                allowed = job in (2, 5) or skill == 57
                self.assertEqual(m.call(0x6fdfe0, self.owner, skill, other) & 255, allowed)
                for field in (8, 12, 16, 0x2e48):
                    original = m.read(other + field)
                    m.write(other + field, int(not original))
                    self.assertFalse(m.call(0x6fdfe0, self.owner, skill, other) & 255)
                    m.write(other + field, original)

    def test_direction_and_distance(self):
        """执行 4E8F1C 至 4E8F84 的四席写入，随后走 4ED7ED 至 +7A8 的有符号距离比较。"""
        m = self.m
        # 4ED78F 的阶段检查和 4A8E70 使用真实指令。+16C 返回本人或既有控制者。
        m.write(m.manager + 0x16c, m.stop + 0x40)
        m.cpu.mem_write(m.stop + 0x40, bytes.fromhex("8b4118c3"))
        stage = m.manager + 0x18100
        for code, controlling, local in [(2, self.owner, self.owner), (1, self.owner, self.owner),
                                         (2, self.owner, self.members[0]), (2, 0, 0)]:
            m.write(stage, code)
            m.write(self.owner + 24, controlling)
            m.write(0x10dc134, local)
            m.cpu.reg_write(UC_X86_REG_ESI, self.owner)
            m.cpu.reg_write(UC_X86_REG_EDI, stage)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            end = 0x4ed7ae if code == 2 and controlling and controlling == local else 0x4edad8
            m.cpu.emu_start(0x4ed78f, end, count=40)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
        vector = m.manager + 0x18000
        m.write(vector, *self.members)
        for n in range(5):
            m.write(m.stack - 0x28, vector, vector + n*4)
            for reg, value in [(UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack-0x100),
                               (UC_X86_REG_ESI, self.owner), (UC_X86_REG_EDI, 0)]:
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(0x4e8f1c, 0x4e8f84, count=300)
            for i, direction in enumerate((2, 1, 3, 0)):
                actual = m.read(self.owner + 0x2d2c + 4*direction)
                self.assertEqual(actual, self.members[i] if i < n else 0)
        for i, direction in enumerate((2, 1, 3, 0)):
            for distance in (159, 160, 161):
                m.write(self.owner + 0x2d20, 160)
                m.write(self.owner + 20, distance)
                for reg, value in [(UC_X86_REG_EBX, direction), (UC_X86_REG_EDI, self.owner + 0x2d2c),
                                   (UC_X86_REG_ESP, m.stack-0x100)]:
                    m.cpu.reg_write(reg, value)
                m.cpu.emu_start(0x4ed7ed, 0x4ed82d if distance < 160 else 0x4ed835, count=100)
                sp = m.cpu.reg_read(UC_X86_REG_ESP)
                if distance < 160:
                    self.assertEqual((m.read(sp), m.read(sp + 4)), (1, self.members[i]))
                else:
                    self.assertEqual(sp, m.stack-0x100)


if __name__ == '__main__':
    unittest.main()
