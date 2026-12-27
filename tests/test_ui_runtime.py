"""独立核对 UI 素材、全部打包帧、离屏绘制、输入状态及完整 PVF 直读。"""
from __future__ import annotations
import hashlib
import io
import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
import zlib
from pathlib import Path
from reference_npk import ROOT, read_index, filename_key, parse_img, decode_pixels
from reference_pvf import Archive as PvfArchive, fixture, scene_revisions
from test_ui import record
from test_pvf import BINARY as PVF_TOOL
from viewport import SIZE, WIDTH

sys.path.insert(0, str(ROOT / "tools"))
from exe_disasm import load_pe
from version_manifest import load_sources

BUNDLE = ROOT / "dnf-client"
CLIENT = Path(os.environ.get('DNF_TEST_CLIENT', ROOT / "target/debug" / ("dnf-client.exe" if os.name == "nt" else "dnf-client")))
NPK = ROOT / "target/debug" / ("npk-tool.exe" if os.name == "nt" else "npk-tool")


def ui_tables(archive):
    """从本地客户端保留 Assets 初始化时读取的经验表、决斗场和频道配置。"""
    paths = ('character/exptable.tbl', 'etc/pvpmapbasicdata.etc', 'etc/pvp_ref.etc',
             'etc/pvppracticeailist.etc', 'etc/pvpchannellist.etc', 'etc/serverparameter.etc')
    return [(path, archive.read(path)) for path in paths]


def call(binary, *args, ok=True):
    """执行项目 CLI，所有验证都由 Python 调度，不操作桌面。"""
    result = subprocess.run([str(binary), *map(str, args)], cwd=ROOT, capture_output=True, timeout=120)
    if (result.returncode == 0) != ok or b"panicked" in result.stderr:
        raise AssertionError(result.stderr.decode("utf-8", errors="replace"))
    return result


