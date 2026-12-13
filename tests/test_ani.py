"""基于本地 EXE 字段布局构造 ANI，验证字段完整性及错误处理。"""
from __future__ import annotations

import hashlib
import json
import os
import struct
import tempfile
import unittest
from pathlib import Path

from reference_ani import parse
from reference_pvf import Archive, fixture
from test_pvf import ROOT, call


def pack(fmt, *values):
    """构造小端字段，不复用 Rust 写入实现。"""
    return struct.pack("<" + fmt, *values)


def parameter(code, data=b""):
    """构造携带原始编号的参数记录。"""
    return pack("h", code) + data


def parameters(*records):
    """构造有符号短整数数量前缀的记录列表。"""
    return pack("h", len(records)) + b"".join(records)


def string(raw):
    """构造长度前缀字符串，保留无效编码字节以验证无损性。"""
    return pack("i", len(raw)) + raw


def complete_fixture():
    """覆盖 EXE 中每种允许的区段及载荷，包括非有限浮点位模式。"""
    global_params = parameters(parameter(0, b"\1"), parameter(1, b"\0"), parameter(3, pack("h", 0x1201)),
                               parameter(18, pack("Bii4Bh", 1, 12, 34, 1, 2, 3, 4, 5)))
    boxes = parameters(parameter(14, pack("6i", -1, -2, -3, 4, 5, 6)), parameter(15, pack("6i", 7, 8, 9, 10, 11, 12)))
    frame_params = parameters(parameter(1, b"\1"), parameter(7, pack("2I", 0x80000000, 0x7FC01234)),
                              parameter(8, pack("I", 0x3FC00000)), parameter(9, bytes([1, 2, 3, 255])),
                              parameter(10, b"\1"), parameter(11, pack("h3B", 5, 11, 22, 33)),
                              parameter(11, pack("h", 2)), parameter(12, pack("i", 100)), parameter(12, pack("i", 80)),
                              parameter(13, pack("h", 2)), parameter(16, string(b"sound/\xff.wav")), parameter(17),
                              parameter(23, pack("i", 0x12345678)), parameter(24, pack("h", 3)), parameter(25),
                              parameter(26, pack("h", 7)), parameter(27, pack("4h", -12, -13, 200, 300)))
    first = boxes + pack("hh2i", 0, 5, -248, -380) + frame_params
    # 图像索引 -1 后直接跟坐标，确实不存储图像帧编号。
    second = parameters() + pack("h2i", -1, -20, 30) + parameters(parameter(12, pack("i", 50)))
    return pack("hh", 2, 1) + string(b"Character/test%02d.img") + global_params + first + second


