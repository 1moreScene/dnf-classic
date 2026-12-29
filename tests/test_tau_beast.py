"""核对牛头巨兽的原版调用参数、准备层、双席战斗及宽屏画面。"""
import struct
import subprocess
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_ESI, UC_X86_REG_EDI, UC_X86_REG_EBP

from reference_game_windows_exe import OriginalGameWindows, ROOT


class TauBeast(unittest.TestCase):
    """保留原换态和每帧分支，在调用外部对象的边界记录参数。"""

    def test_original(self):
        """执行构造尾部、原槽进入和更新，对比两种朝向与控制权。"""
        m = OriginalGameWindows()
        obj, table, ani = m.manager, m.manager + 0x4000, m.manager + 0x5000
        m.write(obj, table)
        m.write(obj + 0xd4, obj)
        m.write(obj + 0x114, obj)
        calls = []

        def stub(address, value, pop=0):
            """为隔离的外部接口提供固定返回值。"""
            m.cpu.mem_write(address, b'\xb8' + struct.pack('<I', value) + b'\xc2' + struct.pack('<H', pop))

        def capture(cpu, address, size, count):
            """在被调函数入口读取真实的栈上参数。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            calls.append((address, [m.read(sp + 4 + 4 * i) for i in range(count)]))

        for offset, value in [(0x388, obj), (0x23c, 8), (0x98, 500), (0x9c, 240), (0x100, ani)]:
            m.write(table + offset, table + 0x800 + offset * 4)
            stub(table + 0x800 + offset * 4, value)
        sound = table + 0x700
        m.write(table + 0x118, sound)
        for entry, count in [(0x470da0, 1), (0x45e4c0, 1), (0x4fa3a0, 12), (0x548e20, 2), (sound, 4)]:
            stub(entry, 0, 0 if entry == 0x4fa3a0 else 4 * count)
            m.cpu.hook_add(UC_HOOK_CODE, capture, count, begin=entry, end=entry)
        for reg, value in [(UC_X86_REG_ESI, obj), (UC_X86_REG_EDI, obj + 8),
                           (UC_X86_REG_EBP, m.stack + 0x100), (UC_X86_REG_ESP, m.stack)]:
            m.cpu.reg_write(reg, value)
        m.cpu.emu_start(0x83f264, 0x83f2b1, count=100)
        self.assertEqual(calls, [(a, [0x3fc66666]) for a in (0x470da0, 0x45e4c0, 0x45e4c0)])

        stub(0x50ef20, 0, 16)
        stub(0x50d200, 0)
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        stub(0xad8720, 1234, 4)
        m.write(table + 0xcc, table + 0x600)
        m.cpu.mem_write(table + 0x600, bytes.fromhex('8b41 04 c3'))
        m.cpu.mem_write(0x4a8e70, bytes.fromhex('8b41 08 c3'))
        for right in [0, 1]:
            for control in [0, 1]:
                m.write(obj + 4, right, control)
                for slot in [0, 1, 2]:
                    calls.clear()
                    m.write(obj + 0x20dc, slot)
                    m.call(0x83eb50, obj, 8, 0, 0, 0)
                    for frame in [0, 1, 1, 2, 3, 4, 4, 5]:
                        m.write(ani + 0xf8, frame)
                        m.call(0x83ebb0, obj)
                    expected = []
                    if slot == 0:
                        if control:
                            expected.append((0x4fa3a0, [obj, 30022, 0, 610 if right else 390,
                                                        240, 0, right, 0, 0, 0, 0, 0]))
                        expected.extend([(0x548e20, [2, 500]), (sound, [0xe64b28, 0xffffffff, 0, 0])])
                    elif slot == 2:
                        expected.extend([(sound, [0xe79ff4, 0xffffffff, 0, 0]), (0x548e20, [5, 1234])])
                    self.assertEqual(calls, expected, (right, control, slot))

    def test_replay(self):
        """在本地正式战斗与绘制路径执行两种登记、双席及左右朝向回放。"""
        packages = ('dnf-game', 'dnf-client')
        cargo = ['cargo']
        for package in packages:
            for setting in ['opt-level=0', 'debug=0']:
                cargo.extend(['--config', f'profile.test.package.{package}.{setting}'])
        subprocess.run([*cargo, 'test', '--locked', '--offline', '-p', 'dnf-game',
                        '-p', 'dnf-client', '--lib', 'tau_beast'], cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
