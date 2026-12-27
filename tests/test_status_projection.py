"""以本机 Citris-60 的等级分派和状态 ANI 提交核对登录角色、怪物的共用实现。"""
import itertools
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import unittest
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_ESI,
                               UC_X86_REG_EIP, UC_X86_REG_ESP)
from reference_active_status_exe import OriginalActiveStatus
from reference_status_visual_exe import OriginalStatusVisual


class Projection(OriginalStatusVisual):
    """外部角色提供高度、Z、朝向和分级，执行 +38 两种绘制遍历并记录提交。"""

    def __init__(self):
        """将当前主体设为空，避免 526460 另外给主体写颜色。"""
        super().__init__()
        self.view = self.allocate(0x180)
        self.write_i(0x108bdd8, self.view)
        for offset, value in [(0x51c, 0), (0xf0, 93), (0xa0, 37), (0x23c, 0), (0x100, 0)]:
            self.constant(offset, value)
        self.write_i(0xd015f8, self.code + 0x3600)
        self.cpu.mem_write(self.code + 0x3600, bytes.fromhex('31c0 c3'))
        for i in range(3):
            self.write_i(self.status + 8 + i * 4, self.allocate(0x200))

    def observe(self, cpu, address, size, data):
        """AD9230 的末参数只用低字节，记录原投影、镜像和层数。"""
        if address == 0xad9230:
            stack = cpu.reg_read(UC_X86_REG_ESP)
            self.draws.append(struct.unpack('<iiB', cpu.mem_read(stack + 8, 9)))
        else:
            super().observe(cpu, address, size, data)

    def draw(self, kind, front, left, age=0):
        """取相同的画布坐标，受体高度和离地高度故意取不同数值。"""
        self.draws.clear()
        self.write_i(self.view + 0x15c, age)
        self.constant(0xcc, int(not left))
        self.write_i(self.status + 4, kind)
        self.call(0x526460, [int(front), 420, 277, int(left)], receiver=self.status)
        return list(self.draws)

    def break_layers(self, armor):
        """由 529CB0 的真实挂接分支算出每层参数，停在 +104 之前。"""
        ranges = ([(0x52aab1, 0x52aaf2), (0x52aaf8, 0x52ab0f)] if armor else
                  [(0x52a952, 0x52a993), (0x52a999, 0x52a9b0)])
        self.cpu.reg_write(UC_X86_REG_EBP, 0x200e000)
        self.cpu.reg_write(UC_X86_REG_ESI, self.status)
        layers = []
        for begin, end in ranges:
            self.cpu.reg_write(UC_X86_REG_ESP, 0x200d000)
            self.cpu.emu_start(begin, end, count=2000)
            assert self.cpu.reg_read(UC_X86_REG_EIP) == end
            args = struct.unpack('<10i', self.cpu.mem_read(self.cpu.reg_read(UC_X86_REG_ESP), 40))
            layers.append((args[0], *args[2:5]))
        return layers

    def poison_check(self, elapsed, sample):
        """直接注入 +14(0) 和 92B830 的返回值，执行 528F40 比较和除五分支。"""
        self.cpu.reg_write(UC_X86_REG_ESI, self.status)
        self.cpu.reg_write(UC_X86_REG_ESP, 0x200d000)
        self.write_i(self.status + 0x68, 0)
        self.cpu.reg_write(UC_X86_REG_EAX, elapsed)
        self.cpu.emu_start(0x528f40, 0x528f51, count=4)
        if self.cpu.reg_read(UC_X86_REG_EIP) == 0x5290f8:
            return None
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x528f51
        self.cpu.reg_write(UC_X86_REG_EAX, sample)
        self.cpu.emu_start(0x528f57, 0x528f6a, count=6)
        result = self.cpu.reg_read(UC_X86_REG_EIP)
        assert result in (0x5290ed, 0x528f6a)
        return result == 0x528f6a


