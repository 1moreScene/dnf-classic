"""在本机 Citris-60 映像上核对两个 15h 的取值时刻、动作条件及 +2CC 实参。"""
import unittest

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_EIP,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_game_windows_exe import OriginalGameWindows
from test_exorcist_mastery import intercept


class Projectile(unittest.TestCase):
    """以虚拟场景和技能值代替外部服务，实际执行原版分派、取值、门槛、组参和站立请求。"""

    def setUp(self):
        """捕获原 +2CC 的十三个栈参数和 +2A0 的五个栈参数。"""
        m = self.m = OriginalGameWindows()
        self.assertEqual(m.read(0xdf389c + 0x2cc), 0x4fa8f0)
        self.calls = []
        self.actor = m.manager
        self.table = m.manager + 0x5000
        self.motion = m.manager + 0x6000
        m.write(self.actor, self.table)
        m.write(self.actor + 0xd8, self.motion)
        for offset, pop in ((0x2cc, 13), (0x2a0, 5)):
            self.slot(offset, pop, lambda sp, key=offset, count=pop: self.record(key, sp, count))

    def slot(self, offset, pop, callback):
        """在模拟角色虚表中安装外部入口，保持原 thiscall 弹栈。"""
        pc = self.m.stop + 0x100 + offset
        self.m.write(self.table + offset, pc)
        intercept(self.m, pc, pop, callback)

    def record(self, key, sp, count):
        """按 DWORD 记录原调用实参。"""
        self.calls.append((key, tuple(self.m.read(sp + 4 * i) for i in range(count))))
        return 0

    def step(self, start, end, phase):
        """保留原分支检查，调用结束时核对落点及栈平衡。"""
        m = self.m
        for reg, value in ((UC_X86_REG_ESI, self.actor), (UC_X86_REG_EDI, 0),
                           (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 512),
                           (UC_X86_REG_EAX, phase)):
            m.cpu.reg_write(reg, value)
        m.cpu.emu_start(start, end, count=200)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_ESP), m.stack - 512)

    def test_cut_release(self):
        """767A64 只在满蓄、指定附层完成且未发射时读 L2，同帧动作结束则先发射后申请站立。"""
        m = self.m
        layer = self.motion + 0x1000
        m.write(self.actor + 0x3904, layer)
        self.slot(0x6a0, 1, lambda sp: self.record('skill', sp, 1) or self.table)
        self.slot(0x670, 1, lambda sp: self.record('level', sp, 1) or level)
        self.slot(0xcc, 0, lambda sp: facing)
        self.slot(0x1dc, 0, lambda sp: 71)
        intercept(m, 0x562760, 6, lambda sp: self.record('L', sp, 6) or percent)
        intercept(m, 0x661d60, 1, lambda sp: 0)
        for level, facing, percent in [(1, 0, 137), (7, 1, 390)]:
            for full, ready, sent, done in [(0, 1, 0, 0), (1, 0, 0, 0), (1, 1, 0, 0),
                                            (1, 1, 1, 0), (1, 1, 0, 1)]:
                self.calls.clear()
                m.write(self.actor + 0x38e8, full)
                m.write(self.actor + 0x390c, sent)
                m.write(layer + 0x168, ready << 5)
                m.write(self.motion + 0x168, done << 5)
                self.step(0x767a64, 0x767b50, 1)
                expected = []
                if full and ready and not sent:
                    expected += [('skill', (100,)), ('level', (100,)), ('L', (2, level, self.actor, 71, 71, 13)),
                                 (0x2cc, (24033, percent - 100, 0, 0, 195, 0, 60, facing, 0, 0, 0, 0, 0))]
                    self.assertEqual(m.read(self.actor + 0x390c), 1)
                if done:
                    expected.append((0x2a0, (0,) * 5))
                self.assertEqual(self.calls, expected)

    def test_throw_exit(self):
        """764163 使用已组好的飞行参数和 PTL，769805 仅在阶段三的主体结束时请求站立。"""
        m = self.m
        self.slot(0x2d4, 1, lambda sp: self.record('ptl', sp, 1) or self.motion)
        for length in (6, 12):
            self.calls.clear()
            m.write(0xfc5cb0, self.table, length)
            m.write(m.stack - 0x1c, 517)
            self.step(0x76412a, 0x764169, 0)
            self.assertEqual(self.calls, [('ptl', (0xde5c4c,)),
                             (0x2cc, (24014, 517, self.motion, 0, 59, 0, 51, 4, 0, length, self.table, 0, 0))])
        for phase, done in [(2, 1), (3, 0), (3, 1)]:
            self.calls.clear()
            m.write(self.motion + 0x168, done << 5)
            self.step(0x7697e8, 0x76980b, phase)
            self.assertEqual(self.calls, [(0x2a0, (0,) * 5)] if phase == 3 and done else [])

    def test_creation_dispatch(self):
        """实际执行 4FA8F0 的控制检查与相对坐标换算，并核对两条工厂的调用和 PTL 复原。"""
        m = self.m
        self.slot(0x174, 0, lambda sp: 0)
        self.slot(0x68, 0, lambda sp: 1)
        self.slot(0xcc, 0, lambda sp: right)
        for offset, coordinate in [(0x98, 800), (0x9c, 260), (0xa0, 5)]:
            self.slot(offset, 0, lambda sp, value=coordinate: value)
        intercept(m, 0x4a8e70, 0, lambda sp: control)
        intercept(m, 0x4fa3a0, 0, lambda sp: self.record('fixed', sp, 12) or 19)

        def particle(sp):
            """运动工厂读取坐标后取反向标志。分派结束后 PTL 模板应恢复。"""
            self.record('particle', sp, 10)
            pos = tuple(m.read(self.motion + i * 4) for i in range(3))
            self.calls.append((pos, m.read(self.motion + 0x58)))
            return 23

        intercept(m, 0x4fa610, 0, particle)
        m.write(self.motion, 11, 22, 33)
        m.write(self.motion + 0x58, 9)
        for right in [0, 1]:
            sign = 1 if right else -1
            for control in [0, 1]:
                for thrown in [False, True]:
                    self.calls.clear()
                    if thrown:
                        args = (24014, 517, self.motion, 0, 59, 0, 51, 4, 0, 12, self.table, 0, 0)
                        calls = [('particle', (self.actor, 24014, 517, self.motion, 0,
                                                0, 12, self.table, 0, 0)),
                                 ((800 + sign * 59, 260, 56), 1 - right)]
                    else:
                        args = (24033, 37, 0, 0, 195, 0, 60, right, 0, 0, 0, 0, 0)
                        calls = [('fixed', (self.actor, 24033, 37, 800 + sign * 195,
                                             260, 65, right, 0, 0, 0, 0, 0))]
                    result = m.call(0x4fa8f0, self.actor, *args)
                    self.assertEqual(result, (23 if thrown else 19) if control else 0xffff)
                    self.assertEqual(self.calls, calls if control else [])
                    self.assertEqual(tuple(m.read(self.motion + i) for i in [0, 4, 8, 0x58]),
                                     (11, 22, 33, 9))
                    self.assertEqual(m.cpu.reg_read(UC_X86_REG_ESP), m.stack + 14 * 4)


if __name__ == "__main__":
    unittest.main()
