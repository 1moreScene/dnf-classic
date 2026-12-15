"""独立构造归档，验证维护 skill 的重打包、删除、备份、失败边界和恢复。"""
import json
import struct
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import npk_maintenance as tool

KEY = bytes(range(256))


def fixture(files):
    """独立生成目录和正文，名称终止后保留非零字节以检测错误的重编码。"""
    offset = 20 + len(files) * 264 + 32
    records = []
    for name, body in files:
        raw = (name.encode("cp949") + b"\0").ljust(256, b"\x7f")
        encoded = bytes(a ^ b for a, b in zip(raw, KEY, strict=True))
        records.append(struct.pack("<II", offset, len(body)) + encoded)
        offset += len(body)
    return b"NeoplePack_Bill\0" + struct.pack("<i", len(files)) + b"".join(records) + bytes(range(32)) + b"".join(b for _, b in files)


class MaintenanceTests(unittest.TestCase):
    """所有来源替换只发生在隔离临时客户端目录中。"""

    def setUp(self):
        """创建互相独立的客户端、项目与备份目录。"""
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.client = self.root / "client"
        self.client.mkdir()
        self.project = self.root / "project"
        self.project.mkdir()
        self.backup = self.root / "backup"
        self.source = self.client / "source.npk"
        self.receipt = self.project / "receipt.json"
        self.raw = fixture([("A/테스트.img", b"first"), ("A/delete.img", b"discard"), ("B/final.img", b"last")])
        self.source.write_bytes(self.raw)

    def test_directory_selection(self):
        """重名仅允许路径、序号和摘要三者同时命中。"""
        data = fixture([("A.img", b"one"), ("a.img", b"two")])
        digest = tool.digest(b"two")
        out, _ = tool.rebuild_selected(data, KEY, {"a.img": (1, digest)})
        self.assertEqual(out, fixture([("a.img", b"two")]))
        for bad in [{"a.img": (0, digest)}, {"b.img": (1, digest)}, {}]:
            with self.assertRaises(ValueError):
                tool.rebuild_selected(data, KEY, bad)

    def apply(self, **changes):
        """调用实际删除事务，可显式替换参数来验证失败边界。"""
        args = dict(source=self.source, entry="a/delete.img", expected_hash=tool.digest(self.raw), client_root=self.client,
                    backup_dir=self.backup, receipt=self.receipt, key=KEY, project_root=self.project)
        args.update(changes)
        return tool.remove(**args)

    def test_include_exclude_offsets_and_exact_preservation(self):
        """重排偏移但保留顺序、名称密文、全部正文及不解释区域。"""
        output, report = tool.rebuild(self.raw, KEY, exclude=["A\\DELETE.IMG"])
        self.assertEqual(output, fixture([("A/테스트.img", b"first"), ("B/final.img", b"last")]))
        self.assertEqual(report["after"]["entries"], 2)
        selected, _ = tool.rebuild(self.raw, KEY, include=["b/FINAL.img", "a/테스트.img"])
        self.assertEqual(selected, output)

    def test_empty_payload_archive_and_long_names(self):
        """零长度正文、移除唯一条目及 255 字节名称都保持边界正确。"""
        raw = fixture([("x" * 255, b"")])
        output, report = tool.rebuild(raw, KEY, exclude=["x" * 255])
        self.assertEqual(output, fixture([]))
        self.assertEqual(report["after"]["entries"], 0)

    def test_rejects_unknown_layout_and_truncations(self):
        """不默默丢弃尾部、不猜测间隔和重叠，截断及异常目录都明确拒绝。"""
        candidates = [self.raw[:end] for end in (0, 16, 20, 51, 52, 200, len(self.raw) - 1)]
        candidates += [self.raw + b"unknown trailer"]
        for at, number in ((16, 0xFFFFFFFF), (20, 1), (20, 845), (24, 0xFFFFFFFF)):
            bad = bytearray(self.raw)
            struct.pack_into("<I", bad, at, number)
            candidates.append(bytes(bad))
        for data in candidates:
            with self.subTest(length=len(data)), self.assertRaises(ValueError):
                tool.rebuild(data, KEY, exclude=["a/delete.img"])

    def test_rejects_missing_or_ambiguous_selections(self):
        """未知路径、空选择及规范化重名不能导致意外删除。"""
        for params in ({}, dict(include=[]), dict(exclude=[]), dict(include=["missing"]),
                       dict(include=["A/delete.img"], exclude=["A/delete.img"])):
            with self.subTest(params=params), self.assertRaises(ValueError):
                tool.rebuild(self.raw, KEY, **params)
        raw = fixture([("a.img", b"x"), ("A.IMG", b"y")])
        with self.assertRaisesRegex(ValueError, "ambiguous"):
            tool.rebuild(raw, KEY, exclude=["a.img"])

    def test_remove_and_independent_receipt_verification(self):
        """删除事务保留完整备份，记录精确哈希且目标名称已移除。"""
        report = self.apply()
        self.assertEqual(report["status"], "applied")
        self.assertEqual(Path(report["backup"]).read_bytes(), self.raw)
        self.assertEqual(self.source.read_bytes(), fixture([("A/테스트.img", b"first"), ("B/final.img", b"last")]))
        tool.verify_receipt(json.loads(self.receipt.read_text(encoding="utf-8")), KEY)
        with self.assertRaises(FileExistsError):
            self.apply(expected_hash=tool.digest(self.source.read_bytes()), entry="B/final.img")

    def test_replace_failure_keeps_source_and_verified_backup(self):
        """替换失败时来源未改变，已创建备份及准备记录仍可供核对。"""
        with patch.object(tool.os, "replace", side_effect=PermissionError("fixture lock")):
            with self.assertRaises(PermissionError):
                self.apply()
        self.assertEqual(self.source.read_bytes(), self.raw)
        report = json.loads(self.receipt.read_text(encoding="utf-8"))
        self.assertEqual(report["status"], "prepared")
        self.assertEqual(Path(report["backup"]).read_bytes(), self.raw)

    def test_hash_and_backup_location_fail_before_mutation(self):
        """意外来源版本和错误备份位置都在替换之前失败。"""
        for changes in (dict(expected_hash="0" * 64), dict(backup_dir=self.client / "backup"),
                        dict(backup_dir=self.project / "backup"), dict(entry="missing")):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                self.apply(**changes)
            self.assertEqual(self.source.read_bytes(), self.raw)
            self.assertFalse(self.receipt.exists())

    def test_restore_is_exact_and_refuses_unrelated_changes(self):
        """只恢复仍匹配修改后哈希的来源，备份与维护记录不被删除。"""
        report = self.apply()
        with self.assertRaises(ValueError):
            tool.restore(self.receipt, "0" * 64, KEY)
        after = self.source.read_bytes()
        self.source.write_bytes(after + b"external change")
        with self.assertRaises(ValueError):
            tool.restore(self.receipt, report["after"]["sha256"], KEY)
        self.source.write_bytes(after)
        restored = tool.restore(self.receipt, report["after"]["sha256"], KEY)
        self.assertEqual(restored["status"], "restored")
        self.assertEqual(self.source.read_bytes(), self.raw)
        self.assertTrue(Path(report["backup"]).exists())

    def test_new_output_cannot_overwrite_existing_file(self):
        """新归档输出采用独占创建，不覆盖来源或已有其他文件。"""
        with self.assertRaises(FileExistsError):
            tool.write_new(self.source, b"replacement")
        self.assertEqual(self.source.read_bytes(), self.raw)


if __name__ == "__main__":
    unittest.main()
