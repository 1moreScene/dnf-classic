"""从实际触点运行双枪极舞刃和共用技能，检查恢复后的 HUD 及全部宽屏帧。"""
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]


class AtRangerTouch(unittest.TestCase):
    """所有场景由真实动作、ANI、技能与 HUD 运行。"""

    def test_gunhawk_quality(self):
        """原版开始采用自动档、切换档位、创建火花计时和最后一轮选取亮光。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import (
            UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
        )
        original = OriginalGameWindows()
        cpu, manager, stack = original.cpu, original.manager, original.stack
        # 配置读取和评分仅提供外部返回值，保留原指令对 3 与手动选项的判断。
        cpu.mem_write(0x43F750, b'\xb8' + struct.pack('<I', manager) + b'\xc3')
        clock, score = manager + 0x1000, manager + 0x1100
        original.write(0xD0128C, clock)
        cpu.mem_write(clock, b'\xa1' + struct.pack('<I', clock + 0x40) + b'\xc3')
        cpu.mem_write(0x449830, b'\xd9\x05' + struct.pack('<I', score) + b'\xc3')
        cpu.mem_write(score, struct.pack('<f', 1.))
        original.write(manager + 0x10, 0)
        for grade in range(4):
            cpu.reg_write(UC_X86_REG_EAX, grade)
            cpu.reg_write(UC_X86_REG_ESP, stack)
            cpu.emu_start(0xB2D938, 0xB2D95A, count=32)
            self.assertEqual(original.read(0x114F90C), grade)
            self.assertEqual(original.read(manager + 0xC) & 255, int(grade == 3))
            cpu.emu_start(0x662757, 0x662764, count=3)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x662764 if grade else 0x6627E9)
        for tick, value in [(5000, 3), (5001, 2)]:
            original.write(clock + 0x40, tick)
            original.call(0xBB7E30, manager)
            self.assertEqual(original.read(0x114F90C), value)

        def reached(cpu, pc, size, user):
            """只在两个分支的目的地截停，不改比较结果。"""
            cpu.emu_stop()

        for goal in [0x663014, 0x663050]:
            cpu.hook_add(UC_HOOK_CODE, reached, begin=goal, end=goal)
        for stage in range(3):
            original.write(manager + 0x880, stage)
            for grade in range(4):
                original.write(0x114F90C, grade)
                cpu.reg_write(UC_X86_REG_ESI, manager)
                cpu.reg_write(UC_X86_REG_EBP, stack)
                cpu.reg_write(UC_X86_REG_ESP, stack - 0x100)
                cpu.emu_start(0x662A26, 0x662A73, count=48)
                self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x662A73)
                args = struct.unpack('<4i', cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP), 16))
                self.assertEqual(args[1:], (-1, 1, 1))
                self.assertEqual(args[0], [
                    [150, 100, 50, 2500], [120, 80, 40, 2000], [90, 60, 30, 1500]
                ][stage][grade])
                # 特意重新写当前档位，验证 66300C 在更新当帧重新采样。
                for live, count in [(2, 1), (2, 2), (2, 5), (3, 1), (1, 5)]:
                    original.write(0x114F90C, live)
                    original.write(manager + 0x8C8, count)
                    cpu.emu_start(0x662FE7, original.stop, count=32)
                    glow = stage == 2 and live == 2 and count in (1, 5)
                    self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x663014 if glow else 0x663050)

    def test_touch(self):
        """从真实布局滑动技能环，按左右朝向验证变身、衔接和退场。"""
        with tempfile.TemporaryDirectory() as directory:
            binary = os.environ.get('DNF_AT_RANGER_TOUCH_TEST_BIN')
            command = [binary] if binary else [
                'cargo', 'test', '--offline', '--locked', '-p', 'dnf-client', '--lib'
            ]
            command.append('at_ranger_touch')
            if not binary:
                command.append('--')
            command.append('--test-threads=1')
            env = dict(os.environ, RUST_MIN_STACK='16777216', DNF_AT_RANGER_TOUCH_FRAMES=directory)
            run = subprocess.run(command, cwd=ROOT, env=env, text=True, stdout=subprocess.PIPE)
            print(run.stdout)
            run.check_returncode()
            self.assert_results(run.stdout, Path(directory))

    def assert_results(self, result, directory):
        """逐项检查触控和组队的成功报告、离屏帧和宽屏行距。"""
        self.assertIn('at_ranger_touch_shared ... ok', result)
        self.assertIn('at_ranger_touch_twin ... ok', result)
        self.assertIn('at_ranger_touch_cut ... ok', result)
        self.assertIn('at_ranger_touch_party_twin ... ok', result)
        for right in ('true', 'false'):
            for phase in ('idle', 'start', 'air', 'hold', 'gun', 'finish', 'rapid', 'burst', 'restored', 'cut', 'cut-end'):
                path = Path(directory) / f'{right}-{phase}.png'
                self.assertEqual(struct.unpack('>II', path.read_bytes()[16:24]), (854, 480))
            self.assert_twin_frames(Path(directory), right)
        for view, width in [('true', 854), ('false', 854), ('phone', 1043)]:
            for phase in ('fire', 'release'):
                path = Path(directory) / f'{view}-walk-{phase}.png'
                self.assertEqual(struct.unpack('>II', path.read_bytes()[16:24]), (width, 480))
        phone = Path(directory) / 'phone-walk-restored.png'
        self.assertEqual(struct.unpack('>II', phone.read_bytes()[16:24]), (1043, 480))
        for phase in ('start', 'hawk', 'throw', 'finish', 'restored'):
            path = Path(directory) / f'party-{phase}.png'
            self.assertEqual(struct.unpack('>II', path.read_bytes()[16:24]), (854, 480))

    def assert_twin_frames(self, directory, right):
        """检查终结前暗场、白光与复原，验证 HUD 头像未被地图缩放或闪光影响。"""
        from test_ui_runtime import png
        portraits, brightness = set(), {}
        for phase in ('idle', 'rapid', 'burst', 'restored'):
            width, height, image = png(directory / f'{right}-{phase}.png')
            self.assertEqual((width, height), (854, 480))
            # 取左上头像内侧和上半屏水平中间三分之一，避开按钮、血条数值和摇杆。
            portraits.add(b''.join(row[24 * 3:54 * 3] for row in image[23:58]))
            brightness[phase] = sum(sum(row[(width // 3) * 3:(2 * width // 3) * 3]) for row in image[:height // 2])
        self.assertEqual(len(portraits), 1)
        for phase in ('idle', 'restored'):
            self.assertLess(brightness['rapid'], brightness[phase])
            self.assertGreater(brightness['burst'], brightness[phase])


if __name__ == '__main__':
    unittest.main()
