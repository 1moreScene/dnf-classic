"""通过实际 Rust CLI 验证 NPK/IMG 的合成数据、实际样本和错误边界。"""
from __future__ import annotations

import hashlib
import io
import json
import os
import struct
import subprocess
import tempfile
import unittest
import zlib
from pathlib import Path

from reference_npk import ROOT, decode_pixels, filename_key, parse_img, read_index
from test_npk_img_research import img_fixture
from npk_source_state import original_npk, regression_npk, verify_current_edits

BINARY = Path(os.environ.get("NPK_TOOL", ROOT / "target/debug" / ("npk-tool.exe" if os.name == "nt" else "npk-tool")))
KEY = filename_key(ROOT / "raw-exe/DNF.exe")


def call(*arguments, ok=True):
    """调用真实 Rust 可执行文件并检查错误不含 panic。"""
    result = subprocess.run([str(BINARY), *map(str, arguments)], capture_output=True, timeout=120)
    if ok and result.returncode:
        raise AssertionError(result.stderr.decode("utf-8", errors="replace"))
    if not ok:
        assert result.returncode != 0, arguments
        assert b"panicked" not in result.stderr, result.stderr
    return result


def npk_fixture(files: list[tuple[str, bytes]]) -> bytes:
    """独立构造 NPK 字节，不使用 Rust 写入功能或目录计算。"""
    at = 20 + 264 * len(files) + 32
    records, bodies = [], []
    for name, body in files:
        name_bytes = name.encode("cp949") + b"\0"
        assert len(name_bytes) <= 256
        encoded = bytes(a ^ b for a, b in zip(name_bytes.ljust(256, b"\0"), KEY, strict=True))
        records.append(struct.pack("<II", at, len(body)) + encoded)
        bodies.append(body)
        at += len(body)
    return b"NeoplePack_Bill\0" + struct.pack("<i", len(files)) + b"".join(records) + bytes(32) + b"".join(bodies)


def pixel_record(color, compression, width, height, declared, geometry=None):
    """构造普通帧 36 字节元数据，保留有符号字段的原位模式。"""
    geometry = geometry if geometry is not None else [-3, 4, width + 5, height + 6]
    return struct.pack("<9I", color, compression, width, height, declared, *(v & 0xFFFFFFFF for v in geometry))