def png(path):
    """使用标准库独立解码 RGB PNG，并核对分块 CRC 与全部行过滤器。"""
    raw = path.read_bytes()
    assert raw[:8] == b"\x89PNG\r\n\x1a\n"
    at, compressed = 8, bytearray()
    while at < len(raw):
        size, kind = struct.unpack_from(">I4s", raw, at)
        body = raw[at+8:at+8+size]
        assert zlib.crc32(kind + body) == struct.unpack_from(">I", raw, at+8+size)[0]
        if kind == b"IHDR":
            width, height, depth, color, compression, filtering, interlace = struct.unpack(">2I5B", body)
            assert (depth, color, compression, filtering, interlace) == (8, 2, 0, 0, 0)
        elif kind == b"IDAT":
            compressed.extend(body)
        at += size + 12
    data = zlib.decompress(compressed)
    stride = width * 3
    assert len(data) == height * (stride+1)
    previous, rows = bytes(stride), []
    for y in range(height):
        mode = data[y*(stride+1)]
        assert mode <= 4
        row = bytearray(data[y*(stride+1)+1:(y+1)*(stride+1)])
        # 宽屏每帧解码超过百万个通道。按行选择过滤器，避免为每个字节创建距离数组。
        if mode == 1:
            for x in range(3, stride):
                row[x] = (row[x] + row[x-3]) & 255
        elif mode == 2:
            for x in range(stride):
                row[x] = (row[x] + previous[x]) & 255
        elif mode == 3:
            for x in range(stride):
                left = row[x-3] if x >= 3 else 0
                row[x] = (row[x] + (left + previous[x]) // 2) & 255
        elif mode == 4:
            for x in range(stride):
                left, above = row[x-3] if x >= 3 else 0, previous[x]
                corner = previous[x-3] if x >= 3 else 0
                da, db = above - corner, left - corner
                a, b, c = abs(da), abs(db), abs(da + db)
                paeth = left if a <= b and a <= c else above if b <= c else corner
                row[x] = (row[x] + paeth) & 255
        rows.append(bytes(row))
        previous = row
    return width, height, rows


def placed(kind, strings, integers, x, y):
    """独立生成位于可点击坐标的控件，不依赖业务名称。"""
    return record(kind, strings, integers).replace("-19\n25", f"{x}\n{y}")


class UiRuntimeTests(unittest.TestCase):
    """覆盖素材来源、像素解码、共享渲染与本地控件生命周期。"""
    @classmethod
    def setUpClass(cls):
        """读取已经构建的本地素材清单，不自动修改或重打包。"""
        if not (BUNDLE / "ui-resources.json").exists():
            raise unittest.SkipTest("run tools/ui_resources.py to build local assets")
        cls.manifest = json.loads((BUNDLE / "ui-resources.json").read_text(encoding="utf-8"))
        cls.font_profile = json.loads((BUNDLE / 'ui-font.json').read_text(encoding='utf-8'))
        cls.key = filename_key(ROOT / "raw-exe/DNF.exe")

    def setUp(self):
        """为每项检查隔离新输出，已有来源始终只读。"""
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.folder = Path(self.temp.name)

    def fixture_assets(self, text):
        """创建隔离素材副本和可编辑 PVF，验证没有脚本镜像依赖。"""
        root = self.folder / "assets"
        root.mkdir()
        names = ["ui-resources.json", self.manifest["native_strings"]["path"]]
        names += [p["output"] for p in self.manifest["packages"]]
        names += [p["path"] for p in self.manifest["fonts"]]
        names += ['ui-font.json'] + [p['path'] for p in self.font_profile['faces']]
        for name in names:
            destination = root / name
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(BUNDLE / name, destination)
        tables = ui_tables(PvfArchive.open(BUNDLE / 'Script.pvf'))
        (root / "Script.pvf").write_bytes(fixture([("test.ui", text.encode("cp949")), *tables], True))
        return root

    def render(self, root, events=()):
        """通过离屏输入回放获取与真实窗口相同的控件状态和 PNG。"""
        output = self.folder / f"{len(list(self.folder.glob('*.png')))}.png"
        commands = output.with_suffix(".json")
        commands.write_text(json.dumps(events), encoding="utf-8")
        result = call(CLIENT, "--assets", root, "--ui", "test.ui", "--events", commands, "--screenshot", output)
        frame = png(output)
        self.assertEqual(frame[:2], SIZE)
        return json.loads(result.stdout), frame

    def test_source_copy_and_selected_npk_bodies_and_all_pixels(self):
        """逐包比对来源正文、名称与不解释区域，全部 1176 帧独立解压一致。"""
        source = load_sources()["client"]
        digest = hashlib.sha256((BUNDLE / "Script.pvf").read_bytes()).hexdigest()
        self.assertIn(digest, scene_revisions(self.manifest["pvf_sha256"]))
        self.assertFalse((BUNDLE / "pvf").exists())
        self.assertFalse(any(BUNDLE.rglob("*.ui")))
        frames, images = 0, 0
        for package in self.manifest["packages"]:
            new_path = BUNDLE / package["output"]
            new, old = new_path.read_bytes(), (source / package["source"]).read_bytes()
            self.assertEqual(hashlib.sha256(new).hexdigest(), package["sha256"])
            self.assertEqual(hashlib.sha256(old).hexdigest(), package["source_sha256"])
            new_entries = read_index(io.BytesIO(new), len(new), self.key)
            old_entries = read_index(io.BytesIO(old), len(old), self.key)
            originals = {e["path"].lower(): e for e in old_entries}
            self.assertEqual(new[20+264*len(new_entries):20+264*len(new_entries)+32],
                             old[20+264*len(old_entries):20+264*len(old_entries)+32])
            self.assertEqual([e["path"] for e in new_entries], [e["path"] for e in package["entries"]])
            for entry in new_entries:
                original = originals[entry["path"].lower()]
                self.assertEqual(new[28+264*entry["index"]:284+264*entry["index"]],
                                 old[28+264*original["index"]:284+264*original["index"]])
                body = new[entry["offset"]:entry["offset"]+entry["bytes"]]
                self.assertEqual(body, old[original["offset"]:original["offset"]+original["bytes"]])
                image = parse_img(body)
                self.assertEqual(json.loads(call(NPK, "img", new_path, entry["path"]).stdout), image)
                for i in range(len(image["frames"])):
                    _, pixels = decode_pixels(body, image, i)
                    actual = json.loads(call(NPK, "frame", new_path, entry["path"], i).stdout)
                    self.assertEqual(actual["pixel_sha256"], None if pixels is None else hashlib.sha256(pixels).hexdigest())
                    self.assertEqual(actual["pixel_bytes"], None if pixels is None else len(pixels))
                    frames += 1
                images += 1
        self.assertEqual((len(self.manifest["packages"]), images, frames), (8, 15, 1176))
        for font in self.manifest["fonts"]:
            self.assertEqual((BUNDLE / font["path"]).read_bytes(), (source / font["path"]).read_bytes())

    def test_all_real_ui_render_without_pending_consumers(self):
        """真实 14 个界面全部离屏生成，全部消费者均已接入。"""
        output = self.folder / "render"
        reports = json.loads(call(CLIENT, "--render-all", output).stdout)
        self.assertEqual((len(reports), sum(r["controls"] for r in reports)), (14, 120))
        self.assertEqual((sum(r["drawn"] for r in reports), sum(len(r["pending"]) for r in reports)), (120, 0))
        for i, report in enumerate(reports):
            width, height, rows = png(output / f"{i:02}.png")
            self.assertEqual((width, height), SIZE)
            self.assertTrue(any(row != bytes([39, 35, 43])*WIDTH for row in rows))
            self.assertEqual(report["drawn"] + len(report["pending"]), report["controls"])

    def test_checkbox_radio_disabled_and_release_outside(self):
        """公共控件只在同处按下释放时改变；禁用状态阻止切换。"""
        text = placed("basic check box", [], [0], 20, 30)
        text += placed("checkbox", ["interface/windowcommon.img"], [49, 50, 51, 52, 1], 70, 30)
        text += placed("radiobutton", ["interface/windowcommon.img"],
                       [2, 49, 50, 51, 52, 0, 0, 49, 50, 51, 52, 30, 0, 0], 120, 30)
        root = self.fixture_assets(text)
        start, _ = self.render(root)
        self.assertEqual([s["checked"] for s in start["states"]], [False, True, False])
        events = [{"type": "pointer", "x": 21, "y": 31}, {"type": "mouse", "down": True}, {"type": "mouse", "down": False}]
        clicked, _ = self.render(root, events)
        self.assertTrue(clicked["states"][0]["checked"])
        disabled, _ = self.render(root, [{"type": "disabled", "control": 0, "value": True}] + events)
        self.assertFalse(disabled["states"][0]["checked"])
        outside, _ = self.render(root, events[:2] + [{"type": "pointer", "x": 500, "y": 400}, events[-1]])
        self.assertFalse(outside["states"][0]["checked"])
        selected, _ = self.render(root, [{"type": "pointer", "x": 151, "y": 31}] + events[1:])
        self.assertEqual(selected["states"][2]["selection"], 1)

    def test_current_pvf_replacement_is_read_without_extraction(self):
        """使用原格式写入后立即按归档读取，来源 SHA 不能锁死可编辑 PVF。"""
        root = self.fixture_assets(placed("image", ["interface/windowcommon.img"], [49], 20, 20))
        before, (_, _, old_rows) = self.render(root)
        changed = self.folder / "edited.ui"
        changed.write_bytes(placed("image", ["interface/windowcommon.img"], [49], 200, 200).encode("cp949"))
        output = root / "new.pvf"
        call(PVF_TOOL, "replace", root / "Script.pvf", "test.ui", changed, output)
        os.replace(output, root / "Script.pvf")
        after, (_, _, rows) = self.render(root)
        self.assertEqual((before["drawn"], after["drawn"]), (1, 1))
        self.assertNotEqual(old_rows, rows)
        self.assertFalse((root / "pvf").exists())

    def test_font_styles_have_distinct_pixels_and_outline(self):
        """四种样式共用字体，描边增加暗像素，加粗扩大正文像素。"""
        output = self.folder / "font.png"
        call(CLIENT, "--font-sample", output)
        width, height, rows = png(output)
        self.assertEqual((width, height), SIZE)
        samples = [b"".join(rows[25+i*50:65+i*50]) for i in range(4)]
        self.assertEqual(len(set(samples)), 4)
        counts = [sum(row[i:i+3] == b"\xff\xff\xff" for i in range(0, len(row), 3)) for row in samples]
        self.assertGreater(counts[1], counts[0])
        for i in (2, 3):
            self.assertTrue(any(max(samples[i][j:j+3]) < 40 for j in range(0, len(samples[i]), 3)))

    def test_pvf_text_style_truncation_and_nonzero_flags(self):
        """从真实 PVF 读取九整数样式，验证低位截断及独立描边、加粗开关。"""
        values = [5420, 100, 1, 0, 0, 1, 255, 255, 255]
        root = self.fixture_assets(placed("text", [], values, 100, 100))
        _, (_, _, normal) = self.render(root)
        variants = [[5420, 65636, 257, 0, 0, 65537, 511, 511, 511],
                    [5420, 100, 1, -3, 0, 1, 255, 255, 255],
                    [5420, 100, 1, 0, -7, 1, 255, 255, 255]]
        pictures = []
        tables = ui_tables(PvfArchive.open(root / 'Script.pvf'))
        for params in variants:
            (root / "Script.pvf").write_bytes(fixture([("test.ui", placed("text", [], params, 100, 100).encode("cp949")),
                *tables], True))
            _, (_, _, rows) = self.render(root)
            pictures.append(rows)
        self.assertEqual(normal, pictures[0])
        self.assertNotEqual(normal, pictures[1])
        self.assertNotEqual(normal, pictures[2])
        self.assertNotEqual(pictures[1], pictures[2])

    def test_static_evidence_ranges_and_font_selection_table(self):
        """逐段复核 EXE 字节摘要，防止文档地址与实际分析版本漂移。"""
        doc = json.loads((ROOT / "docs/pvf-script/evidence/ui-exe.json").read_text(encoding="utf-8"))
        raw, _, _, offset = load_pe(ROOT / "raw-exe/DNF.exe")
        self.assertEqual(hashlib.sha256(raw).hexdigest(), doc["exe_sha256"])
        for block in doc["ranges"]:
            start, end = int(block["start"], 16), int(block["end"], 16)
            self.assertEqual(hashlib.sha256(raw[offset(start):offset(end-1)+1]).hexdigest(), block["sha256"])
        self.assertEqual(len(doc["controls"]), 15)
        self.assertEqual(doc["native_font_names"]["5420"], "돋움")
        self.assertEqual([r["minimum_size"] for r in doc["font_ranges"]], [11, 12, 12, 0])

    @unittest.skipUnless(os.name == "nt", "native window smoke runs on the current Windows host")
    def test_hidden_native_window_presents_and_exits(self):
        """自动创建隐藏原生窗口、提交真实表面并退出，不控制用户桌面。"""
        self.assertIn(b"presented 1 frame(s)", call(CLIENT, "--window-smoke").stdout)


if __name__ == "__main__":
    unittest.main(verbosity=2)
