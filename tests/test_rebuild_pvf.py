"""测试原版 PVF 到宽屏归档的独立重建，不读现有 dnf-client。"""
import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import rebuild_pvf
from reference_pvf import Archive, WIDE_SHA256, fixture


class RebuildPvfTests(unittest.TestCase):
    """检查原始行匹配、封装、错误保护和实际客户端重建。"""

    def setUp(self):
        """每个测试使用独立的空目录并在结束后清理。"""
        folder = ROOT / "artifacts" / "resource-rebuild" / "pvf"
        folder.mkdir(parents=True, exist_ok=True)
        temp = tempfile.TemporaryDirectory(dir=folder)
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def test_original_line_numbers_and_bytes(self):
        """前一处插入行后仍沿用原始行号，不改 CP949 字节和文件末尾换行。"""
        raw = b"\xc7\xd1\r\n10\r\n20\r\n30\r\n"
        edits = [[1, ["10"], ["11", "12"]], [3, ["30"], ["31"]]]
        self.assertEqual(
            rebuild_pvf._edit("a.map", raw, edits),
            b"\xc7\xd1\r\n11\r\n12\r\n20\r\n31\r\n",
        )
        with self.assertRaisesRegex(ValueError, "a.map"):
            rebuild_pvf._edit("a.map", raw.replace(b"30", b"39"), edits)

    def test_archive_relocation(self):
        """在小型 Citris 归档中同时扩展和缩短条目，核对未变正文和目录顺序。"""
        files = [
            ("first.map", b"one"),
            ("middle.skl", b"unchanged"),
            ("end.til", b"123456789"),
            ("last.ani", b"\xff\0"),
        ]
        source = Archive(fixture(files, citris=True))
        changes = {"first.map": b"new content", "end.til": b""}
        target = self.root / "result.pvf"
        rebuild_pvf._write(source, changes, target)
        revised = Archive.open(target)
        rebuild_pvf.verify_scope(source, revised, changes)
        self.assertEqual((source.guid, source.version), (revised.guid, revised.version))
        for path, data in files:
            self.assertEqual(revised.read(path), changes.get(path, data))

    def test_reject_same_directory_or_wrong_version(self):
        """拒绝写回原目录，错误的频道档不得影响其他已有输出。"""
        source = self.root / "client"
        source.mkdir()
        (source / "ChannelScript.pvf").write_bytes(b"wrong revision")
        with self.assertRaisesRegex(ValueError, "原始客户端"):
            rebuild_pvf.rebuild(source, source)
        target = self.root / "output"
        target.mkdir()
        marker = target / "Script.pvf"
        marker.write_bytes(b"keep")
        with self.assertRaisesRegex(ValueError, "ChannelScript.pvf"):
            rebuild_pvf.rebuild(source, target)
        self.assertEqual(marker.read_bytes(), b"keep")
        self.assertEqual(list(target.iterdir()), [marker])

    def test_rebuild_original(self):
        """按本地来源配置重建，独立比对已验收的宽屏归档和原始频道档。"""
        source = os.environ.get("CITRIS_CLIENT")
        config = ROOT / "config" / "sources.local.json"
        if not source and config.is_file():
            source = json.loads(config.read_text(encoding="utf-8-sig")).get("client")
        if not source:
            self.skipTest("请设置 CITRIS_CLIENT 指向 Citris-60 原版目录")
        client = ROOT / Path(source).expanduser()
        target = self.root / "重建目录"
        target.mkdir()
        marker = target / "unrelated"
        marker.write_bytes(b"keep")
        rebuild_pvf.rebuild(client, target)
        self.assertEqual(marker.read_bytes(), b"keep")
        with (target / "Script.pvf").open("rb") as stream:
            self.assertEqual(hashlib.file_digest(stream, "sha256").hexdigest(), WIDE_SHA256)
        self.assertEqual(
            (target / "ChannelScript.pvf").read_bytes(),
            (client / "ChannelScript.pvf").read_bytes(),
        )


if __name__ == "__main__":
    unittest.main(verbosity=2)
