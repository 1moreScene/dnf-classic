"""验证 NPK/IMG 静态调研的字段、损坏诊断与本地实际样本。"""
from __future__ import annotations

import collections
import hashlib
import io
import json
import struct
import sys
import unittest
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from npk_img_evidence import build
from npk_img_probe import EXE_HASH, empty_frame, filename_key, inspect_img, read_index
from version_manifest import load_sources
from npk_source_state import original_npk, regression_npk


def img_fixture(version: int, records: list[tuple[bytes, bytes]]) -> bytes:
    """独立构造两种 IMG 布局：版本 1 正文紧随帧头，版本 2 正文集中存放。"""
    marker = b"Neople Image File\0" if version == 1 else b"Neople Img File\0"
    header = bytearray(marker.ljust(32, b"\0"))
    if version == 2:
        struct.pack_into("<I", header, 16, sum(len(r) for r, _ in records))
    struct.pack_into("<II", header, 24, version, len(records))
    if version == 1:
        return bytes(header) + b"".join(r + b for r, b in records)
    return bytes(header) + b"".join(r for r, _ in records) + b"".join(b for _, b in records)


def inspect_fixture(raw: bytes):
    """调用只读调查器，返回统计、样本及空帧范围记录。"""
    stats, samples = collections.Counter(), {}
    note = inspect_img(io.BytesIO(raw), dict(offset=0, bytes=len(raw), path="fixture.img"), "fixture.npk", stats, samples)
    return stats, samples, note