def level_delta(exe, mode):
    """523F20 调用原 441A70 和等级虚表后，读取 523F9C 比较的两个有符号数。"""
    source = exe.allocate(4)
    table = exe.allocate(0x200)
    exe.write_i(source, table)
    exe.write_i(table + 0x1dc, exe.code + 0x39a0)
    exe.cpu.mem_write(exe.code + 0x39a0, b'\xb8' + struct.pack('<I', 60) + b'\xc3')
    exe.protect(0x20b7018, mode)
    stack = 0x200f000
    prob = exe.allocate(8)
    exe.cpu.mem_write(prob, struct.pack('<fI', 100., 1))
    exe.cpu.mem_write(stack, struct.pack('<5I', exe.stop, exe.actor, source, prob, prob + 4))
    exe.cpu.reg_write(UC_X86_REG_ESP, stack)
    exe.cpu.emu_start(0x523f20, 0x523f9c, count=3000)
    assert exe.cpu.reg_read(UC_X86_REG_EIP) == 0x523f9c
    exe.cpu.mem_write(0, bytes(4))
    value = exe.cpu.reg_read(UC_X86_REG_ESI) - exe.cpu.reg_read(UC_X86_REG_EDI)
    return value - (1 << 32) if value > 0x7fffffff else value


def rust_test(package, test, **env):
    """可为逐帧复验指定同一工作区生成的测试程序，默认走离线 cargo test。"""
    root = Path(__file__).resolve().parents[1]
    binary = os.environ.get(f"DNF_{package.upper()}_TEST_BINARY")
    command = [binary] if binary else [
        'cargo', 'test', '--offline', '--locked', '-p', f'dnf-{package}', '--lib', '--',
    ]
    result = subprocess.run([*command, test, '--exact'], cwd=root, env={**os.environ, **env},
                            stdout=subprocess.PIPE, encoding='utf8')
    if result.returncode or '1 passed' not in result.stdout:
        raise AssertionError(result.stdout)


class StatusProjection(unittest.TestCase):
    """原机比较值、0E 收发与运行时投影。"""

    def test_temporary_contact(self):
        """本地与接收端分别核对感电、石化、灼伤的 15 和 13 必须匹配后才扣血。"""
        rust_test('game', 'dungeon::battle::peer::tests::status_projection::status_projection_temporary_contact')

    def test_poison_floor(self):
        """检查间隔和抽样边界，再用场景动画实例核对朝向、地面层与独立回收。"""
        exe = Projection()
        self.assertIsNone(exe.poison_check(299, 0))
        for value in range(10):
            self.assertEqual(exe.poison_check(300, value), value % 5 == 0)
        rust_test('game', 'character::active_status::effects::status_projection_poison_floor')

    def test_monster_mode_and_removal(self):
        """区分以目标等级和以来源等级为基准的模式，再核对零时长进入本地安装和封包前的等级。"""
        exe = OriginalActiveStatus(actor_level=1)
        for mode in (0, 3, 4, 6, 7, 9, 10):
            self.assertEqual(level_delta(exe, mode), 0 if mode in (0, 3) else -59)
        frame = 0x200e000
        for duration in (0, 1):
            exe.cpu.reg_write(UC_X86_REG_EBP, frame)
            exe.write_i(frame + 0xc, 1)
            exe.write_i(frame + 0x18, duration)
            exe.cpu.emu_start(0x4bfae7, 0x4bfafb, count=16)
            self.assertEqual(exe.cpu.reg_read(UC_X86_REG_EIP), 0x4bfafb)
            self.assertEqual(exe.read_i(frame + 0xc), int(duration != 0))
        rust_test('game', 'dungeon::battle::peer::tests::status_projection::status_projection_monster_mode_and_removal')

    def test_projection_and_freeze_pixels(self):
        """对照左右、前后层、成年和青少年开关，单独用宽屏场景验证冰冻像素。"""
        exe = Projection()
        cases = []
        for armor in (False, True):
            self.assertEqual(exe.break_layers(armor), [(1, 0, -128, 0), (2, 0, -128, 0)])
        for kind, front, left, age in itertools.product(
                (0, 1, 3, 5, 6, 7, 9, 11, 12, 15, 16), (False, True), (False, True), (1, 2)):
            cases.append([kind, front, left, age, exe.draw(kind, front, left, age)])
        self.assertEqual(exe.draw(8, True, True), [])
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'draw.json'
            path.write_text(json.dumps(cases), encoding='utf8')
            rust_test('client', 'dungeon::combat::status_projection::monster_status_projection',
                      DNF_STATUS_PROJECTION=str(path))
