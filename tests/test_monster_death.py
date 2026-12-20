"""在隔离映像执行怪物计时、尸块参数和普通房间角色静止分支。"""
import json
import struct
import unittest

from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from test_monster_control import DATA, OriginalMaster


SAMPLES = json.loads(DATA.with_name("monster-death.json").read_text("utf8"))


class NativeDeath(unittest.TestCase):
    """沿用房间世界及虚表夹具，保留原选择、插值、随机和字段写入。"""

    def setUp(self):
        """隔离测试只提供对象、栈帧和普通显示模式。"""
        self.u = u = OriginalMaster()
        u.write(0x108bdd8, u.module)
        u.write(u.module + 0x15c, 1)

    def run_range(self, start, end):
        """每段保留原局部变量区，确认精确停到目标地址。"""
        u, c = self.u, self.u.cpu
        for register, value in [(UC_X86_REG_EBP, u.stack), (UC_X86_REG_ESP, u.stack - 0x500),
                                (UC_X86_REG_ESI, u.obj), (UC_X86_REG_EDI, u.arr)]:
            c.reg_write(register, value)
        c.emu_start(start, end, count=5000)
        self.assertEqual(c.reg_read(UC_X86_REG_EIP), end)

    def test_delay(self):
        """原 92B830、BC7400 和整数化入口决定最终时刻，最后一百毫秒由原颜色更新代码淡出。"""
        u = self.u
        u.write(u.table + 0x244, u.table + 0x1300)
        u.cpu.mem_write(u.table + 0x1300, bytes.fromhex('8b4118 c3'))
        for hp, uid, expected in SAMPLES['delay']:
            u.write(u.obj + 0x14, uid, hp)
            self.run_range(0x50f5d3, 0x50f61d)
            duration = u.read(u.obj + 0x26b8)
            u.write(u.obj + 0x1e28, duration - 50)
            self.run_range(0x50e886, 0x50e979)
            self.assertEqual((duration, u.read(u.obj + 0x194) >> 24), (expected, 127))

    def test_pieces(self):
        """原 8815B4 根据动作设定方向，原插值决定区域、数量和缩放。"""
        u = self.u
        axis, emitter = u.arr + 0x200, u.arr + 0x300
        u.cpu.mem_write(0x404540, bytes.fromhex('8b442404 8b00 8901 c20400'))
        u.cpu.mem_write(u.arr + 0x100, bytes.fromhex('b8') + struct.pack('<I', axis) + bytes.fromhex('c3'))
        u.cpu.mem_write(u.arr + 0x110, bytes.fromhex('b8') + struct.pack('<I', emitter) + bytes.fromhex('c3'))
        u.write(u.arr, u.arr + 0x40)
        u.write(u.arr + 0x40 + 0x1c, u.arr + 0x100)
        u.write(u.arr + 0x40 + 0x24, u.arr + 0x110)
        for kind, weight, speed, tilt, count, area, angle, scale in SAMPLES['pieces']:
            u.write(u.obj + 0x1d0, kind, weight)
            self.run_range(0x8815a1, 0x881748)
            self.assertEqual([u.read(axis + k) for k in (0x22, 0x26, 0x50)], [speed, speed, tilt & 0xffffffff])
            self.assertEqual([u.read(emitter + k) for k in (4, 0x10, 0x14, 0x18, 0x2c, 0x30)],
                             [count, area, area * 2, area, angle, angle])
            self.assertEqual(u.read(u.stack - 0x1c), scale)

    def test_piece_bursts(self):
        """对洛兰哥布林执行原倍率、自动档上限及截断分支，包含评分为零时的空批次。"""
        from reference_particle import OriginalParticle
        original = OriginalParticle()
        count = SAMPLES['pieces'][0][4]
        for grade, score, expected in SAMPLES['piece_bursts']:
            bits, = struct.unpack('<I', struct.pack('<f', score))
            actual = original.burst(grade, bits, 30, count, 500, False, medium=60, life=3000)
            self.assertEqual(actual, expected, (grade, score))

    def test_rest(self):
        """执行 4ED0EA 的实际世界查询和双向切换，只替换最终的动作安装及复位接口。"""
        u = self.u
        for entry in (0x394, 0x600):
            u.write(u.table + entry, u.read(0xdf1844 + entry))
        u.write(u.table + 0xfc, u.table + 0x1300)
        u.cpu.mem_write(u.table + 0x1300, bytes.fromhex('8b442404 8981d8000000 c20400'))
        u.cpu.mem_write(0xad9bc0, bytes.fromhex('c20400'))
        waiting, rest, another = u.arr, u.arr + 4, u.arr + 8
        u.write(u.obj + 0x1af4, waiting)
        u.write(u.obj + 0x2490, rest)
        u.write(u.obj + 0x1f68, 1)
        for enemies, current, expected in [(0, waiting, rest), (1, rest, waiting),
                                            (0, another, another), (0, rest, rest)]:
            u.write(u.world + 0x12c, enemies)
            u.write(u.obj + 0xd8, current)
            self.run_range(0x4ed0ea, 0x4edad8)
            self.assertEqual(u.read(u.obj + 0xd8), expected)
