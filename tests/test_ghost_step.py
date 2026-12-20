"""鬼影步附加对象的原始指令、保护颜色和双端离屏结果。"""
from pathlib import Path
import struct
import subprocess
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI,
    UC_X86_REG_ESP, UC_X86_REG_FPCW,
)
from reference_physics_exe import OriginalPhysics

ROOT = Path(__file__).resolve().parents[1]


class GhostStep(unittest.TestCase):
    """在隔离内存中使用同版客户端的分支、插值和掩码操作，不启动原客户端。"""

    def test_protection_alpha(self):
        """4BE267 的开关保留已有 RGB 掩码。只替换保护标志存储，不替换颜色运算。"""
        m = OriginalPhysics()
        cpu = m.cpu
        cpu.mem_write(0x4c4a50, bytes.fromhex('c20400'))
        m.write_i(m.owner + 0x194, 0xff123456)
        m.write_i(m.owner + 0x198, 0x0000ffff)
        for on, end, color, mask in [
            (1, 0x4be288, 0x64123456, 0xff00ffff),
            (0, 0x4be2a2, 0xff123456, 0x0000ffff),
        ]:
            m.write_i(m.obj + 12, on)
            cpu.reg_write(UC_X86_REG_ESI, m.owner)
            cpu.reg_write(UC_X86_REG_EDI, m.obj)
            cpu.reg_write(UC_X86_REG_ESP, m.vector - 0x400)
            cpu.emu_start(0x4be267, end, count=1000)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), end)
            self.assertEqual(m.read_i(m.owner + 0x194) & 0xffffffff, color)
            self.assertEqual(m.read_i(m.owner + 0x198) & 0xffffffff, mask)

    def test_appendage_layers(self):
        """执行 5C44A0，替换时钟、动画推进和绘制出口，保留 BC7400、C5C294 和 AD79D0。"""
        m = OriginalPhysics()
        cpu = m.cpu
        m.write_i(m.obj + 4, m.owner)
        m.write_i(m.owner, m.owner_table)
        m.write_i(m.owner_table + 0x100, m.code + 0x400)
        cpu.mem_write(m.code + 0x400, bytes.fromhex('8b4104c3'))
        cpu.mem_write(0xbc3b90, bytes.fromhex('8b01c3'))
        cpu.mem_write(0xadabe0, b'\xc3')
        cpu.mem_write(0xad9230, bytes.fromhex('c21000'))
        cpu.mem_write(0xad8760, bytes.fromhex('c22800'))
        clips = {m.owner_table + 0x400 + i * 0x200: i for i in range(12)}
        for address, i in clips.items():
            m.write_i(m.obj + 0x98 + i * 4, address)
        calls = []

        def draw(cpu, address, size, user):
            """按调用顺序保存 AD9230 当前帧透明度和 AD8760 的整套外观颜色。"""
            if address == 0xad9230:
                clip = cpu.reg_read(UC_X86_REG_ECX)
                calls.append((clips[clip], (m.read_i(clip + 0x88) >> 24) & 255))
            else:
                stack = cpu.reg_read(UC_X86_REG_ESP)
                calls.append(('body', (m.read_i(stack + 32) >> 24) & 255))

        for address in [0xad9230, 0xad8760]:
            cpu.hook_add(UC_HOOK_CODE, draw, begin=address, end=address)

        def sample(front, phase, elapsed):
            """原时钟返回阶段起点之后的时间，+94 是 FE2180 对应的动画组号。"""
            calls.clear()
            m.write_i(m.obj + 8, elapsed)
            m.write_i(m.obj + 0x84, phase)
            m.write_i(m.obj + 0x8c, 1)
            m.write_i(m.obj + 0x94, phase + 1)
            m.write_i(m.read_i(m.obj + 0xc4) + 0xf8, elapsed // 120)
            stack = m.vector - 0x400
            cpu.mem_write(stack, struct.pack('<5I', m.stop, front, 320, 340, 0))
            cpu.reg_write(UC_X86_REG_ESP, stack)
            cpu.reg_write(UC_X86_REG_ECX, m.obj)
            cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
            cpu.emu_start(0x5c44a0, m.stop, count=2000)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), m.stop)
            return calls.copy()

        self.assertEqual(sample(0, 1, 0), [(4, 100)])
        self.assertEqual(sample(0, 1, 150), [(4, 177), (5, 127)])
        self.assertEqual(sample(0, 1, 300), [(4, 255), (5, 255)])
        self.assertEqual(sample(0, 0, 300), [(2, 100)])
        self.assertEqual(sample(1, 1, 120), [('body', 255), (10, 0)])
        self.assertEqual(sample(1, 1, 150), [('body', 191), (10, 0)])
        self.assertEqual(sample(1, 1, 240), [(10, 0)])
        self.assertEqual(sample(1, 0, 0), [('body', 255), (11, 0)])
        self.assertEqual(sample(1, 0, 120), [(11, 0)])
        self.assertEqual(sample(1, 2, 0), [])

    def test_slash_mono_layer(self):
        """7A12C0 到 BCC1A0 提交前核对帧、整倍数缩放和两条淡出路径。"""
        m = OriginalPhysics()
        cpu = m.cpu
        cpu.mem_write(0x4a8550, bytes.fromhex('c21000'))
        cpu.mem_write(0xbc3b90, bytes.fromhex('8b01c3'))
        for frame in [0, 1]:
            image = m.owner + 0x100 * frame
            m.write_i(m.obj + 0x1dc + 4 * frame, image)
            cpu.mem_write(image + 0x1c, struct.pack('<HH', 80, 50))
        for phase, duration, elapsed, alpha in [
            (0, 0, 600, 128), (1, 200, 100, 64), (1, 200, 200, 0),
            (2, 400, 300, 32), (2, -1, 0, 0), (3, 300, 0, 255),
            (3, 300, 150, 127), (3, 300, 300, 0),
        ]:
            m.write_i(m.obj + 0x1d0, phase)
            m.write_i(m.obj + 0x1d4, 500)
            m.write_i(m.obj + 0x1d8, duration)
            m.write_i(m.obj + 0x50, 500 + elapsed)
            stack = m.vector - 0x400
            cpu.mem_write(stack, struct.pack('<5I', m.stop, 1, 320, 340, 0))
            cpu.reg_write(UC_X86_REG_ESP, stack)
            cpu.reg_write(UC_X86_REG_ECX, m.obj)
            cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
            cpu.emu_start(0x7a12c0, 0x7a13d1, count=1000)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x7a13d1)
            args = struct.unpack('<3I2f4I', cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP), 36))
            self.assertEqual(args[:5], (0, 0, m.owner + 0x100 * (phase == 3), 9., 10.))
            self.assertEqual(args[-1] >> 24, alpha)

    def test_keiga_callbacks(self):
        """执行 4BCF50 → 579990 和 946CF0，分开核实百分比修改与次数扣减。"""
        m = OriginalPhysics()
        cpu = m.cpu
        # 只代替受保护值的存取、ATK 访问和附加对象开关。保留两次遍历、分支与算术。
        cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        cpu.mem_write(0x438b60, bytes.fromhex('d901c3'))
        cpu.mem_write(0x4461b0, bytes.fromhex('ff01c20400'))
        cpu.mem_write(m.code + 0x400, bytes.fromhex('b001c3'))
        cpu.mem_write(m.code + 0x410, bytes.fromhex('c7411800000000c20400'))
        cpu.mem_write(m.code + 0x420, bytes.fromhex('8b4104c3'))
        attack, source, manager, percent = m.owner + 0x3000, m.owner + 0x4000, m.table + 0x200, m.vector
        for addr, value in [
            (m.obj, m.table), (m.obj + 4, m.owner), (m.obj + 0x18, 1), (m.obj + 0x88, 2),
            (m.owner + 0x1b90, manager), (m.owner + 0x49e, 1),
            (manager + 4, manager + 20), (manager + 8, manager + 24), (manager + 20, m.obj),
            (m.table + 0x68, m.code + 0x400), (m.table + 0x64, m.code + 0x410),
            (m.table + 0x2c, 0x5c7d60), (m.table + 0x24, 0x5c8010),
            (source, m.owner_table), (source + 4, attack), (m.owner_table + 0x1a8, m.code + 0x420),
        ]:
            m.write_i(addr, value)
        for addr, value in [(m.obj + 0x70, 0.25), (m.obj + 0x78, 0.125)]:
            cpu.mem_write(addr, struct.pack('<f', value))

        def run(entry, obj, *args):
            """复用原调用约定，在返回地址前读取结果。"""
            stack = m.vector - 0x400
            cpu.mem_write(stack, struct.pack(f'<{len(args)+1}I', m.stop, *args))
            cpu.reg_write(UC_X86_REG_ESP, stack)
            cpu.reg_write(UC_X86_REG_ECX, obj)
            cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
            cpu.emu_start(entry, m.stop, count=1000)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), m.stop)
            return cpu.reg_read(UC_X86_REG_EAX)

        for protected, kind, ratio in [(1, 0, 0), (0, 0, 75), (0, 1, 87), (0, 2, 100)]:
            m.write_i(m.owner + 0x211c, protected)
            m.write_i(attack + 0x18, kind)
            self.assertEqual(run(0x4bcf50, m.owner, percent, source), 3 if protected else 0)
            self.assertEqual(m.read_i(percent), ratio)
            self.assertEqual(m.read_i(m.obj + 0x90), 0)
        for stuck, weapon, absolute, category, count in [
            (1, 1, 0, 0, 0), (0, 0, 0, 0, 0), (0, 1, 0, 2, 0),
            (0, 0, 1, 0, 1), (0, 1, 0, 1, 2),
        ]:
            m.write_i(attack + 0x1c, weapon)
            m.write_i(attack + 8, absolute)
            m.write_i(m.owner + 0x4a0, category)
            run(0x946cf0, manager, source, 0, stuck)
            self.assertEqual(m.read_i(m.obj + 0x90), count)
            self.assertEqual(m.read_i(m.obj + 0x18), int(count < 2))

    def test_runtime(self):
        """运行真实收发和离屏渲染，核实筛选器命中对应的测试。"""
        proc = subprocess.run(
            ['cargo', 'test', '--offline', '--locked', '--target-dir', 'target/ghost-verification',
             '--config', 'profile.test.package.dnf-game.opt-level=0',
             '--config', 'profile.test.package.dnf-client.opt-level=0', '-p', 'dnf-client', '--lib',
             'soulbringer_ghost_step_render'], cwd=ROOT, stdout=subprocess.PIPE,
            text=True, encoding='utf-8')
        self.assertEqual(proc.returncode, 0, proc.stdout)
        self.assertIn('soulbringer_ghost_step_render ... ok', proc.stdout)


if __name__ == '__main__':
    unittest.main()
