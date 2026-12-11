"""使用独立构造的 PVF 和真实 .ui 核对完整控件记录及畸形参数。"""
from __future__ import annotations
import json
import os
import tempfile
import unittest
from pathlib import Path
from reference_pvf import Archive, fixture
from test_pvf import call, ROOT, TOKEN_RE

KINDS = {"button": ("button", 1, 4), "image": ("image", 1, 1), "text": ("text", 0, 9),
         "animation": ("animation", 1, 0), "numberset": ("number_set", 1, 6),
         "editbox": ("edit_box", 1, 6), "vscroll": ("v_scroll", 2, 11),
         "checkbox": ("check_box", 1, 5), "radiobutton": ("radio_button", 1, 2),
         "basic button": ("basic_button", 0, 1), "basic check box": ("basic_check_box", 0, 1),
         "basic combo box": ("basic_combo_box", 0, 0), "basic list box": ("basic_list_box", 0, 0),
         "text button": ("text_button", 1, 5), "time": ("time", 1, 9)}


def record(kind, strings, integers, name="test"):
    """独立生成带明确计数的 UI 控件，覆盖负坐标及空字符串。"""
    return "\n".join(["[ui controls]", f"`[{kind}]`", f"`{name}`", "-19", "25", str(len(strings)),
                      *(f"`{s}`" for s in strings), str(len(integers)), *map(str, integers), "[/ui controls]"])


def reference(raw):
    """用正则分词后按计数解析，独立比对 Rust 的每个参数及源位置。"""
    text = raw.decode("cp949")
    tokens = [m for m in TOKEN_RE.finditer(text) if m.lastgroup not in ("ws", "line", "block")]
    output, cursor = [], 0
    while cursor < len(tokens):
        start = tokens[cursor]
        assert start.group() == "[ui controls]"
        kind, name = tokens[cursor+1].group()[1:-1], tokens[cursor+2].group()[1:-1]
        x, y, count = (int(tokens[cursor+i].group()) for i in (3, 4, 5))
        cursor += 6
        strings = [m.group()[1:-1] for m in tokens[cursor:cursor+count]]
        cursor += count
        count = int(tokens[cursor].group())
        cursor += 1
        integers = [int(m.group()) for m in tokens[cursor:cursor+count]]
        cursor += count
        end = tokens[cursor]
        assert end.group() == "[/ui controls]"
        cursor += 1
        output.append(dict(kind=KINDS[kind[1:-1]][0], type_name=kind, name=name, position=[x, y],
                           strings=strings, integers=integers, line=text.count("\n", 0, start.start())+1,
                           utf8_start=len(text[:start.start()].encode("utf-8")), utf8_end=len(text[:end.end()].encode("utf-8"))))
    return dict(encoding="cp949", controls=output)


class UiTests(unittest.TestCase):
    """验证全部 EXE 工厂类型、实际语料、计数边界和源位置。"""
    def setUp(self):
        """创建隔离测试目录，避免写入真实 Script.pvf。"""
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.pvf = self.root / "ui.pvf"

    def parse(self, text, ok=True):
        """通过真实 CLI 解析由独立 Python 生成的 PVF。"""
        raw = text.encode("cp949")
        self.pvf.write_bytes(fixture([("test.ui", raw)]))
        result = call("ui", self.pvf, "test.ui", ok=ok)
        return json.loads(result.stdout) if ok else result

    def test_all_factory_types_and_extra_arguments(self):
        """15 种工厂类型全部支持，未使用的额外参数仍逐个保留。"""
        rows = []
        for kind, (_, ns, ni) in KINDS.items():
            rows.append(record(kind, ["", "interface/test.img"][:ns]+["extra"], [0]*ni+[999], "한글"))
        text = "// 注释\n".replace("注释", "comment")+"\n".join(rows)
        self.assertEqual(self.parse(text), reference(text.encode("cp949")))

    def test_reject_missing_consumer_fields(self):
        """包括 EXE 防护数量与实际访问数量不一致的 text、numberset。"""
        for kind, (_, ns, ni) in KINDS.items():
            if ni:
                with self.subTest(kind=kind):
                    self.parse(record(kind, [""]*ns, [0]*(ni-1)), ok=False)

    def test_radio_dynamic_count_and_selection_preserved(self):
        """单选按钮的动态六整数记录不能越界，默认选择值原样保留。"""
        p = [2, 1, 2, 3, 4, -4, 20, 5, 6, 7, 8, 40, 20, 1]
        self.assertEqual(self.parse(record("radiobutton", ["test.img"], p))["controls"][0]["integers"], p)
        for bad in ([2, 0], [-1, 0], [2147483647, 0]):
            self.parse(record("radiobutton", ["test.img"], bad), ok=False)

    def test_bad_tags_numbers_counts_and_trailing_tokens(self):
        """未知类型、负数量、溢出、错误词法类型及未闭合区段均报错。"""
        good = record("button", ["x.img"], [0]*4)
        cases = [good.replace("[button]", "[unknown]"), good.replace("[/ui controls]", "[/wrong]"),
                 good.replace("\n-19\n", "\n2147483648\n"), good.replace("\n-19\n", "\n1.5\n"),
                 good.replace("\n1\n`x.img`", "\n-1\n`x.img`"), good.replace("`x.img`", "x.img"),
                 good+"\nextra", good[:-1], good.replace("\n4\n", "\n2147483647\n"), "[ui controls]\n"]
        for text in cases:
            with self.subTest(text=text[:80]): self.parse(text, ok=False)
        self.assertEqual(self.parse("/* empty */"), dict(encoding="cp949", controls=[]))

    def test_real_all_ui_exact_arguments(self):
        """真实 PVF 的 14 个文件、120 个控件逐字段对比独立解析。"""
        source = ROOT / "dnf-client/Script.pvf"
        if not source.exists(): self.skipTest("local client bundle unavailable")
        archive = Archive.open(source)
        actual = json.loads(call("ui-verify", source).stdout)
        expected = {e["path"]: reference(archive.read(e["path"])) for e in archive.entries if e["path"].endswith(".ui")}
        self.assertEqual(actual, expected)
        self.assertEqual(len(actual), 14)
        self.assertEqual(sum(len(d["controls"]) for d in actual.values()), 120)


if __name__ == "__main__":
    unittest.main(verbosity=2)
