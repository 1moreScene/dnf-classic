"""验证物品调研的全量覆盖、真实注册入口、原 EXE 类型映射和证据重建。"""
from __future__ import annotations

import collections
import csv
import hashlib
import io
import json
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from item_script_research import OUTPUT, lex, registry, meaning_for, exe_evidence
from reference_pvf import Archive, fixture
from reference_item_types_exe import OriginalStackableTypes
from test_pvf import decode, tags
from version_manifest import load_sources


class ItemScriptResearchTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        """只读取已配置原 PVF 和生成资料，不启动客户端或修改来源。"""
        cls.archive = Archive.open(load_sources()["client"] / "Script.pvf")
        cls.report = json.loads((OUTPUT / "evidence.json").read_text(encoding="utf-8"))
        cls.files = list(csv.DictReader(io.StringIO((OUTPUT / "files.tsv").read_text(encoding="utf-8")), delimiter="\t"))

    def test_quoted_values_and_comments_are_not_tags(self):
        """避免把徽章类型参数、注释及多行字符串误计为标签。"""
        tokens, comments, errors = lex("// [fake]\n[type] `[avatar jewel]`\n[text] `a\n[quoted]` /* [hidden] */\n[/text]")
        self.assertFalse(errors)
        self.assertEqual([t["value"] for t in tokens if t["kind"] == "tag"], ["[type]", "[text]", "[/text]"])
        self.assertEqual(len(comments), 2)
        self.assertEqual(tokens[-1]["line"], 5)
        tokens, _, errors = lex("[ok] 1\n[broken")
        self.assertTrue(errors)
        self.assertEqual([t["value"] for t in tokens], ["[ok]", "1"])

    def test_registry_keeps_zero_aliases_and_ignores_comments(self):
        """保留 0 号编号与多编号引用，禁止用未过滤注释的全局正则吞掉首项。"""
        archive = Archive(fixture([("stackable/stackable.lst", b"0 `a.stk`\n// 99 `wrong.stk`\n1 `a.stk`\n2 `b.equ`\n")]))
        rows = registry(archive, "stackable/stackable.lst")
        self.assertEqual([r["id"] for r in rows], [0, 1, 2])
        self.assertEqual([r["path"] for r in rows], ["stackable/a.stk", "stackable/a.stk", "stackable/b.equ"])

    def test_all_source_item_entries_are_covered_with_matching_hashes(self):
        """逐文件验证没有漏掉目录外条目、旧样例或 .equ 后缀 STK。"""
        expected = {p for p in self.archive.by_path if p.endswith((".equ", ".stk", ".cre", ".pet"))}
        self.assertEqual({r["path"] for r in self.files}, expected)
        self.assertEqual(len(self.files), len(expected))
        self.assertEqual(len(expected), 31030)
        self.assertEqual(hashlib.sha256(self.archive.data).hexdigest(), self.report["source"]["sha256"])
        for row in self.files:
            raw = self.archive.read(row["path"])
            self.assertEqual(hashlib.sha256(raw).hexdigest(), row["sha256"], row["path"])
            self.assertEqual(len(raw), int(row["bytes"]))

    def test_all_tag_counts_match_independent_scan_and_rust_inventory(self):
        """跨 Python 独立词法统计及既有 Rust 全量清单，核验标签次数和涉及正文数。"""
        independent = collections.Counter()
        independent_files = collections.Counter()
        for row in self.files:
            found, bad = tags(decode(self.archive.read(row["path"]))[1])
            self.assertFalse(bad, row["path"])
            independent.update(tag for tag, _, _ in found)
            independent_files.update({tag for tag, _, _ in found})
        actual, actual_files = collections.Counter(), collections.Counter()
        for group in self.report["groups"].values():
            actual.update({tag: row["count"] for tag, row in group["tags"].items()})
            actual_files.update({tag: row["files"] for tag, row in group["tags"].items()})
        self.assertEqual(independent, actual)
        self.assertEqual(independent_files, actual_files)
        rust = json.loads((ROOT / "docs/pvf-script/generated/inventory.json").read_text(encoding="utf-8"))
        rust_tags = collections.Counter()
        for extension in (".equ", ".stk", ".cre", ".pet"):
            rust_tags.update({tag: row["occurrences"] for tag, row in rust["types"][extension]["tags"].items()})
        self.assertEqual(rust_tags, actual)

    def test_registry_classification_includes_equ_suffix_recipes(self):
        """直接核对原清单每行与分类索引，设计图按 STK 注册入口处理。"""
        by_path = {r["path"]: r for r in self.files}
        rows = registry(self.archive, "stackable/stackable.lst")
        self.assertEqual(len(rows), 5690)
        self.assertEqual(rows[0]["id"], 0)
        equ_rows = [r for r in rows if r["path"].endswith(".equ")]
        self.assertEqual(len(equ_rows), 1657)
        for row in rows:
            indexed = by_path[row["path"]]
            self.assertEqual(indexed["family"], "stk")
            self.assertIn(row["id"], [int(n) for n in indexed["ids"].split(",")])
        for row in equ_rows:
            self.assertEqual(by_path[row["path"]]["type"], "[recipe]")

    def test_original_exe_executes_every_extracted_stackable_type(self):
        """逐类型执行原比较和写入分支，验证静态提取没有把类型值/参数列颠倒。"""
        machine = OriginalStackableTypes()
        native = self.report["exe"]["stackable_types"]
        self.assertEqual([r["code"] for r in native], list(range(25)))
        for row in native:
            with self.subTest(value=row["value"]):
                self.assertEqual(machine.evaluate(row["value"], 37), (row["code"], 37))
                self.assertEqual(machine.evaluate(row["value"], -1), (row["code"], 0xFFFFFFFF))
        self.assertEqual(machine.evaluate("[pandora box]", 9), (0xFFFFFFFF, 9))
        self.assertEqual(machine.evaluate("[unknown]", 9), (0xFFFFFFFF, 9))

    def test_exe_evidence_rebuilds_and_semantic_boundaries_remain_explicit(self):
        """重建静态证据，并验证未知项不能自动获得含义或把旧拼写当别名。"""
        self.assertEqual(exe_evidence(), self.report["exe"])
        meanings = json.loads((OUTPUT / "meanings.json").read_text(encoding="utf-8"))
        self.assertEqual(meaning_for(meanings, "stk", "[unknown]")["evidence"], "待证")
        self.assertIn("不能自动", meaning_for(meanings, "equ", "[creature experience amount]")["meaning"])
        self.assertNotEqual(meaning_for(meanings, "cre", "[move speed]"), meaning_for(meanings, "equ", "[move speed]"))
        for group in self.report["groups"].values():
            for tag, row in group["tags"].items():
                if row["semantics"]["evidence"] != "待证":
                    self.assertTrue(row["semantics"]["sources"], tag)


if __name__ == "__main__":
    unittest.main()
