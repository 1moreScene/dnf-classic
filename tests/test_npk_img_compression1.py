"""结合固定 EXE 的受限指令解释与独立构造数据验证 IMG 压缩编号 1。"""
from __future__ import annotations

import hashlib
import json
import struct
import unittest
import zlib

from reference_npk import ROOT, decode_pixels, parse_img, scan
import test_npk_img as npk_tests
from test_npk_img import call, npk_fixture, pixel_record
from test_npk_img_research import img_fixture
from img_compression1_evidence import build
from img_compression1_trace import trace_cases


def legacy_frame(color: int, width=3, height=2, declared=0xDEADBEEF, coordinates=(0x1234FFFD, 4)):
    """独立构造已由 EXE 证实的短头、可选正文坐标与原始像素。"""
    header = struct.pack("<5I", color, 1, width, height, declared)
    # 故意以常见 zlib 头字节开头，确认编号 1 始终按原始像素读取。
    size = width * height * (4 if color == 16 else 2)
    pixels = (b"\x78\x9c" + bytes(range(64)))[:size]
    prefix = b"" if color == 16 else struct.pack("<2I", *coordinates)
    return header, prefix + pixels, pixels


class Compression1Tests(unittest.TestCase):
    """补充新格式分支，测试仍通过真实 Rust 命令行执行。"""

    def setUp(self):
        """复用临时目录准备步骤，不继承并重复执行已有九项测试。"""
        npk_tests.NpkImgTests.setUp(self)

    def write_img(self, data):
        """把构造数据放入隔离 NPK，不修改任何来源素材。"""
        self.pack.write_bytes(npk_fixture([("sprite/test.img", data)]))

    def test_fixed_exe_snapshot_and_six_instruction_traces(self):
        """固定原始地址和哈希，并用实际整数指令核对六组标志状态。"""
        saved = json.loads((ROOT / "docs/resources/evidence/img-compression-1-exe.json").read_text(encoding="utf-8"))
        self.assertEqual(build(), saved)
        trace = trace_cases()
        self.assertEqual(trace["exe_sha256"], saved["exe_sha256"])
        observed = [(r["texture"], r["flags"], r["metadata_return"], r["metadata_consumed"], r.get("payload_consumed")) for r in trace["cases"]]
        self.assertEqual(observed, [(16, 0, 36, 16, 20), (16, 8, 36, 16, 20), (16, 16, 40, 16, 24),
                                    (32, 0, 4, 4, None), (32, 8, 36, 16, 20), (32, 16, 36, 16, 20)])

    def test_all_colors_versions_coordinates_and_raw_pixels(self):
        """三种颜色和两种版本的实际短头、前缀位置、坐标及纯像素均一致。"""
        for version in (1, 2):
            for color in (14, 15, 16):
                with self.subTest(version=version, color=color):
                    header, body, pixels = legacy_frame(color)
                    data = img_fixture(version, [(header, body), (struct.pack("<II", 17, 0), b""), (struct.pack("<II", 17, 1), b"")])
                    self.write_img(data)
                    expected = parse_img(data)
                    actual = json.loads(call("img", self.pack, "sprite/test.img").stdout)
                    self.assertEqual(actual, expected)
                    frame = actual["frames"][0]
                    self.assertEqual(len(frame["raw_fields"]), 5)
                    self.assertEqual((frame["canvas_width"], frame["canvas_height"]), (3, 2))
                    self.assertEqual((frame["trim_x"], frame["trim_y"]), (0, 0) if color == 16 else (-3, 4))
                    for index in range(3):
                        _, decoded = decode_pixels(data, expected, index)
                        self.assertEqual(decoded, pixels)
                        result = json.loads(call("frame", self.pack, "sprite/test.img", index).stdout)
                        self.assertEqual(result["resolved"], 0)
                        self.assertEqual(result["pixel_sha256"], hashlib.sha256(pixels).hexdigest())
                    output = self.folder / f"{version}-{color}.raw"
                    call("pixels", self.pack, "sprite/test.img", 2, output)
                    self.assertEqual(output.read_bytes(), pixels)

    def test_mixed_record_lengths_and_batch_metadata_digest(self):
        """混合 20/36/8 字节记录和压缩正文，验证全量摘要包含正文坐标字段。"""
        for version in (1, 2):
            first, first_body, _ = legacy_frame(14)
            second, second_body, _ = legacy_frame(16)
            compressed = zlib.compress(bytes(range(8)))
            records = [(pixel_record(15, 5, 2, 1, 1), bytes(4)), (first, first_body),
                       (pixel_record(14, 6, 2, 2, len(compressed)), compressed), (second, second_body),
                       (struct.pack("<II", 17, 1), b"")]
            data = img_fixture(version, records)
            self.write_img(data)
            self.assertEqual(json.loads(call("img", self.pack, "sprite/test.img").stdout), parse_img(data))
            actual = json.loads(call("scan", self.folder).stdout)
            self.assertEqual(actual, scan(self.folder))
            changed = bytearray(data)
            prefix_at = parse_img(data)["frames"][1]["body_offset"]
            changed[prefix_at] ^= 1
            self.write_img(bytes(changed))
            modified = json.loads(call("scan", self.folder).stdout)
            self.assertNotEqual(actual["packs"][0]["metadata_sha256"], modified["packs"][0]["metadata_sha256"])
            self.assertEqual(modified, scan(self.folder))

    def test_every_truncation_and_wrong_coordinate_prefix(self):
        """每一处截断及多余坐标前缀都明确拒绝，不尝试回退到另一种布局。"""
        for version in (1, 2):
            for color in (14, 15, 16):
                header, body, _ = legacy_frame(color)
                data = img_fixture(version, [(header, body)])
                for end in range(len(data)):
                    self.write_img(data[:end])
                    call("img", self.pack, "sprite/test.img", ok=False)
                for invalid in (data + b"tail", img_fixture(version, [(header, bytes(8) + body if color == 16 else body[8:])])):
                    self.write_img(invalid)
                    call("img", self.pack, "sprite/test.img", ok=False)

    def test_declared_length_does_not_control_legacy_payload(self):
        """声明长度为零或极大值时仍按已确认尺寸计算，不据声明值切换格式。"""
        for version in (1, 2):
            for color in (14, 15, 16):
                for declared in (0, 1, 0xFFFFFFFF):
                    header, body, pixels = legacy_frame(color, declared=declared)
                    self.write_img(img_fixture(version, [(header, body)]))
                    metadata = json.loads(call("img", self.pack, "sprite/test.img").stdout)["frames"][0]
                    self.assertEqual(metadata["declared_bytes"], declared)
                    self.assertEqual(metadata["stored_bytes"], len(body))
                    result = json.loads(call("frame", self.pack, "sprite/test.img", 0).stdout)
                    self.assertEqual(result["pixel_bytes"], len(pixels))

    def test_post_load_draw_empty_condition_cannot_skip_payload(self):
        """正文坐标加载后才可能满足绘制空帧条件，读取前不能省略真实像素。"""
        for version in (1, 2):
            for color in (14, 15):
                header, body, pixels = legacy_frame(color, 1, 1, coordinates=(1, 0))
                self.write_img(img_fixture(version, [(header, body)]))
                metadata = json.loads(call("img", self.pack, "sprite/test.img").stdout)["frames"][0]
                self.assertFalse(metadata["empty"])
                self.assertEqual((metadata["width"], metadata["height"], metadata["trim_x"], metadata["trim_y"]), (1, 1, 1, 0))
                result = json.loads(call("frame", self.pack, "sprite/test.img", 0).stdout)
                self.assertEqual(result["pixel_sha256"], hashlib.sha256(pixels).hexdigest())
                self.write_img(img_fixture(version, [(header, body[:-2])]))
                self.assertIn(b"non-empty", call("img", self.pack, "sprite/test.img", ok=False).stderr)

    def test_ambiguous_high_dimension_fields_are_rejected(self):
        """索引与完整读取路径对高位宽高使用不同，明确拒绝而非猜测某一路径。"""
        for version in (1, 2):
            for color in (14, 15, 16):
                header = struct.pack("<5I", color, 1, 65537, 2, 0)
                self.write_img(img_fixture(version, [(header, bytes(32))]))
                self.assertIn(b"above 16-bit range", call("img", self.pack, "sprite/test.img", ok=False).stderr)


if __name__ == "__main__":
    unittest.main()
