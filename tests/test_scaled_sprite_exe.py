"""在隔离的 Citris-60 指令中检查 ANI 倍率、纹理顶点和两批绘制使用的过滤状态。"""
import json
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EIP, UC_X86_REG_ESP

from reference_ani import parse
from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_npk import parse_img, resolve
from reference_pvf import Archive


def boss_frames():
    """读取待机与布万加扛锤时的主体图像、裁剪、两轴倍率与锚点，保留 IMG 链接解析。"""
    root = ROOT / "dnf-client"
    pvf = Archive.open(root / "Script.pvf")
    manifest = json.loads((root / "dungeon-monsters-resources.json").read_text())
    images = {e["path"]: (root / p["output"], e)
              for p in manifest["packages"] for e in p["entries"]}
    for path, index in (("newmonsters/bwanga/animation/stay", 0),
                        ("bantu/bmlanimation/stay", 0),
                        ("icetiger/shavanteanimation/stay", 0),
                        ("newmonsters/bwanga/animation/teleport", 4)):
        ani = parse(pvf.read(f"monster/{path}.ani"))
        frame = ani["frames"][index]
        image = ani["image_paths"][frame["image_path_index"]]["text"].lower()
        package, entry = images["sprite/" + image]
        with package.open("rb") as stream:
            stream.seek(entry["offset"])
            _, sprite = resolve(parse_img(stream.read(entry["bytes"])), frame["image_frame"])
        tags = {p["code"]: p["value"]["value"] for p in frame["parameters"]}
        assert sprite["color"] == 14 and tags.get(24, 0) == 0
        yield image, frame["image_position"], tags[7], sprite


