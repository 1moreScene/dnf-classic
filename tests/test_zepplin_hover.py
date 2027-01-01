"""在本地 Citris-60 映像中检查多尼尔两套虚表、房间重力与下压的竖直轴。"""
import struct
import unittest

from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EIP,
                               UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_FPCW)
from reference_attack_info_exe import OriginalAttackInfo
from reference_physics_exe import ROOT
from reference_pvf import Archive


class ZepplinHover(unittest.TestCase):
    """复用原临时整数存储和物理向量。4C9260 保留实际地图门控及重力计算。"""

    def setUp(self):
        """恢复 449F70 读取的固定 0.5，使用 4A8E70 的直接控制席。"""
        self.exe = m = OriginalAttackInfo()
        m.cpu.mem_write(0x438B60, b'\xd9\x05' + struct.pack('<I', m.vector + 0x100) + b'\xc3')

    def install(self, table, z, adjustment=0, press=None):
        """按原虚表构造场景、怪物和竖直向量，+3014 由两个派生构造分别写入。"""
        m = self.exe
        m.reset()
        obj, axis = m.actor, m.obj
        m.cpu.mem_write(axis, bytes(0x220))
        m.write_i(obj, table)
        m.write_i(obj + 0xC8, axis)
        m.write_i(obj + 0x1F0, 170)
        m.write_i(obj + 0x4C8, obj)
        m.write_i(0x10DC134, obj)
        m.write_i(axis + 0x74, obj)
        m.write_i(axis + 8, 0xD23820)
        m.write_i(obj + 0xD4, m.owner)
        m.write_i(m.owner + 0x114, m.table)
        m.write_i(m.table + 0x7C0, adjustment)
        m.protect(axis + 0xE8, 0)
        m.protect(obj + 0x1EF0, 0)
        m.protect(obj + 0x1E20, 0 if press is None else 18)
        if press is not None:
            m.write_i(obj + 0x3014, press)
        m.cpu.mem_write(axis + 8 + 12, struct.pack('<f', z))
        self.assertEqual(m.read_i(table + 0x210), 0x836080)
        self.assertEqual(m.read_i(table + 0x214), 0x43E430)
        self.assertEqual(m.read_i(table + 0x4CC), 0x8360E0)

    def axis(self):
        """返回原单精度速度的位模式、带符号加速度和剩余毫秒。"""
        m = self.exe
        body = m.obj + 8
        return m.read_i(body + 0x18) & 0xFFFFFFFF, m.read_i(body + 0x24), m.read_i(body + 0x30)

    def segment(self, start, end):
        """给原指令片段提供栈和实例，确认确实抵达预期分支并读取三轴实值。"""
        m = self.exe
        m.cpu.reg_write(UC_X86_REG_ESP, 0x209F000 - 0x200)
        m.cpu.reg_write(UC_X86_REG_ECX, m.actor)
        m.cpu.reg_write(UC_X86_REG_ESI, m.actor)
        m.cpu.reg_write(UC_X86_REG_FPCW, 0x27F)
        m.cpu.emu_start(start, end, count=5000)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
        return struct.unpack('<3f', m.cpu.mem_read(m.obj + 12, 12))

    def test_map_placement(self):
        """执行普通 MAP 行的 495482 至 49558F，保留原 +210 查询和 +8C 位置写入。"""
        m = self.exe
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        rows = pvf.read('map/deadtower/015f.map').split(b'[monster]', 1)[1].split()
        _, _, _, x, y, z = first = tuple(map(int, rows[:6]))
        self.assertEqual(first, (55007, 0, 50, 557, 173, 0))
        mob = pvf.read('monster/zepplin/tower_zepplin.mob')
        height = int(mob.split(b'[floating height]', 1)[1].split()[0])
        self.assertEqual(height, 170)
        frame, row = 0x209F000, 0x2080000
        for table in (0xE2837C, 0xE27C74):
            # 后两组是对照输入，分别检查正值覆盖和非正值才使用 MAP 高度。
            for raw_z, floating, adjustment, expected in (
                (z, height, 0, 170), (80, height, -600, 60), (42, 0, 0, 42),
            ):
                with self.subTest(table=table, z=raw_z, floating=floating, adjustment=adjustment):
                    self.install(table, 0, adjustment)
                    m.write_i(m.actor + 0x1F0, floating)
                    m.write_i(frame - 0x28, row)
                    m.write_i(frame + 0xB, 0)
                    m.write_i(frame + 0xF, 0)
                    m.cpu.mem_write(row + 12, struct.pack('<3i', x, y, raw_z))
                    m.write_i(row + 0x54, -1)
                    m.cpu.reg_write(UC_X86_REG_EBP, frame)
                    self.assertEqual(self.segment(0x49545B, 0x495595), (x, y, expected))

    def test_hover(self):
        """检查地图重力分界、+A0 四舍五入、下压后回升和高于目标时的减速方向。"""
        m = self.exe
        for table in (0xE2837C, 0xE27C74):
            for adjustment, z, target, velocity, acceleration, remaining in (
                (0, 0, 170, 0x4411C618, -1000, 583),
                (0, 1, 170, 0x4411582C, -1000, 581),
                (0, 30, 170, 0x4404499E, -1000, 529),
                (0, 89.499, 170, 0x43C93F02, -1000, 402),
                (0, 89.5, 170, 0x43C80000, -1000, 400),
                (0, 254, 170, 0xC3CCF063, 1000, 409),
                (-1, 0, 84, 0x43CCF063, -1000, 409),
                (-600, 170, 60, 0xC3EA8552, 1000, 469),
            ):
                with self.subTest(table=table, adjustment=adjustment, z=z):
                    self.install(table, z, adjustment)
                    self.assertEqual(m.call(0x836080, [], m.actor), target)
                    self.assertEqual(m.call(0x43E430, [], m.actor), 170)
                    m.call(0x8360E0, [1, 0], m.actor)
                    self.assertEqual(self.axis(), (velocity, acceleration, remaining))

    def test_state_gate(self):
        """8360E0 只在状态零重算悬浮。17、18 忽略模式零，模式一、二继续交给 4C9380。"""
        m = self.exe
        for table in (0xE2837C, 0xE27C74):
            for state in (17, 18):
                for mode, expected in ((0, (0, 0, 0)), (1, (0, -1500, -1)), (2, (0, 0, -1))):
                    self.install(table, 30)
                    m.protect(m.actor + 0x1E20, state)
                    m.call(0x8360E0, [mode, 0], m.actor)
                    self.assertEqual(self.axis(), expected)

    def test_press(self):
        """执行 837316 到动作选择前的原指令，验证下压不再调用重力换算。"""
        m = self.exe
        for table, press, velocity, remaining in (
            (0xE2837C, 1, 0xC47BBE71, 335),
            (0xE27C74, 30, 0xC46520F8, 305),
        ):
            for adjustment in (0, -600):
                with self.subTest(table=table, adjustment=adjustment):
                    self.install(table, 170, adjustment, press)
                    self.segment(0x837316, 0x837365)
                    self.assertEqual(m.read_i(m.actor + 0x1F0), press)
                    self.assertEqual(self.axis(), (velocity, 3000, remaining))

    def test_stop(self):
        """下压首次触底和回升均按 +A0 的最近整数判定，在原 +8C 写回后检查精确位置。"""
        m = self.exe
        for table, press, start, placed, skipped in (
            (0xE2837C, 1, 0x8366D0, 0x836718, 0x8367B7),
            (0xE27C74, 30, 0x836DF0, 0x836E38, 0x836EDD),
        ):
            self.install(table, press + .5, press=press)
            self.assertEqual(self.segment(start, skipped)[2], press + .5)
            self.install(table, press + .499, press=press)
            self.assertEqual(self.segment(start, placed)[2], press)
            for adjustment, top in ((0, 170), (-600, 60)):
                for offset, returning in ((.501, 1), (.5, 0)):
                    self.install(table, top - offset, adjustment)
                    m.write_i(m.actor + 0x300C, 1)
                    z = self.segment(0x836CDD, 0x836D33)[2]
                    self.assertEqual(m.read_i(m.actor + 0x300C), returning)
                    self.assertAlmostEqual(z, top - offset if returning else top, places=4)


if __name__ == '__main__':
    unittest.main()
