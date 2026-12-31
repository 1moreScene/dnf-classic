"""只在临时目录验证逐文件资源比较和字体路径例外。"""
import csv
import hashlib
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parents[1] / "tools"
sys.path.insert(0, str(TOOLS))
import compare_resources as compare


class CompareResources(unittest.TestCase):
    """使用真实文件和脚本命令行，避免依赖当前开发机的游戏目录。"""

    def setUp(self):
        """建立两个独立目录及尚未创建的报告位置。"""
        sandbox = tempfile.TemporaryDirectory()
        self.addCleanup(sandbox.cleanup)
        self.root = Path(sandbox.name)
        self.reference = self.root / "基准"
        self.actual = self.root / "actual tree"
        self.reference.mkdir()
        self.actual.mkdir()

    @staticmethod
    def install(root, files):
        """保留精确的相对文件名和正文，不进行换行转换。"""
        for name, data in files.items():
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)

    def run_tool(self, expected, name="report", *, allow=False):
        """从独立进程依次核对退出码、标准输出、报告摘要及完整 TSV。"""
        report = self.root / name
        command = [sys.executable, "-S", str(TOOLS / "compare_resources.py"),
                   "--reference", str(self.reference), "--actual", str(self.actual),
                   "--report", str(report)]
        if allow:
            command.append("--allow-font-path")
        result = subprocess.run(command, capture_output=True, timeout=20)
        self.assertEqual(result.returncode, expected, result.stderr)
        if expected == 2:
            self.assertTrue(result.stderr)
            return
        summary = json.loads((report / "summary.json").read_bytes())
        self.assertEqual(summary, json.loads(result.stdout))
        self.assertEqual(summary["ok"], expected == 0)
        with (report / "comparison.tsv").open(encoding="utf-8", newline="") as stream:
            rows = list(csv.DictReader(stream, delimiter="\t"))
        self.assertEqual(len(rows), summary["same"] + summary["differences"])
        return summary, rows

    def test_inventories(self):
        """根配置除外，隐藏文件、旧包、同名子目录配置及零长度文件也要核对。"""
        common = {"ImagePacks2/旧版.npk": b"one", "sub/DNF.cfg": b"nested", ".hidden": b""}
        self.install(self.reference, {**common, "DNF.cfg": b"old", "DNF.cfg.lock": b"lock"})
        self.install(self.actual, {**common, "DNF.cfg": b"new"})
        summary, rows = self.run_tool(0)
        self.assertEqual(summary["reference_files"], len(common))
        self.assertEqual(summary["actual_files"], len(common))
        self.assertEqual(summary["reference_bytes"], 9)
        self.assertEqual(summary["actual_bytes"], 9)
        self.assertEqual({row["reference_path"] for row in rows}, common.keys())
        for row in rows:
            payload = common[row["reference_path"]]
            digest = hashlib.sha256(payload).hexdigest()
            self.assertEqual(row["reference_sha256"], digest)
            self.assertEqual(row["actual_sha256"], digest)
            self.assertEqual(int(row["actual_bytes"]), len(payload))

    def test_path_case_and_content(self):
        """即使底层卷不区分大小写，也能报告目录和文件名的实际大小写及同长度内容差异。"""
        self.install(self.reference, {"Art/Foo.img": b"x", "missing": b"old", "same-size": b"AA"})
        self.install(self.actual, {"art/foo.IMG": b"x", "extra": b"", "same-size": b"AB"})
        summary, rows = self.run_tool(1, allow=True)
        by_status = {row["status"]: row for row in rows}
        self.assertEqual(summary["differences"], 4)
        for key in ("missing", "extra", "case_mismatch", "changed"):
            self.assertEqual(summary[key], 1)
        self.assertEqual(by_status["case_mismatch"]["reference_path"], "Art/Foo.img")
        self.assertEqual(by_status["case_mismatch"]["actual_path"], "art/foo.IMG")
        self.assertEqual(by_status["missing"]["actual_sha256"], "")
        self.assertEqual(by_status["extra"]["reference_bytes"], "")
        self.assertNotEqual(by_status["changed"]["reference_sha256"], by_status["changed"]["actual_sha256"])

    def test_case_collision(self):
        """模拟区分大小写的卷，精确命中优先，不能因大小写折叠丢失另一份文件。"""
        self.assertEqual(compare._pairs({"X", "x"}, {"x"}), [("X", ""), ("x", "x")])
        self.assertCountEqual(compare._pairs({"AB", "ab"}, {"aB"}), [("AB", ""), ("ab", ""), ("", "aB")])

    @staticmethod
    def profile(**fields):
        """生成只含一个额外本机字体的最小配置。"""
        face = {"source_kind": "additional-local-font", "sha256": "a" * 64, **fields}
        return json.dumps({"faces": [face]}).encode()

    def test_only_font_source_path(self):
        """默认拒绝路径差异，显式允许时仍保留两份原始长度和摘要，报告中不泄露来源路径。"""
        a = self.profile(source_path="/private/user/font.ttc")
        b = self.profile(source_path="/other/font.ttc")
        self.install(self.reference, {"ui-font.json": a})
        self.install(self.actual, {"ui-font.json": b})
        for allow in (False, True):
            summary, rows = self.run_tool(0 if allow else 1, str(allow), allow=allow)
            self.assertEqual(summary["font_path_only"], 1)
            self.assertEqual(summary["differences"], 1)
            self.assertEqual(rows[0]["status"], "font_path_only")
            for side, payload in (("reference", a), ("actual", b)):
                self.assertEqual(int(rows[0][side + "_bytes"]), len(payload))
                self.assertEqual(rows[0][side + "_sha256"], hashlib.sha256(payload).hexdigest())
            self.assertNotIn("/private", str(rows))
        self.install(self.actual, {"ui-font.json": self.profile()})
        self.run_tool(0, "without-location", allow=True)

    def test_other_changes_stay_strict(self):
        """来源种类、字体摘要、格式或非法 JSON 发生变化时，放行选项不能掩盖差异。"""
        a = self.profile(source_path="a")
        for i, (old, new) in enumerate((
            (a, self.profile(source_path="b", sha256="b" * 64)),
            (self.profile(source_kind="Citris-60", source_path="a"),
             self.profile(source_kind="Citris-60", source_path="b")),
            (a, a + b"\n"), (a, b"broken"), (a, self.profile(source_path=123)),
            (a, a.replace(b'"source_path": "a"', b'"source_path": "b", "source_path": "c"')),
        )):
            with self.subTest(i=i):
                self.install(self.reference, {"ui-font.json": old})
                self.install(self.actual, {"ui-font.json": new})
                summary, _ = self.run_tool(1, f"change-{i}", allow=True)
                self.assertEqual(summary["changed"], 1)
                self.assertEqual(summary["font_path_only"], 0)

    def test_protect_sources_and_reports(self):
        """拒绝向源目录、目标目录或已有报告写入，旧报告保持原样。"""
        for folder in (self.reference, self.actual):
            self.run_tool(2, folder / "nested" / "report")
            self.assertFalse((folder / "nested").exists())
        self.install(self.root / "report", {"summary.json": b"old"})
        self.run_tool(2)
        self.assertEqual((self.root / "report/summary.json").read_bytes(), b"old")
        self.assertFalse((self.root / "report/comparison.tsv").exists())


if __name__ == "__main__":
    unittest.main()