class ScaledSprite(unittest.TestCase):
    """保留 AD5DA0 至 BC6790 和 BC6140 两次遍历，在设备接口记录请求，不运行真实图形驱动。"""

    def setUp(self):
        """准备普通场景与 D3D8 设备接口，隔离外部时钟和性能计数。"""
        m = self.m = OriginalGameWindows()
        self.renderer = m.manager
        self.frame, self.image, self.vertices = 0x2060000, 0x2061000, 0x2070000
        viewport, device, texture, buffer = 0x2062000, 0x2063000, 0x2064000, 0x2065000
        m.write(0x116B2A0, self.renderer)
        m.write(0x116A524, viewport)
        m.cpu.mem_write(viewport + 0x28, struct.pack("<4h", 0, 0, 854, 480))
        m.write(self.renderer + 0x10, buffer)
        m.write(self.renderer + 0x1C, device)
        m.write(0x116A518, 0x2066000)
        m.write(0x2066000 + 0x203C, device)
        # 原 CND3DTexture1555 的 +0C 创建纹理，+A0 提交绘制。
        self.assertEqual(m.read(0xEE6514 + 0x0C), 0xBA8DC0)
        self.assertEqual(m.read(0xEE6514 + 0xA0), 0xB96EF0)
        m.write(0xD015F8, m.stop + 0x100)
        m.cpu.mem_write(m.stop + 0x100, b"\x31\xc0\xc3")
        m.cpu.mem_write(0xBC78A0, b"\xc3")
        m.cpu.mem_write(0xBC78E0, b"\xc3")
        m.cpu.mem_write(0xBC7A70, b"\xc3")
        # 普通地下城场景。矩阵入口使用同版映像的 x87 实现。
        m.cpu.mem_write(0x402180, bytes.fromhex("b803000000 c3"))
        m.write(0x1083EA8, 0xC890DC)
        self.filters, self.draws, self.states = {}, [], []

        def interface(obj, slot, argc, callback=None):
            """按设备接口的 stdcall 参数数量清栈，返回成功并记录调用。"""
            target = obj + 0x400 + 2 * slot
            m.write(obj, obj + 0x100)
            m.write(obj + 0x100 + slot, target)
            m.cpu.mem_write(target, b"\x31\xc0\xc2" + struct.pack("<H", 4 * (argc + 1)))

            def capture(cpu, address, size, user):
                """忽略返回地址和接口自身，仅读取方法实参。"""
                sp = cpu.reg_read(UC_X86_REG_ESP)
                callback(*struct.unpack(f"<{argc}I", cpu.mem_read(sp + 8, 4 * argc)))

            if callback:
                m.cpu.hook_add(UC_HOOK_CODE, capture, begin=target, end=target)

        def stage(index, kind, value):
            """记录阶段零的 MAGFILTER、MINFILTER，不代替原程序选择状态。"""
            self.states.append((index, kind, value))
            self.filters[kind] = value

        def draw(kind, first, count, start, triangles):
            """以首顶点号关联原绘制记录，并收集此刻生效的两项过滤参数。"""
            self.draws.append((first // 4, self.filters[16], self.filters[17]))

        def create(width, height, levels, usage, fmt, pool, out):
            """记录 B969F7 向设备要求的实际纹理尺寸，供后续 GetLevelDesc 查询。"""
            self.assertEqual((levels, fmt), (1, 25))
            self.size = (width, height)
            self.format = fmt
            m.write(out, texture)

        # 设备允许非二次幂纹理。B9698C…B969CC 仍对 1555 的奇数宽高补齐。
        interface(device, 0x1C, 1, lambda caps: m.write(caps + 0x3C, 0))
        interface(device, 0x50, 7, create)
        interface(texture, 0x38, 2, lambda level, desc: m.write(desc, self.format, 0, 0, 0, 0, 0, *self.size))
        interface(texture, 0x3C, 2)
        interface(texture, 0x40, 4, lambda level, desc, rect, flags: m.write(desc, 2 * self.size[0], 0x2080000))
        interface(texture, 0x44, 1)
        interface(buffer, 0x2C, 4, lambda offset, size, out, flags: m.write(out, self.vertices + offset))
        interface(buffer, 0x30, 0)
        for slot, argc in ((0xC, 0), (0xC8, 2), (0x154, 2), (0xA0, 1), (0xF4, 2)):
            interface(device, slot, argc)
        interface(device, 0xFC, 3, stage)
        interface(device, 0x11C, 5, draw)
        m.call(0xBC66D0, self.renderer, 1)

    def submit(self, position, rates, sprite, mirrored, expected):
        """从原帧绘制入口提交一次，验证 BC6C52 分类、四顶点相对锚点的位置和半像素修正。"""
        m = self.m
        size = (sprite["width"], sprite["height"])
        trim = (sprite["trim_x"], sprite["trim_y"])
        m.cpu.mem_write(self.image, bytes(0x58))
        m.write(self.image, 0xEE6514)
        canvas = (sprite["canvas_width"], sprite["canvas_height"])
        m.cpu.mem_write(self.image + 0x20, struct.pack("<2h2H", *trim, *canvas))
        self.assertEqual(m.call(m.read(m.read(self.image) + 0x0C), self.image, *size), 1)
        self.assertEqual(self.size, tuple(dim + dim % 2 for dim in size))
        m.write(self.frame, self.image, 0, *position)
        for i, bits in enumerate(rates):
            field = self.frame + 0x10 + 4 * i
            m.write(field, field + (bits ^ m.read(0x1164314)))
        index = m.read(self.renderer + 0x24)
        anchor = (427, 240)
        m.call(0xAD5DA0, self.frame + 0x100, 0, *anchor, mirrored, self.frame, 0, 0, -1, -1, 0, 2, 32)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
        self.assertEqual(m.read(self.renderer + 0x24), index + 1)
        self.assertEqual(m.read(self.renderer + 0x2150 + 32 * index) & 255, expected)
        sx, sy = struct.unpack("<2f", struct.pack("<2I", *rates))
        scale = (-sx if mirrored else sx, sy)
        for n, corner in enumerate(((0, 1), (0, 0), (1, 1), (1, 0))):
            vertex = self.vertices + 112 * index + 28 * n
            self.assertEqual(struct.unpack("<2f", m.cpu.mem_read(vertex + 20, 8)), corner)
            for axis, actual in enumerate(struct.unpack("<2f", m.cpu.mem_read(vertex, 8))):
                local = position[axis] + trim[axis] + corner[axis] * self.size[axis]
                self.assertAlmostEqual(actual, anchor[axis] + local * scale[axis] - 0.5, delta=0.0001)

    def test_boss_images(self):
        """原尺寸 1555 与三位领主的左右朝向混排，核对实际提交批次及双方的过滤状态。"""
        frames = list(boss_frames())
        unit = (0x3F800000, 0x3F800000)
        _, position, _, sprite = frames[0]
        self.submit(position, unit, sprite, False, 0)
        for image, position, rates, sprite in frames:
            for mirrored in (False, True):
                with self.subTest(image=image, mirrored=mirrored):
                    self.submit(position, rates, sprite, mirrored, 1)
        # B97006 比较有符号的横向倍率，镜像的 -1 也能进入后批。
        self.submit(position, unit, sprite, True, 1)
        self.submit(position, unit, sprite, False, 0)
        self.assertFalse(self.draws)
        self.assertEqual(self.m.call(0xBC66D0, self.renderer, 0), 1)
        self.assertEqual(self.states, [(0, 16, 1), (0, 17, 1), (0, 16, 3), (0, 17, 2)])
        last = 2 * len(frames) + 2
        self.assertEqual(self.draws, [(last, 1, 1), (0, 1, 1)] + [(i, 3, 2) for i in range(1, last)])
        self.assertEqual(self.m.read(self.renderer + 0x24), 0)


if __name__ == "__main__":
    unittest.main()
