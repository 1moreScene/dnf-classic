"""在固定版本 DNF.exe 内调用 AD7030，只在 54A6C0 图像提交处截获参数。"""
from hashlib import sha256
import json
import struct
import subprocess
import unittest
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP, UC_X86_REG_FPCW
from reference_physics_exe import OriginalPhysics, ROOT


def bits(value):
    """保留压栈的单精度位模式。"""
    return struct.unpack("<I", struct.pack("<f", value))[0]


def projection(vm, kind, grade, left, alpha=255, effect=0, visible=True, enabled=True, centered=False):
    """只准备当前帧、空附层和原绘制入口参数，透明度、投影及镜像均由原指令计算。"""
    actor = vm.obj
    frame = actor + 0x6c
    sprite = vm.vector
    vm.write_i(0x116430c, 1)
    vm.write_i(0x1164314, 0)
    vm.write_i(0x10706f0, int(visible))
    vm.write_i(0x1163498, kind)
    vm.write_i(0x114f90c, grade)
    vm.write_i(actor + 8, int(centered))
    vm.write_i(actor + 0x168, 4 if enabled else 0)
    vm.write_i(actor + 0x134, vm.table)
    vm.write_i(vm.table, vm.table)
    vm.write_i(sprite + 0x1c, (43 << 16) | 33)
    vm.write_i(sprite + 0x20, (5 << 16) | 6)
    for offset, value in [(0, sprite), (8, -16), (12, -33), (0x10, bits(1.5) + frame + 0x10),
                          (0x14, bits(2.) + frame + 0x14), (0x18, bits(0.125)),
                          (0x1c, (alpha << 24) | 0x123456), (0x24, effect), (0x54, 3)]:
        vm.write_i(frame + offset, value)
    sp = 0x20fc000
    vm.cpu.reg_write(UC_X86_REG_FPCW, 0x37f)
    vm.cpu.reg_write(UC_X86_REG_ESP, sp)
    vm.cpu.reg_write(UC_X86_REG_ECX, actor)
    vm.cpu.mem_write(sp, struct.pack("<9I", vm.stop, 0, 320, 240, left, 87, bits(0.4), bits(0.3), 100))
    vm.cpu.emu_start(0xad7030, 0x54a6c0, count=2000)
    eip = vm.cpu.reg_read(UC_X86_REG_EIP)
    if eip == vm.stop + 1:
        return None
    assert eip == 0x54a6c0, hex(eip)
    args = vm.cpu.mem_read(vm.cpu.reg_read(UC_X86_REG_ESP) + 4, 40)
    return struct.unpack("<iiIfffIffI", args)



class ShadowTests(unittest.TestCase):
    """同时核对原机参数、六职业实际像素和此版空间扭曲的配置边界。"""

    def test_original(self):
        """阴影总开关、动画关闭和倒影的 LINEARDODGE 分支均不得提交图像。"""
        vm = OriginalPhysics()
        for flags in (dict(visible=False), dict(enabled=False), dict(effect=2)):
            self.assertIsNone(projection(vm, 1, 2, False, **flags))
        self.assertIsNotNone(projection(vm, 1, 1, False, effect=2))

    def test_settings(self):
        """执行 B2D7C0，给配置读取器提供独立桩，检查阴影开关和配置 28 是否调用读取器。"""
        vm = OriginalPhysics()
        # 读取桩只安装一次，每个样本改写数据区，避免复用模拟器已翻译的立即数。
        vm.cpu.mem_write(0xb2c480, bytes.fromhex("c705") + struct.pack("<II", vm.vector, 1)
                         + bytes([0xa1]) + struct.pack("<I", vm.vector + 4) + bytes.fromhex("c20400"))
        for key, value in [(1, 0), (1, 1), (28, 0), (28, 1), (28, 2)]:
            vm.write_i(vm.vector, 0)
            vm.write_i(vm.vector + 4, value)
            sp = 0x20fc000
            vm.cpu.reg_write(UC_X86_REG_ESP, sp)
            vm.cpu.reg_write(UC_X86_REG_ECX, vm.obj)
            vm.cpu.mem_write(sp, struct.pack("<II", vm.stop, key))
            vm.cpu.emu_start(0xb2d7c0, vm.stop, count=300)
            self.assertEqual(vm.cpu.reg_read(UC_X86_REG_EIP), vm.stop)
            self.assertEqual(vm.read_i(vm.vector), int(key == 1))
            self.assertEqual(vm.read_i(0x10706f0) & 255, value if key == 1 else 1)

    def test_shader(self):
        """核对 FILE 124 的源码范围、纹理滤镜、左右采样轴、四通道均值和最终采样对象。"""
        vm = OriginalPhysics()
        shader = bytes(vm.cpu.mem_read(0x1333b30, 1995))
        self.assertEqual(sha256(shader).hexdigest(),
                         "45c8ae22ede87154ffd56d57ed983314195c3d3fc19c0de18d773f3eae455f1e")
        self.assertEqual(shader.count(b"= LINEAR;"), 6)
        for line in (b"Input.TextureUV.y + g_Unit.y", b"Input.TextureUV.x - g_Unit.x",
                     b"color_left - color_center", b"color_bottom - color_center",
                     b"Input.RenderUV.x + fDiffL", b"Input.RenderUV.y + fDiffB",
                     b"return tex2D(BaseSampler, UV)", b"technique RenderSpaceDistort"):
            self.assertIn(line, shader)
        self.assertEqual(shader.count(b"Diff.x + Diff.y + Diff.z + Diff.w) * 0.25f"), 2)
        self.assertEqual(shader.count(b"*= g_Unit.z"), 2)

    def test_render(self):
        """对照原版 216 组入参，透明绘制可直接省略。真实地图绘制由同一组 Rust 测试运行。"""
        result = subprocess.run(
            ["cargo", "test", "--locked", "--offline", "-p", "dnf-client", "--lib",
             "--", "shadow::tests::", "canvas::space_distort::", "--nocapture", "--test-threads=1"],
            cwd=ROOT, stdout=subprocess.PIPE, encoding="utf8")
        self.assertEqual(result.returncode, 0, result.stdout[-1300:])
        self.assertIn("shadow::tests::pub_floor ... ok", result.stdout)
        self.assertIn("canvas::space_distort::sampling ... ok", result.stdout)
        vm = OriginalPhysics()
        rows = [json.loads(line.split("SHADOW ")[1]) for line in result.stdout.splitlines() if "SHADOW " in line]
        self.assertEqual(len(rows), 216)
        for kind, grade, left, alpha, centered, args in rows:
            with self.subTest(kind=kind, grade=grade, left=left, alpha=alpha, centered=centered):
                x, y, _, sx, sy, rotation, rgba, ox, oy, flip = projection(
                    vm, kind, grade, left, alpha, centered=centered)
                expected = [x, y, bits(sx), bits(sy), bits(rotation), rgba, int(ox), int(oy), flip]
                self.assertEqual(args, expected if rgba >> 24 else None)


if __name__ == "__main__":
    unittest.main()