class NpkImgTests(unittest.TestCase):
    """使用隔离临时输出验证所有已确认的格式分支及拒绝行为。"""

    def setUp(self):
        """为每项测试分配独立目录，保证素材来源始终只读。"""
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.folder = Path(self.temp.name)
        self.pack = self.folder / "fixture.npk"

    def write_img(self, raw):
        """将合成 IMG 置于 NPK，覆盖从归档定位到帧读取的完整路径。"""
        self.pack.write_bytes(npk_fixture([("sprite/test.img", raw)]))

    def test_directory_key_encoding_lookup_duplicates_and_safe_output(self):
        """验证全部密钥字节、CP949 名称、ASCII 路径查询、同名覆盖和禁止覆盖输出。"""
        files = [("Folder/테스트.DAT", b"first"), ("Folder\\test.dat", b"second"), ("folder/TEST.DAT", b"last"), ("x" * 255, b"long name")]
        raw = npk_fixture(files)
        self.pack.write_bytes(raw)
        reference = read_index(io.BytesIO(raw), len(raw), KEY)
        actual = json.loads(call("list", self.pack).stdout)
        for entry, expected in zip(actual, reference, strict=True):
            self.assertEqual(entry, dict(index=expected["index"], path=expected["path"], offset=expected["offset"],
                                         length=expected["bytes"], name_bytes=list(expected["path"].encode("cp949"))))
        output = self.folder / "output.bin"
        call("extract", self.pack, "FOLDER/test.dat", output)
        self.assertEqual(output.read_bytes(), b"last")
        call("extract", self.pack, "Folder/테스트.DAT", output, ok=False)
        self.assertEqual(output.read_bytes(), b"last")
        korean_output = self.folder / "韩文.bin"
        call("extract", self.pack, "folder/테스트.dat", korean_output)
        self.assertEqual(korean_output.read_bytes(), b"first")
        self.assertEqual(len(json.loads(call("list", self.pack, "FOLDER/").stdout)), 3)
        call("extract", self.pack, "missing", self.folder / "missing.bin", ok=False)

    def test_directory_rejects_invalid_names_counts_and_bounds(self):
        """损坏目录、负数量、超限数量及越界正文均需失败。"""
        valid = npk_fixture([("sprite/test.img", bytes(32))])
        cases = [valid[:end] for end in (0, 15, 19, 20, 100, 283, len(valid) - 1)]
        for offset, value in ((16, 0xFFFFFFFF), (16, 1_000_001), (20, 1), (24, 0xFFFFFFFF)):
            bad = bytearray(valid)
            struct.pack_into("<I", bad, offset, value)
            cases.append(bytes(bad))
        bad = bytearray(valid)
        bad[28:284] = bytes(65 ^ b for b in KEY)
        cases.append(bytes(bad))
        for data in cases:
            with self.subTest(bytes=len(data)):
                self.pack.write_bytes(data)
                call("list", self.pack, ok=False)

    def test_all_formats_versions_and_reference_chains(self):
        """覆盖两个版本、三种颜色和两种压缩，并逐字节验证引用链的像素。"""
        for version in (1, 2):
            for color in (14, 15, 16):
                for compression in (5, 6):
                    with self.subTest(version=version, color=color, compression=compression):
                        pixels = bytes(range(24 if color == 16 else 12))
                        body = zlib.compress(pixels) if compression == 6 else pixels
                        declared = len(body) if compression == 6 else 1
                        records = [(pixel_record(color, compression, 3, 2, declared), body),
                                   (struct.pack("<II", 17, 0), b""), (struct.pack("<II", 17, 1), b"")]
                        data = img_fixture(version, records)
                        self.write_img(data)
                        expected = parse_img(data)
                        self.assertEqual(json.loads(call("img", self.pack, "SPRITE\\TEST.IMG").stdout), expected)
                        for index in range(3):
                            actual = json.loads(call("frame", self.pack, "sprite/test.img", index).stdout)
                            self.assertEqual((actual["resolved"], actual["pixel_bytes"], actual["pixel_sha256"]),
                                             (0, len(pixels), hashlib.sha256(pixels).hexdigest()))
                        output = self.folder / f"{version}-{color}-{compression}.raw"
                        call("pixels", self.pack, "sprite/test.img", 2, output)
                        self.assertEqual(output.read_bytes(), pixels)
                        call("pixels", self.pack, "sprite/test.img", 0, output, ok=False)

    def test_empty_frames_do_not_read_omitted_or_unused_pixels(self):
        """仅 EXE 确认的空帧条件跳过正文，引用空帧也不访问省略的字节。"""
        records = [(pixel_record(14, 5, 1, 1, 2, [0, 0, 0, 0]), b""), (struct.pack("<II", 17, 0), b"")]
        data = img_fixture(2, records)
        self.write_img(data)
        self.assertEqual(json.loads(call("img", self.pack, "sprite/test.img").stdout), parse_img(data))
        for index in (0, 1):
            frame = json.loads(call("frame", self.pack, "sprite/test.img", index).stdout)
            self.assertTrue(frame["empty"])
            self.assertIsNone(frame["pixel_bytes"])
        call("pixels", self.pack, "sprite/test.img", 0, self.folder / "empty.raw", ok=False)
        ordinary = img_fixture(2, [(pixel_record(14, 5, 1, 1, 2, [0, 0, 1, 1]), b"")])
        self.write_img(ordinary)
        self.assertIn(b"non-empty", call("img", self.pack, "sprite/test.img", ok=False).stderr)
        # 宽高和裁剪字段高 16 位保留在原字段中，但有效几何与 EXE 的 16 位存储一致。
        high = img_fixture(2, [(pixel_record(16, 5, 65537, 65537, 4, [65536, 65536, 65536, 65536]), b"")])
        self.write_img(high)
        self.assertEqual(json.loads(call("img", self.pack, "sprite/test.img").stdout), parse_img(high))

    def test_zlib_rejects_truncation_trailing_data_and_wrong_output_length(self):
        """不接受缺少结束标记、尾部附加流、错误校验和或尺寸不匹配的压缩正文。"""
        pixels = bytes(range(32))
        valid = zlib.compress(pixels)
        for body in (valid[:-1], valid + b"tail", valid + valid, zlib.compress(pixels[:-1]), zlib.compress(pixels + b"x"), b"invalid"):
            with self.subTest(body=body):
                data = img_fixture(2, [(pixel_record(16, 6, 4, 2, len(body)), body)])
                self.write_img(data)
                call("img", self.pack, "sprite/test.img")
                call("frame", self.pack, "sprite/test.img", 0, ok=False)

    def test_img_rejects_every_truncation_unknown_fields_and_bad_links(self):
        """逐字节截断所有元数据与正文，验证未知分支和无效引用明确失败。"""
        for version in (1, 2):
            data = img_fixture(version, [(pixel_record(15, 5, 2, 2, 8), bytes(8))])
            for end in range(len(data)):
                self.write_img(data[:end])
                call("img", self.pack, "sprite/test.img", ok=False)
            self.write_img(data + b"tail")
            call("img", self.pack, "sprite/test.img", ok=False)
        bad_records = [struct.pack("<II", 17, target) for target in (0, 1, 0xFFFFFFFF)]
        bad_records += [pixel_record(99, 5, 1, 1, 2), pixel_record(14, 1, 1, 1, 2), pixel_record(14, 3, 1, 1, 2),
                        pixel_record(14, 99, 1, 1, 2)]
        for record in bad_records:
            self.write_img(img_fixture(2, [(record, b"\0\0")]))
            call("img", self.pack, "sprite/test.img", ok=False)
        for at, value in ((20, 2), (24, 3), (28, 1_000_001), (16, 0xFFFFFFFF)):
            bad = bytearray(data)
            struct.pack_into("<I", bad, at, value)
            self.write_img(bad)
            call("img", self.pack, "sprite/test.img", ok=False)

    def test_frame_indices_and_pixel_allocation_limit(self):
        """拒绝无效帧编号并在解压前限制异常像素缓冲区分配。"""
        body = zlib.compress(b"x")
        self.write_img(img_fixture(2, [(pixel_record(16, 6, 65535, 65535, len(body)), body)]))
        for index in (-1, 1, "not-a-number", 0xFFFFFFFFFFFFFFFF):
            call("frame", self.pack, "sprite/test.img", index, ok=False)
        self.assertIn(b"configured byte limit", call("frame", self.pack, "sprite/test.img", 0, ok=False).stderr)

    def test_real_research_pixel_samples_and_congcong_rejection(self):
        """实际十类样本与 Python 独立解压一致，congcong 始终在第 38 帧拒绝。"""
        from version_manifest import load_sources
        client = load_sources()["client"]
        report = json.loads((ROOT / "docs/resources/npk-img-scan.json").read_text(encoding="utf-8"))
        for sample in report["pixel_samples"].values():
            pack = original_npk(client, sample["npk"])
            actual = json.loads(call("frame", pack, sample["path"], sample["frame"]).stdout)
            if actual["empty"]:
                self.assertIsNone(actual["pixel_sha256"])
            else:
                self.assertEqual(actual["pixel_sha256"], sample["pixel_sha256"])
                self.assertEqual(actual["pixel_bytes"], sample["pixel_bytes"])
        bad = regression_npk("ImagePacks2/sprite_monster_act8_congcong.NPK", "sprite/monster/act8/congcong/congcong.img")
        error = call("img", bad, "sprite/monster/act8/congcong/congcong.img", ok=False)
        self.assertEqual(error.stderr.decode("utf-8").strip(), "frame 38: non-empty pixel data exceeds entry")
        verify_current_edits(client)

    def test_scan_reports_errors_and_continues_other_entries(self):
        """批量检查输出完整结果并返回失败，不因一项损坏停止核对其余条目。"""
        valid = img_fixture(2, [(pixel_record(14, 5, 2, 1, 1), bytes(4))])
        self.pack.write_bytes(npk_fixture([("bad.img", b"bad"), ("good.img", valid), ("sound.wav", b"WAV")]))
        result = json.loads(call("scan", self.folder, ok=False).stdout)
        self.assertEqual(len(result["errors"]), 1)
        self.assertEqual(result["errors"][0]["path"], "bad.img")
        self.assertEqual((result["packs"][0]["images"], result["packs"][0]["parsed_images"]), (2, 1))
        self.pack.write_bytes(npk_fixture([("good.img", valid)]))
        self.assertEqual(json.loads(call("scan", self.folder).stdout)["errors"], [])


if __name__ == "__main__":
    unittest.main()
