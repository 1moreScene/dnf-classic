"""隔离核对 PC 原施法入口和准星参数，再通过本工程 Pad 触点与宽屏 HUD 执行。"""
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import unittest

from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI, UC_X86_REG_EIP,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)
from test_at_mechanic_learning import ROOT, OriginalGameWindows, numbers, originals


class AtMechanicTouch(unittest.TestCase):
    """桌面原指令只给出战斗判据，触点、布局和安全区使用项目的移动端适配。"""

    def test_aim_x86(self):
        """运行 700F02…700F9C 和 700FB9…700FD6，输入实际 S2、S3、S4 和替换表。"""
        source = numbers(originals()[0][50][1], 'static data')
        m = OriginalGameWindows()
        actor, table, skill = m.manager + 0x1000, m.manager + 0x5000, m.manager + 0x6000
        m.write(actor, table)
        m.write(actor + 4, 500, 300)
        for offset, field in [(0x98, 4), (0x9C, 8), (0xCC, 12)]:
            # 只替代地图坐标和朝向访问者，以原调用指令解引用同一角色。
            m.write(table + offset, m.stop + offset)
            m.cpu.mem_write(m.stop + offset, bytes([0x8B, 0x41, field, 0xC3]))
        # 受保护字段、静态取列与状态时钟由夹具按其调用约定提供。
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        m.cpu.mem_write(0x562570, bytes.fromhex('8b4424048b0481c20800'))
        m.cpu.mem_write(0xBC3B90, bytes.fromhex('8b01c3'))
        for facing, rate, values in [(0, 1000, source), (1, 1171, source), (1, 859, [0, 0, 723, 475, 930])]:
            m.write(skill, *values)
            m.write(actor + 12, facing)
            m.write(actor + 0x1ED4, rate)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack + 256)
            m.cpu.reg_write(UC_X86_REG_EBX, skill)
            m.cpu.reg_write(UC_X86_REG_EDI, 0)
            m.cpu.reg_write(UC_X86_REG_ESI, actor)
            m.cpu.emu_start(0x700F02, 0x700F9C, count=120)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x700F9C)
            self.assertEqual(struct.unpack('<5i', m.cpu.mem_read(m.stack - 20, 20)),
                             (630 if facing else 370, 300, values[2] * rate // 1000,
                              values[3] * rate // 1000, 0))
            for delta, end in [(-1, 0x70102E), (0, 0x700FD8), (1, 0x700FD8)]:
                m.write(actor + 0x1E28, values[4] + delta)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.cpu.reg_write(UC_X86_REG_EBX, skill)
                m.cpu.emu_start(0x700FB9, 0x700FD6, count=40)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x700FD6)
                m.cpu.emu_start(0x700FD6, 0x701030, count=1)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)

    def test_pad(self):
        """执行 Pad、HUD 和实际技能消费，逐份验证离屏产物为完整的宽屏 PNG。"""
        with tempfile.TemporaryDirectory() as temp:
            out = Path(os.environ.get('DNF_AT_MECHANIC_TOUCH', temp)).resolve()
            binary = os.environ.get('DNF_CLIENT_TEST_BINARY')
            cmd = ([binary, 'at_mechanic_touch_'] if binary else
                   ['cargo', 'test', '--locked', '--offline', '-p', 'dnf-client', '--lib',
                    'at_mechanic_touch_', '--'])
            result = subprocess.check_output(cmd + ['--test-threads=1'], text=True, cwd=ROOT, env=dict(
                os.environ, DNF_AT_MECHANIC_TOUCH=str(out), RUST_MIN_STACK='16777216'))
            self.assertIn('3 passed', result)
            for width, labels in ((854, ('cooldown',)), (1067, ('charge', 'full', 'cooldown', 'detonate')),
                                  (1043, ('g1', 'g2', 'g3', 'g1-return', 'g0-lock', 'g0-full', 'g0-release'))):
                for label in labels:
                    data = (out / f'touch-{width}-{label}.png').read_bytes()
                    self.assertEqual(data[:8], b'\x89PNG\r\n\x1a\n')
                    self.assertEqual(struct.unpack('>II', data[16:24]), (width, 480))


if __name__ == '__main__':
    unittest.main()