class AniTests(unittest.TestCase):
    """通过真实命令行入口验证 ANI，而非只测试内部辅助函数。"""

    def setUp(self):
        """为每个测试创建隔离归档和输出目录。"""
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.folder = Path(self.temp.name)
        self.archive = self.folder / "fixture.pvf"

    def write(self, raw):
        """将构造 ANI 放入独立构造的 Classic PVF。"""
        self.archive.write_bytes(fixture([("animation/test.ani", raw)]))

    def test_all_fields_match_independent_reference(self):
        """逐字段比对全部载荷、字符串字节、顺序及原始位置。"""
        raw = complete_fixture()
        self.write(raw)
        actual = json.loads(call("ani", self.archive, "animation/test.ani").stdout)
        self.assertEqual(actual, parse(raw))
        self.assertIsNone(actual["frames"][1]["image_frame"])
        props = actual["frames"][0]["parameters"]
        self.assertEqual(props[1]["value"]["value"], [0x80000000, 0x7FC01234])
        self.assertEqual(next(p for p in props if p["code"] == 23)["value"]["value"], 0x12345678)
        checked = json.loads(call("ani-verify", self.archive).stdout)
        self.assertEqual((checked["files"], checked["parsed_files"], checked["frames"]), (1, 1, 2))
        self.assertEqual(checked["errors"], [])

    def test_every_truncation_and_trailing_bytes_fail(self):
        """所有字段截断均必须失败，尾部字节也不能静默忽略。"""
        raw = complete_fixture()
        for end in range(len(raw)):
            with self.subTest(length=end):
                self.write(raw[:end])
                call("ani", self.archive, "animation/test.ani", ok=False)
        self.write(raw + b"\0\0")
        self.assertIn(b"trailing", call("ani", self.archive, "animation/test.ani", ok=False).stderr)

    def test_sound_and_image_path_advance_differently(self):
        """路径按完整长度推进，声音按原指令实际复制的长度推进，后续 DELAY 不错位。"""
        from reference_ani_exe import OriginalAni
        original = OriginalAni()
        path = b"p" * 260
        for declared in [0, 1, 258, 259, 260, 65536]:
            with self.subTest(declared=declared):
                used = original.sound_bytes(declared)
                sound = pack("i", declared) + b"s" * used
                raw = (pack("hh", 1, 1) + string(path) + parameters() + parameters() +
                       pack("hh2i", 0, -1, 3, 4) + parameters(parameter(16, sound),
                       parameter(16, string(b"one\0two")), parameter(12, pack("i", 61))))
                self.write(raw)
                model = json.loads(call("ani", self.archive, "animation/test.ani").stdout)
                self.assertEqual(model, parse(raw))
                self.assertEqual(model["image_paths"][0]["text"], "p" * 259)
                self.assertEqual(model["frames"][0]["parameters"][-1]["offset"], len(raw) - 6)
                call("ani-verify", self.archive)

    def test_binary_loop_end_does_not_consume_a_following_word(self):
        """二进制循环次数带符号扩展，后面的两个字节仍是下一个编号。"""
        from reference_ani_exe import OriginalAni
        original = OriginalAni()
        for n in [-32768, -1, 0, 32767]:
            raw = (pack("hhh", 1, 0, 0) + parameters() + pack("h2i", -1, 0, 0)
                   + parameters(parameter(25), parameter(26, pack("h", n)), parameter(17)))
            self.write(raw)
            frame = json.loads(call("ani", self.archive, "animation/test.ani").stdout)["frames"][0]
            start, end, preload = frame["parameters"]
            self.assertEqual((preload["offset"] - end["offset"] - 2, end["value"]["value"]),
                             original.binary_loop_end(raw[end["offset"] + 2:]))
            self.assertEqual((start["code"], preload["code"]), (25, 17))

    def test_unsupported_context_negative_counts_and_bad_indices_fail(self):
        """未知区段编号、负数量、无效路径索引及 EXE 拒绝的效果均报错。"""
        header = pack("hh", 1, 1) + string(b"test.img")
        cases = [pack("h", -1), pack("hh", 0, -1),
                 header + parameters(parameter(7, pack("2I", 0, 0))),
                 header + parameters() + parameters(parameter(0, b"\1")),
                 header + parameters() + parameters() + pack("hh2i", 1, 0, 0, 0) + parameters(),
                 header + parameters() + parameters() + pack("hh2i", -2, 0, 0, 0) + parameters(),
                 header + parameters() + parameters() + pack("hh2i", 0, 0, 0, 0) + parameters(parameter(11, pack("h", 6))),
                 header + parameters() + parameters() + pack("hh2i", 0, 0, 0, 0) + parameters(parameter(99)),
                 pack("hh", 0, 1) + pack("i", -1)]
        for raw in cases:
            self.write(raw)
            call("ani", self.archive, "animation/test.ani", ok=False)

    def test_inventory_counts_errors_without_claiming_support(self):
        """完整解析和失败条目分别计数，失败包含条目哈希。"""
        good = complete_fixture()
        bad = good + b"\0"
        self.archive.write_bytes(fixture([("good.ani", good), ("bad.ani", bad), ("empty.ani", b"")]))
        report = json.loads(call("ani-verify", self.archive, ok=False).stdout)
        self.assertEqual((report["files"], report["parsed_files"]), (2, 1))
        self.assertEqual(report["errors"][0]["sha256"], hashlib.sha256(bad).hexdigest())
        output = self.folder / "inventory"
        call("inventory", self.archive, output)
        inventory = json.loads((output / "inventory.json").read_text(encoding="utf-8"))
        self.assertEqual(inventory["types"][".ani"]["content"], {"binary_ani_parsed": 1, "binary_ani_error": 1, "empty": 1})

    def test_exe_evidence_ranges_match_fixed_binary(self):
        """复核所有已保存证据范围的字节哈希，防止地址与版本错配。"""
        from tools.exe_disasm import load_pe
        evidence = json.loads((ROOT / "docs/pvf-script/evidence/ani-exe.json").read_text(encoding="utf-8"))
        raw, _, _, offset = load_pe(ROOT / "raw-exe/DNF.exe")
        self.assertEqual(hashlib.sha256(raw).hexdigest(), evidence["exe_sha256"])
        for block in evidence["ranges"]:
            start, end = int(block["start"], 16), int(block["end"], 16)
            self.assertEqual(hashlib.sha256(raw[offset(start):offset(end - 1) + 1]).hexdigest(), block["sha256"])
        for table in evidence["switch_tables"].values():
            selector, branches = int(table["selector_va"], 16), int(table["branch_table_va"], 16)
            first = table["cases"][0]["code"]
            for case in table["cases"]:
                index = raw[offset(selector + case["code"] - first)]
                target = struct.unpack_from("<I", raw, offset(branches + index * 4))[0]
                self.assertEqual(target, int(case["handler"], 16))
        from reference_ani import TAGS
        text_table = evidence["text_switch_table"]
        cases = text_table["cases"]
        self.assertEqual(len(cases), 23)
        self.assertEqual(set(TAGS.values()) | {"[FRAME MAX]", "[IMAGE]", "[IMAGE POS]"},
                         {case["tag"] for case in cases})
        for case in cases:
            target = struct.unpack_from("<I", raw, offset(int(text_table["branch_table_va"], 16) + 4 * case["code"]))[0]
            self.assertEqual(target, int(case["handler"], 16))
        for item in evidence["unicode_strings"]:
            start = offset(int(item["va"], 16))
            expected = (item["value"] + "\0").encode("utf-16le")
            self.assertEqual(raw[start:start + len(expected)], expected)

    @unittest.skipUnless(os.environ.get("CITRIS_TEST_PVF"), "requires CITRIS_TEST_PVF")
    def test_diagnose_all_binary_exceptions(self):
        """仅在独立 Python 里对失败数据做单变量试读，不能据此改变正式读取宽度。"""
        archive = Archive.open(Path(os.environ["CITRIS_TEST_PVF"]))
        inventory = json.loads((ROOT / "docs/pvf-script/generated/inventory.json").read_bytes())
        errors = inventory["binary_ani"]["errors"]
        wide, rejected, no_paths = 0, 0, []
        for entry in errors:
            raw = archive.read(entry["path"])
            self.assertEqual(hashlib.sha256(raw).hexdigest(), entry["sha256"])
            with self.assertRaises(ValueError):
                parse(raw)
            if "GRAPHIC EFFECT 6" in entry["error"]:
                self.assertEqual(raw[int(entry["error"].split()[-1], 16):][:4], pack("hh", 11, 6))
                rejected += 1
            elif "unsupported Global" in entry["error"]:
                self.assertEqual(struct.unpack_from("<h", raw, 2)[0], 0)
                no_paths.append(entry["sha256"])
            else:
                model = parse(raw, probe_wide_loop_end=True)
                self.assertTrue(any(p["code"] == 26 for f in model["frames"] for p in f["parameters"]))
                wide += 1
        self.assertEqual((wide, rejected, len(no_paths), len(set(no_paths))), (94, 7, 2, 1))


if __name__ == "__main__":
    unittest.main(verbosity=2)
