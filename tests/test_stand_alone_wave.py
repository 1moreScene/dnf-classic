"""无双波的原版门槛、冲击波封包、逐像素牵引和 Rust 双端回放。"""
from pathlib import Path
import struct
import subprocess
import sys
import unittest

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP)

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tests'))
from reference_physics_exe import OriginalPhysics


class StandAloneWave(unittest.TestCase):
    """只替换角色存储、技能读表、目标通行及外部时钟。"""

    def test_gate(self):
        """781ED0 直接执行 +3910、+68、7819B0 的挫折层数筛选和与第 14 列的比较。"""
        m = OriginalPhysics()
        cpu = m.cpu
        m.write_i(m.obj, m.table)
        m.write_i(m.owner, m.owner_table)
        m.write_i(m.owner_table + 0x68, m.code)
        m.write_i(m.table + 0x6a0, m.code + 0x10)
        m.write_i(m.table + 0x670, m.code + 0x20)
        cpu.mem_write(m.code + 0x10, bytes.fromhex('8bc1 c20400'))
        cpu.mem_write(0x562570, bytes.fromhex('b803000000 c20800'))
        stack = m.stop + 0x5000
        m.write_i(stack, m.stop)
        cpu.mem_write(m.code, bytes.fromhex('a1') + struct.pack('<I', m.vector) + bytes.fromhex('c3'))
        cpu.mem_write(m.code + 0x20, bytes.fromhex('a1') + struct.pack('<I', m.vector + 4) + bytes.fromhex('c20400'))
        # 测试列表的元素均为能力变化对象，替代 RTTI 转换，10h 和 A0h 的筛选仍由原指令完成。
        cpu.mem_write(0xc5ba03, bytes.fromhex('8b442404 c3'))
        control = m.vector + 0x100
        start = control + 0x40
        m.write_i(m.obj + 0x1b90, control)
        m.write_i(control + 4, start)
        for installed, active, learned, count in [(0, 1, 1, 3), (1, 0, 1, 4), (1, 1, 0, 5),
                                                  (1, 1, 1, 2), (1, 1, 1, 3), (1, 1, 1, 5)]:
            m.write_i(m.obj + 0x3910, installed * m.owner)
            m.write_i(m.vector, active)
            m.write_i(m.vector + 4, learned)
            changes = [0x10, 0xa0] * count
            m.write_i(control + 8, start + len(changes)*4)
            for index, category in enumerate(changes):
                obj = m.vector + 0x200 + index*0x100
                m.write_i(start + index*4, obj)
                m.write_i(obj + 0x5c, category)
            cpu.reg_write(UC_X86_REG_ECX, m.obj)
            cpu.reg_write(UC_X86_REG_ESP, stack)
            cpu.emu_start(0x781ed0, m.stop)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EAX) & 255, installed and active and learned and count >= 3)

    def test_packet(self):
        """保留 788FB1 的权重、控制权分支以及 4F2E70 生成的实际 WORD。"""
        m = OriginalPhysics()
        cpu = m.cpu
        m.write_i(m.obj, m.table)
        for offset in (0x6a0, 0x670, 0x1dc):
            m.write_i(m.table + offset, m.code)
        cpu.mem_write(m.code, bytes.fromhex('b801000000 c20400'))
        m.write_i(m.table + 0x2cc, m.stop)
        cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        for fn, pop, table, row in [(0x4d9b00, 16, m.vector, (130, 260, 65)),
                                    (0x562570, 8, m.vector + 16, (1000, 100, 20))]:
            cpu.mem_write(table, struct.pack('<3I', *row))
            cpu.mem_write(fn, bytes.fromhex('8b442404 8b0485') + struct.pack('<IBH', table, 0xc2, pop))
        m.write_i(0xfc5cac, 2)
        m.write_i(0xfc5cb0, m.vector + 0x100)
        cpu.mem_write(0x7890aa, bytes.fromhex('e9') + struct.pack('<i', m.stop - 0x7890af))
        cpu.mem_write(0x4a8e70, bytes.fromhex('a1') + struct.pack('<I', m.vector + 32) + bytes.fromhex('c3'))
        for weight, control in [(0, 1), (1, 0), (1, 1), (3, 1), (6, 1)]:
            m.write_i(m.obj + 0x3498, weight)
            m.write_i(m.vector + 32, control)
            cpu.reg_write(UC_X86_REG_ESI, m.obj)
            cpu.reg_write(UC_X86_REG_EDI, 0)
            cpu.reg_write(UC_X86_REG_EBP, m.stop + 0x6000)
            cpu.reg_write(UC_X86_REG_ESP, m.stop + 0x5000)
            cpu.emu_start(0x788fb1, m.stop)
            sp = cpu.reg_read(UC_X86_REG_ESP)
            if not weight or not control:
                self.assertEqual(sp, m.stop + 0x5000)
                continue
            args = [m.read_i(sp + n * 4) for n in range(1, 14)]
            self.assertEqual(args[:10], [20027, 160 + 65*(weight - 1), 0, 0, 30, 1, 94, 4, 0, 2])
            self.assertEqual(cpu.mem_read(args[10], 2), struct.pack('<H', 100 + 20*(weight - 1)))

    def test_pull(self):
        """5AC180 保留双轴步长、指向、零距离和 x87 余数，只替换时间及读写坐标。"""
        m = OriginalPhysics()
        cpu = m.cpu
        m.write_i(m.obj, m.table)
        m.write_i(m.obj + 4, m.owner)
        m.write_i(m.owner, m.owner_table)
        cpu.mem_write(0x470bd0, bytes.fromhex('31c0 c20400'))
        cpu.mem_write(0xbc3b90, bytes.fromhex('a1') + struct.pack('<I', m.vector) + bytes.fromhex('c3'))
        m.write_i(m.table + 0x98, m.code)
        cpu.mem_write(m.code, bytes.fromhex('b001 c3'))
        for n, (offset, code) in enumerate([
                (0x94, '8b442404 8b448110 c20400'),
                (0x98, '8b4110 c3'),
                (0x9c, '8b4114 c3'),
                (0xb8, 'b001 c20c00'),
                (0x88, '8b442404 8b542408 89548110 c20800')]):
            ptr = m.code + 0x400 + n*32
            cpu.mem_write(ptr, bytes.fromhex(code))
            m.write_i(m.owner_table + offset, ptr)
        cpu.mem_write(m.obj + 0x78, struct.pack('<2i2f', 600, 200, 70., 40.))
        stack = m.stop + 0x5000
        m.write_i(stack, m.stop)
        for x, y, expected in [(840, 200, [(833, 200), (826, 200)]),
                               (500, 180, [(505, 183), (511, 186)]),
                               (601, 200, [(600, 200), (600, 200)])]:
            cpu.mem_write(m.owner + 16, struct.pack('<2i', x, y))
            cpu.mem_write(m.obj + 0xa0, bytes(12))
            for now, pos in zip((100, 200), expected):
                m.write_i(m.vector, now)
                cpu.reg_write(UC_X86_REG_ECX, m.obj)
                cpu.reg_write(UC_X86_REG_ESP, stack)
                cpu.emu_start(0x5ac180, m.stop)
                self.assertEqual((m.read_i(m.owner + 16), m.read_i(m.owner + 20)), pos)

    def test_replay(self):
        """禁止空测试过滤通过，兼顾客户端离屏帧和材料、技能、网络状态。"""
        result = subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-game',
                                 '-p', 'dnf-client', '--lib', '--no-fail-fast', '--',
                                 'stand_alone_wave_tests', 'swordman_render_stand_alone_wave'],
                                cwd=ROOT, capture_output=True, text=True, encoding='utf-8',
                                errors='replace')
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn('4 passed', result.stdout)
        self.assertIn('1 passed', result.stdout)


if __name__ == '__main__':
    unittest.main()
