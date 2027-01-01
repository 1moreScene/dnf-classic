"""用原鼠塔更新与皮特的物理坐标写入核对承托和解除。"""
import struct
import unittest

from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_passive_action import PassiveActionMachine


class PiperLanding(unittest.TestCase):
    """只隔离 ANI、贴图边界、物理轴存取和网络投递。"""

    def test_support(self):
        """620150 取来源而非场上其他怪物，4A5CC0 经 522090 仅允许控制席写物理记录。"""
        for local in (False, True):
            m = PassiveActionMachine()
            tower, actor, motion = m.obj, m.obj + 0x10000, m.obj + 0x14000
            vt, piper = 0xD4E164, 0xE5822C
            self.assertEqual(m.read(vt + 0x194), 0x620150)
            self.assertEqual(m.read(piper + 0x84), 0x4A5CC0)
            self.assertEqual(m.read(piper + 0x2CC), 0x4FA8F0)
            m.write(tower, vt)
            m.write(tower + 0x948, 0, 5)
            m.write(actor, piper)
            m.write(actor + 0xC8, motion)
            m.write(motion + 0x74, actor)
            m.write(motion + 8, m.slots)
            m.write(m.slots, m.stop + 0x300, m.stop + 0x310)
            m.stub(m.stop + 0x300, 1)
            m.stub(m.stop + 0x310, 2, 2)
            m.stub(0x404540, 1)
            m.stub(0x4A8E70, 0, result=int(local))
            m.stub(m.read(vt + 0x100), 0, result=m.action)
            m.stub(m.read(vt + 0x198), 0, result=actor)
            m.stub(m.read(vt + 0x98), 0, result=540)
            m.stub(m.read(vt + 0x9C), 0, result=260)
            m.stub(0xAD8030, 1, 1, result=m.custom)
            m.stub(0xAD61F0, 0, 3, result=123)
            m.stub(0x61FBC0, 0)
            for frame in (3, 4):
                m.log.clear()
                m.write(m.action + 0xF8, frame)
                m.call(0x620150, tower)
                self.assertEqual([a for pc, _, a in m.log if pc == 0xAD61F0],
                                 [[m.custom, 2, 1]] if frame > 3 else [])
                self.assertEqual([[a[0], struct.unpack("<f", struct.pack("<I", a[1]))[0]]
                                  for pc, _, a in m.log if pc == m.stop + 0x310],
                                 [[0, 540], [1, 260], [2, 123]] if local and frame > 3 else [])

    def test_release(self):
        """8782E3 进入 9 时发现已无塔，两端解除锁存，仅控制席请求并提交待机。"""
        for local in (False, True):
            m = PassiveActionMachine()
            m.write(m.obj, 0xE5822C)
            m.write(m.obj + 0x300C, 1)
            m.stub(0x876980, 0, result=0)
            m.stub(0x4A8E70, 0, result=int(local))
            m.stub(0x4FC5B0, 5, 5)
            m.stub(0x4FD040, 0)
            m.stub(0x557BF0, 0)
            for reg, value in ((UC_X86_REG_ESI, m.obj), (UC_X86_REG_EBX, 0),
                               (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x100)):
                m.cpu.reg_write(reg, value)
            m.run(0x8782E1, 0x87833C)
            self.assertEqual(m.read(m.obj + 0x300C), 0)
            self.assertEqual([a[0] for pc, _, a in m.log if pc == 0x4FC5B0], [0] if local else [])
            self.assertEqual(sum(pc == 0x4FD040 for pc, _, _ in m.log), int(local))

    def test_vertical_axis(self):
        """状态 8 与非浮空怪物的待机入口均清 Z 初速，经 4C9380 恢复无时限普通重力。"""
        m = PassiveActionMachine()
        vt = 0xE5822C
        m.write(m.obj, vt)
        m.write(m.obj + 0xC8, m.slots)
        m.stub(m.read(vt + 0x214), 0, result=0)
        m.stub(m.read(vt + 0x4C4), 3)
        m.stub(0x522130, 2, 2)
        m.stub(0x4C9260, 1, 1, result=-1500)
        m.stub(0x522C00, 2, 2)
        m.stub(0x5221C0, 2, 2)
        for start, end in ((0x4CB89E, 0x4CB8C8), (0x4CA25F, 0x4CA2D8)):
            m.log.clear()
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.run(start, end)
            self.assertEqual(m.read(m.obj + 0x1EEC), 2)
            self.assertEqual([args for pc, _, args in m.log if pc == 0x4C9260], [[0]])
            self.assertEqual([(pc, args) for pc, obj, args in m.log if obj == m.slots],
                             [(0x522130, [2, 0]), (0x522C00, [2, -1500 & 0xFFFFFFFF]),
                              (0x5221C0, [2, 0xFFFFFFFF])])

    def test_tower_throw(self):
        """509BAE 以实际 MOB 槽 8 的帧号、物件和偏移进入 +2CC，核对带 PTL 的创建分支。"""
        for local, frame, stop in ((True, 6, 0x509F7D), (False, 7, 0x509F26),
                                    (True, 7, 0x509D70)):
            m = PassiveActionMachine()
            vt = 0xE5822C
            row, ptl = m.slots, m.custom
            m.write(m.obj, vt)
            m.write(m.obj + 0xD8, m.action)
            m.write(m.action + 0xF8, frame)
            m.write(m.obj + 0x2A88, row)
            m.write(row + 0x10, 30534, 0, 6)
            for offset in (0x20, 0x30, 0x40):
                m.write(row + offset, row + 0x80)
            m.write(row + 0x58, 1)
            m.write(row + 0x60, 1)
            m.write(m.stack + 8, 1)
            m.write(m.stack - 0x18, 0)
            m.write(m.obj + 0x2AAC, row + 0x100)
            m.write(row + 0x104, row + 0x110)
            m.write(row + 0x110, ptl)
            m.stub(0x4A8E70, 0, result=int(local))
            for slot, result in ((0x174, 0), (0x68, 1), (0xCC, 1),
                                 (0x98, 540), (0x9C, 260), (0xA0, 0)):
                m.stub(m.read(vt + slot), 0, result=result)
            m.stub(0x4FA610, 0, 10)
            for reg, value in ((UC_X86_REG_ESI, m.obj), (UC_X86_REG_EBX, 0), (UC_X86_REG_EDI, 0),
                               (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x100)):
                m.cpu.reg_write(reg, value)
            m.run(0x509BAE, stop)
            self.assertEqual([a[:4] for pc, _, a in m.log if pc == 0x4FA610],
                             [[m.obj, 30534, 0, ptl]] if local and frame > 6 else [])


if __name__ == '__main__':
    unittest.main()
