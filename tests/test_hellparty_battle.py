"""CNSealedGateOfHellDungeon 原版分派、报文与 Rust 房主/接收端回放。"""
from pathlib import Path
import subprocess
import unittest

from reference_passive_action import PassiveActionMachine

ROOT = Path(__file__).resolve().parents[1]


class HellPartyBattle(unittest.TestCase):
    """固定 EXE 的相关入口在独立 x86 映像中执行，替换外部资源、场景和网络。"""

    def test_seal_thresholds(self):
        """6C24D8 先回存单精度，再比较当前耐久。逐项核对实际触发的两个图层。"""
        for hp, count in [(80, 0), (79, 1), (60, 1), (59, 2), (40, 2), (39, 3),
                          (20, 3), (19, 4), (0, 4)]:
            m = PassiveActionMachine()
            table = m.obj + 0xC000
            m.write(m.obj, table)
            m.write(m.obj + 0xF4, m.slots)
            m.write(m.slots, *range(14))
            m.write(m.obj + 0x948, 80, 60, 40, 20)
            for offset, args, result in [(0x240, 0, hp), (0x244, 0, 100),
                                         (0x108, 1, 0), (0x104, 10, 0)]:
                m.write(table + offset, m.stop + 0x300 + offset)
                m.stub(m.stop + 0x300 + offset, args, args, result=result)
            m.stub(0x4A8E70, 0, result=0)
            m.call(0x6C24A0, m.obj)
            layers = [args[:2] for pc, _, args in m.log if pc == m.stop + 0x404]
            self.assertEqual(layers, [[100, count + 1], [200, count + 5]] if count else [])
            self.assertEqual(m.read(m.obj + 0x958), sum(1 << (8 * n) for n in range(count)))

    def test_wave_dispatch(self):
        """6C4810 分开检查怪物、APC 的波次项与实参顺序，并核对控制端。"""
        for controlling in (0, 1):
            m = PassiveActionMachine()
            m.stub(0x4A8E70, 0, result=controlling)
            m.stub(0x6C4430, 3, 3)
            m.stub(0x6C4620, 4, 4)
            m.write(m.obj + 0x91C, m.action, m.action + 32)
            m.write(m.obj + 0x92C, m.custom, m.custom + 40)
            m.write(m.action, 1050, 50, 10000, 1, 1051, 50, 10001, 2)
            m.write(m.custom, 5608, 50, 10002, 100, 2, 617, 50, 10003, 100, 1)
            m.write(m.obj + 0x964, 1)
            for wave, mob, apc in [(1, [1050, 50, 10000], [617, 50, 10003, 100]),
                                   (2, [1051, 50, 10001], [5608, 50, 10002, 100])]:
                m.log.clear()
                m.call(0x6C4810, m.obj)
                created = [(pc, args) for pc, _, args in m.log if pc in (0x6C4430, 0x6C4620)]
                self.assertEqual(created, [(0x6C4430, mob), (0x6C4620, apc)] if controlling else [])
                self.assertEqual(m.read(m.obj + 0x964), wave + 1)
                self.assertEqual(m.read(m.obj + 0x968) & 255, 0)
                self.assertEqual(m.read(m.obj + 0x974) & 255, 1)

    def test_open_seal(self):
        """第二阶段受击只放出四个守护者、一次波次和一条无正文命令。"""
        m = PassiveActionMachine()
        table = m.obj + 0xC000
        m.write(m.obj, table)
        m.write(m.obj + 0xF4, m.slots)
        m.write(m.slots, *range(14))
        m.write(m.obj + 0x95C, 1)
        m.write(m.obj + 0x968, 1)
        m.write(m.obj + 0x970, 4)
        m.write(m.obj + 0x6000 + 0x100 + 0x8C, m.stop + 0x201)
        m.write(m.custom + 0x94, m.last)
        m.write(m.last + 0xA4, 50)
        m.stub(m.stop + 0x201, 0, result=m.custom)
        for offset, count, result in [(0x108, 1, 0), (0x104, 10, 0), (0xFC, 1, 0), (0x118, 4, 0),
                                      (0xCC, 0, 1), (0xA0, 0, 0), (0x9C, 0, 172), (0x98, 0, 204),
                                      (0x380, 1, 0), (0x37C, 1, 0)]:
            m.write(table + offset, m.stop + 0x300 + offset)
            m.stub(m.stop + 0x300 + offset, count, count, result=result)
        for pc, count in [(0x6C1EA0, 0), (0x4A8E70, 0), (0x4FAB70, 16), (0x6C4810, 0),
                          (0xB3CA20, 1), (0xB3DB10, 0)]:
            m.stub(pc, count, count, result=1)
        for _ in range(2):
            m.call(0x6C52B0, m.obj, 0, 0, 0, 0, 0)
        calls = [(pc, args) for pc, _, args in m.log
                 if pc in (0x4FAB70, 0x6C4810, 0xB3CA20, 0xB3DB10)]
        guardian = [1006, 100, 50, 204, 172, 0, 1, 0, 0, 0, 65535, 0, 0, 0, 0, 0]
        self.assertEqual(calls, [(0x4FAB70, guardian)] * 4 +
                         [(0x6C4810, []), (0xB3CA20, [245]), (0xB3DB10, [])])

    def test_channel_apc(self):
        """执行 4F8420，写出 2E 的频道标志、UID、来源以及不含七字节附块的尾部。"""
        m = PassiveActionMachine()
        m.write(m.obj + 0xD4, m.custom)
        m.write(m.custom + 0x114, m.last)
        m.stub(m.read(m.read(m.obj) + 0x1F0), 0, result=0)
        m.call(0x4F8420, m.obj, 5608, 100, 50, 204, 172, 0, 1, 0, 0, 0, 10001, 1, 0, 0)
        self.assertEqual(m.packet, [0x2E, 2, 5608, 100, 50, 10001, 204, 172, 0, 1, 1,
                                    0xF001, 7, 0, 0, 0, 0])

    def test_peer(self):
        """使用真实 MAP、通知 29 与 NUDPCore 测试两波及重复报文。"""
        subprocess.run(["cargo", "test", "--locked", "--offline", "-p", "dnf-game", "--lib",
                        "seal"], cwd=ROOT, check=True)