class NpkImgResearchTests(unittest.TestCase):
    """覆盖字节布局、EXE 常量、真实压缩正文和明确保留的来源异常。"""

    def test_filename_key_and_npk_layout(self):
        """核对 EXE 低字节密钥并独立构造 264 字节目录记录。"""
        key = filename_key(ROOT / "raw-exe/DNF.exe")
        self.assertEqual(len(key), 256)
        self.assertTrue(key.startswith(b"puchikon@neople dungeon and fighter"))
        self.assertEqual(key[-1], 0)
        name = b"sprite/example.img\0".ljust(256, b"\0")
        encoded = bytes(a ^ b for a, b in zip(name, key, strict=True))
        raw = b"NeoplePack_Bill\0" + struct.pack("<iII", 1, 316, 4) + encoded + bytes(32) + b"BODY"
        actual = read_index(io.BytesIO(raw), len(raw), key)
        self.assertEqual(actual, [dict(index=0, path="sprite/example.img", offset=316, bytes=4)])
        for end in (0, 15, 19, 20, 27, 283, 315, 319):
            with self.subTest(end=end), self.assertRaises(ValueError):
                read_index(io.BytesIO(raw[:end]), end, key)
        with self.assertRaisesRegex(ValueError, "count"):
            read_index(io.BytesIO(b"NeoplePack_Bill\0" + struct.pack("<i", -1)), 20, key)
        with self.assertRaisesRegex(ValueError, "signature"):
            read_index(io.BytesIO(bytes(20)), 20, key)

    def test_raw_frames_links_and_declared_length(self):
        """按实际像素尺寸读取未压缩正文，引用帧不消耗像素正文。"""
        record = struct.pack("<5I4i", 14, 5, 2, 1, 1, -1, 2, 10, 20)
        for version in (1, 2):
            with self.subTest(version=version):
                raw = img_fixture(version, [(record, b"\x11\x22\x33\x44"), (struct.pack("<II", 17, 0), b"")])
                stats, samples, note = inspect_fixture(raw)
                self.assertIsNone(note)
                self.assertEqual(stats["compression_5_declared_size_not_used"], 1)
                self.assertEqual(stats["link_backward"], 1)
                sample = samples[f"v{version}:color=14:compression=5"]
                self.assertEqual(sample["stored_bytes"], 4)
                self.assertEqual(sample["geometry"], [-1, 2, 10, 20])
                self.assertEqual(sample["pixel_sha256"], hashlib.sha256(b"\x11\x22\x33\x44").hexdigest())

    def test_zlib_pixels_and_corruption(self):
        """独立 zlib 数据必须有精确解压长度及完整流结束，不接受附加正文。"""
        pixels = bytes(range(24))
        body = zlib.compress(pixels)
        for version in (1, 2):
            record = struct.pack("<9I", 16, 6, 3, 2, len(body), 0, 0, 3, 2)
            _, samples, _ = inspect_fixture(img_fixture(version, [(record, body)]))
            self.assertEqual(next(iter(samples.values()))["pixel_sha256"], hashlib.sha256(pixels).hexdigest())
            for invalid in (body[:-1], body + b"x", zlib.compress(pixels[:-1]), b"bad zlib"):
                bad_record = struct.pack("<9I", 16, 6, 3, 2, len(invalid), 0, 0, 3, 2)
                with self.subTest(version=version, invalid=invalid), self.assertRaises((ValueError, zlib.error)):
                    inspect_fixture(img_fixture(version, [(bad_record, invalid)]))

    def test_empty_image_rule_and_omitted_body(self):
        """只允许 EXE 明确跳过的空帧正文缺失，普通 1×1 图像仍需要正文。"""
        self.assertTrue(empty_frame(1, 1, [0, 0, 0, 0]))
        self.assertTrue(empty_frame(65537, 65537, [2, 65536, 65538, 0]))
        self.assertFalse(empty_frame(1, 1, [65535, 0, 65535, 0]))
        self.assertFalse(empty_frame(1, 1, [0, 0, 1, 1]))
        empty_record = struct.pack("<9I", 14, 5, 1, 1, 2, 0, 0, 0, 0)
        stats, samples, note = inspect_fixture(img_fixture(2, [(empty_record, b"")]))
        self.assertEqual(stats["empty_frames"], 1)
        self.assertEqual(samples, {})
        self.assertEqual(note["unused_empty_ranges"], [dict(frame=0, computed_body_offset=68, computed_bytes=2)])
        normal = struct.pack("<9I", 14, 5, 1, 1, 2, 0, 0, 1, 1)
        with self.assertRaisesRegex(ValueError, "non-empty"):
            inspect_fixture(img_fixture(2, [(normal, b"")]))

    def test_truncation_unknown_fields_and_incomplete_short_record(self):
        """损坏索引、无效引用和缺少正文的短头不能静默通过。"""
        record = struct.pack("<9I", 15, 5, 2, 2, 8, 0, 0, 2, 2)
        raw = img_fixture(2, [(record, bytes(8))])
        for end in range(len(raw)):
            with self.subTest(end=end), self.assertRaises(ValueError):
                inspect_fixture(raw[:end])
        with self.assertRaises(ValueError):
            inspect_fixture(raw + b"tail")
        for bad in (struct.pack("<II", 17, 1), struct.pack("<II", 99, 0), struct.pack("<5I", 14, 1, 2, 2, 8)):
            with self.subTest(record=bad), self.assertRaises(ValueError):
                inspect_fixture(img_fixture(2, [(bad, b"")]))

    def test_exe_snapshot_and_texture_dispatch(self):
        """重建原始字节哈希和指令快照，并核对 RTTI、关键虚函数及工厂分支。"""
        actual = build(ROOT / "raw-exe/DNF.exe")
        saved = json.loads((ROOT / "docs/resources/evidence/npk-img-exe.json").read_text(encoding="utf-8"))
        self.assertEqual(actual, saved)
        self.assertEqual(actual["exe_sha256"], EXE_HASH)
        self.assertEqual(actual["image_base"], "0x00400000")
        self.assertEqual([c["handler"] for c in actual["factory_switch"]["cases"]],
                         ["0x00BAB1C7", "0x00BAB2A7", "0x00BAAFFA"])
        tables = {t["rtti_name"]: t["slots"] for t in actual["texture_vtables"]}
        for name in (".?AVCND3DTexture4444@nengine@@", ".?AVCND3DTexture1555@nengine@@"):
            self.assertEqual(tables[name]["0x80"], "0x00B9A310")
            self.assertEqual(tables[name]["0x78"], "0x00B9BD30")
        self.assertEqual(tables[".?AVCND3DTexture32@nengine@@"]["0x80"], "0x00B9E7A0")

    def test_saved_scan_matches_version_manifest(self):
        """全部 NPK 哈希须与原版本快照相同，不更新来源基准来掩盖变化。"""
        scan = json.loads((ROOT / "docs/resources/npk-img-scan.json").read_text(encoding="utf-8"))
        manifest = json.loads((ROOT / "docs/versions/citris60-1.1.0.json").read_text(encoding="utf-8"))
        expected = {r["path"]: (r["bytes"], r["sha256"]) for r in manifest["files"]
                    if r["source"] == "client" and r["path"].lower().endswith(".npk")}
        actual = {r["path"]: (r["bytes"], r["sha256"]) for r in scan["archive_records"]}
        self.assertEqual(actual, expected)
        self.assertEqual((scan["npk_files"], scan["indexed_entries"]), (749, 99382))
        self.assertEqual(scan["errors"], [])
        self.assertEqual(len(scan["empty_frame_range_notes"]), 7)
        self.assertEqual(scan["img_errors"], [dict(npk="ImagePacks2/sprite_monster_act8_congcong.NPK",
                          path="sprite/monster/act8/congcong/congcong.img", offset=3220,
                          error="frame 38: non-empty pixel data exceeds entry")])

    def test_real_pixel_samples_independent_decompression(self):
        """直接定位十类实际样本，独立解压并对比正文、像素长度和哈希。"""
        scan = json.loads((ROOT / "docs/resources/npk-img-scan.json").read_text(encoding="utf-8"))
        client = load_sources()["client"]
        self.assertEqual(len(scan["pixel_samples"]), 10)
        for kind, sample in scan["pixel_samples"].items():
            with self.subTest(kind=kind), original_npk(client, sample["npk"]).open("rb") as stream:
                stream.seek(sample["img_offset"] + sample["record_offset"])
                color, compression, width, height, declared = struct.unpack("<5I", stream.read(20))
                stored = declared if compression == 6 else width * height * (4 if color == 16 else 2)
                self.assertEqual(stored, sample["stored_bytes"])
                stream.seek(sample["img_offset"] + sample["body_offset"])
                body = stream.read(stored)
                self.assertEqual(hashlib.sha256(body).hexdigest(), sample["stored_sha256"])
                pixels = zlib.decompress(body) if compression == 6 else body
                self.assertEqual(len(pixels), width * height * (4 if color == 16 else 2))
                self.assertEqual(hashlib.sha256(pixels).hexdigest(), sample["pixel_sha256"])

    def test_congcong_mismatch_is_reproducible(self):
        """复核矛盾文件的全部 57 个头，不用声明长度假说替代 EXE 规则。"""
        path = regression_npk("ImagePacks2/sprite_monster_act8_congcong.NPK", "sprite/monster/act8/congcong/congcong.img")
        with path.open("rb") as stream:
            entries = read_index(stream, path.stat().st_size, filename_key(ROOT / "raw-exe/DNF.exe"))
            entry = next(e for e in entries if e["path"] == "sprite/monster/act8/congcong/congcong.img")
            stream.seek(entry["offset"])
            raw = stream.read(entry["bytes"])
        index_size, _, version, count = struct.unpack_from("<4I", raw, 16)
        self.assertEqual((index_size, version, count, len(raw)), (2052, 2, 57, 66850))
        calculated = declared_hypothesis = 32 + index_size
        raw_frames, compressed_frames = [], 0
        for frame in range(count):
            color, compression, width, height, declared, *geometry = struct.unpack_from("<9I", raw, 32 + frame * 36)
            self.assertEqual(color, 14)
            if compression == 5:
                self.assertEqual(declared, 2)
                self.assertFalse(empty_frame(width, height, geometry))
                raw_frames.append(frame)
                calculated += width * height * 2
            else:
                self.assertEqual(compression, 6)
                calculated += declared
                # 此偏移仅检验来源文件的声明长度假说，不作为调查器读取规则。
                pixels = zlib.decompress(raw[declared_hypothesis:declared_hypothesis + declared])
                self.assertEqual(len(pixels), width * height * 2)
                compressed_frames += 1
            declared_hypothesis += declared
        self.assertEqual(raw_frames, [12, 22, 29, 55])
        self.assertEqual((calculated, declared_hypothesis, compressed_frames), (96812, len(raw), 53))
        with self.assertRaisesRegex(ValueError, "frame 38"):
            inspect_fixture(raw)


if __name__ == "__main__":
    unittest.main()
