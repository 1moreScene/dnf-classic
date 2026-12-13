"""验证 Citris 文本 ANI 分派、载荷和归档内全部文本帧。"""
import hashlib
import json
import os
import re
import struct
import tempfile
import unittest
from pathlib import Path

from reference_ani import TAGS
from reference_ani_exe import OriginalAni
from reference_pvf import Archive, fixture
from test_pvf import ROOT, call, decode


def parse_baseline_text(raw):
    """独立按基准 PVF 中实际出现的逐行声明构造期望值，未见过的格式直接失败。"""
    names = {name: code for code, name in TAGS.items()}
    frames, paths, globals_ = [], [], []
    offset, count = 0, None
    for line in raw.splitlines(keepends=True):
        start = offset
        offset += len(line)
        if not line.strip():
            continue
        tag, body = re.fullmatch(r"(\[.+?\])\s*(.*)", line.decode("ascii").strip()).groups()
        if tag == "[FRAME MAX]":
            count = int(body)
        elif re.fullmatch(r"\[FRAME\d+\]", tag):
            frames.append(dict(offset=start, boxes=[], parameters=[]))
        elif tag == "[IMAGE]":
            path, index = re.fullmatch(r"`([^`]+)`\s+(-?\d+)", body).groups()
            item = dict(bytes=list(path.encode()), text=path)
            if item not in paths:
                paths.append(item)
            frames[-1].update(image_path_index=paths.index(item), image_frame=int(index))
        elif tag == "[IMAGE POS]":
            frames[-1]["image_position"] = list(map(int, body.split()))
        else:
            if tag in ("[DAMAGE BOX]", "[ATTACK BOX]"):
                data = dict(type="bounds", value=list(map(int, body.split())))
                group = frames[-1]["boxes"]
            else:
                group = frames[-1]["parameters"] if frames else globals_
                if tag == "[IMAGE ROTATE]":
                    data = dict(type="float_bits", value=[struct.unpack("<I", struct.pack("<f", float(body)))[0]])
                elif tag == "[DELAY]":
                    data = dict(type="int", value=int(body))
                elif tag in ("[LOOP]", "[SHADOW]", "[INTERPOLATION]"):
                    data = dict(type="byte", value=int(body))
                else:
                    raise ValueError(tag)
            group.append(dict(code=names[tag], tag=tag, offset=start, value=data))
    if count != len(frames):
        raise ValueError("unexpected frame count in baseline")
    return dict(text_encoding="cp949", image_paths=paths, global_parameters=globals_, frames=frames)


class TextAniTests(unittest.TestCase):
    """经真实 pvf-tool 和独立 PVF 写入器检查文本分支。"""

    def setUp(self):
        """为本用例创建单独的来源归档。"""
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.path = Path(folder.name) / "test.pvf"

    def model(self, text):
        """解析一条文本测试输入，默认使用 CP949。"""
        raw = text if isinstance(text, bytes) else text.encode("cp949")
        self.path.write_bytes(fixture([("a.ani", raw)]))
        return json.loads(call("ani", self.path, "a.ani").stdout)

    def test_all_text_handlers(self):
        """含全部 23 个分派入口和 4 个 SPECTRUM 子项，颜色和循环次数取自原指令。"""
        text = """// 한글
[LOOP] -1 [SHADOW] 0 [COORD] 0x1201
[SPECTRUM] 1 [SPECTRUM TERM] 31 [SPECTRUM LIFE TIME] 50
[SPECTRUM COLOR] 1 2 3 4 [SPECTRUM EFFECT] `MONOCHROME`
[FRAME MAX] 1
[FRAME007] [IMAGE] `A/테스트.img` 70000 [IMAGE POS] -30 25
[SHADOW] 1 [IMAGE RATE] -0.0 2 [IMAGE ROTATE] 1.5 [RGBA] 1 2 3 4 [INTERPOLATION] 2
[GRAPHIC EFFECT] `MONOCHROME` 3 5 7 [DELAY] 30 [DAMAGE TYPE] `SUPERARMOR`
[DAMAGE BOX] 0 1 2 3 4 5 [ATTACK BOX] -2 0 2 4 6 8 [DAMAGE BOX] 1 1 1 1 1 1
[PLAY SOUND] `a.wav` [PRELOAD] 1 [SET FLAG] 0x12345678 [FLIP TYPE] `ALL` [LOOP START]
[FRAME007] [IMAGE] `A/테스트.img` 4 [LOOP END] 99999 [CLIP] 65535 -2 3 4 [DELAY] 42"""
        original = OriginalAni()
        model = self.model(text)
        self.assertEqual(model["image_paths"], [dict(bytes=list("A/테스트.img".encode("cp949")), text="A/테스트.img")])
        global_params = model["global_parameters"]
        self.assertEqual([p["value"]["value"] for p in global_params[:-1]], [1, 0, 1])
        self.assertEqual(global_params[-1]["value"]["value"], dict(enabled=1, parameters=[31, 50],
                         rgba=original.color([1, 2, 3, 4], spectrum=True), effect=5))
        first, second = model["frames"]
        self.assertEqual(first["offset"], text.encode().index(b"[FRAME007]"))
        self.assertEqual((first["image_frame"], first["image_position"]), (70000, [-30, 25]))
        self.assertEqual([b["code"] for b in first["boxes"]], [14, 15, 14])
        self.assertEqual(first["boxes"][1]["value"]["value"], [-2, 0, 2, 4, 6, 8])
        fields = [(p["code"], p["value"].get("value")) for p in first["parameters"]]
        self.assertEqual(fields, [(1, 1), (7, [0x80000000, 0x40000000]), (8, [0x3FC00000]),
            (9, original.color([1, 2, 3, 4])), (10, 1), (11, dict(mode=5, rgb=[3, 5, 7])),
            (12, 30), (13, 1), (16, dict(bytes=list(b"a.wav"), text="a.wav")),
            (17, 1), (23, 0x12345678), (24, 3), (25, None)])
        self.assertEqual([p["value"]["value"] for p in second["parameters"]],
                         [original.text_loop_end(99999), [-1, -2, 3, 4], 42])
        self.assertEqual(second["parameters"][-1]["offset"], text.encode().rindex(b"[DELAY]"))

    def test_enum_names_and_spacedistort(self):
        """颜色载荷限定 MONOCHROME，SPACEDISTORT 清空已赋图像且不吞掉下一项。"""
        names = ["NONE", "DODGE", "LINEARDODGE", "DARK", "XOR"]
        text = "[FRAME000] [IMAGE] `a.img` 3 " + "".join(f"[GRAPHIC EFFECT] `{n}` " for n in names)
        text += "[GRAPHIC EFFECT] `SPACEDISTORT` -3 7 [DELAY] 88 "
        text += "[FLIP TYPE] `HORIZON` [FLIP TYPE] `VERTICAL` [DAMAGE TYPE] `NORMAL` [DAMAGE TYPE] `UNBREAKABLE`"
        frame = self.model(text)["frames"][0]
        self.assertEqual((frame["image_path_index"], frame["image_frame"]), (-1, None))
        values = [p["value"]["value"] for p in frame["parameters"]]
        self.assertEqual(values, [dict(mode=i, rgb=None) for i in range(5)] + [[-3, 7], 88, 1, 2, 0, 2])
        self.assertEqual(self.model(text + " [IMAGE] `b.img` 1")["frames"][0]["image_frame"], 1)

    def test_spectrum_allocation_and_repeated_declarations(self):
        """首次关闭在 TERM 标签后停止，已创建时再次传零仍继续读取其余字段。"""
        tail = ("[SPECTRUM TERM] 11 [SPECTRUM LIFE TIME] 20 [SPECTRUM COLOR] 1 2 3 4 "
                "[SPECTRUM EFFECT] `LINEARDODGE` ")
        model = self.model("[SPECTRUM] 0 [SPECTRUM TERM] [SPECTRUM] 1 " + tail +
                           "[SPECTRUM] 0 " + tail + "[FRAME000] [DELAY] 1 [DELAY] 2")
        first, active, repeated = [item["value"]["value"] for item in model["global_parameters"]]
        self.assertEqual(first, 0)
        self.assertEqual((active["effect"], active["enabled"]), (2, 1))
        self.assertEqual(repeated, dict(active, enabled=0))
        self.assertEqual([item["value"]["value"] for item in model["frames"][0]["parameters"]], [1, 2])

    def test_frame_resize_quoted_strings_and_encodings(self):
        """预建的空帧不伪造标签，图像与声音字节按原正文编码保存。"""
        for encoding, bom in [("cp949", b""), ("utf-8", b"\xef\xbb\xbf"),
                              ("utf-16le", b"\xff\xfe"), ("utf-16be", b"\xfe\xff")]:
            text = "[FRAME MAX] 3 [FRAME999] [IMAGE] `[테스트].img` 1 [PLAY SOUND] `한글` [FRAME002] [IMAGE] `` 0"
            model = self.model(bom + text.encode(encoding))
            self.assertEqual(model["image_paths"][0]["bytes"], list("[테스트].img".encode(encoding)))
            first, second, last = model["frames"]
            self.assertEqual(first["parameters"][0]["value"]["value"]["bytes"], list("한글".encode(encoding)))
            self.assertIsNone(second["image_frame"])
            self.assertEqual((last["image_path_index"], last["parameters"], last["boxes"]), (-1, [], []))

    def test_strict_errors_and_verification(self):
        """坏标签、缺参、错序和越界均在公共验证命令报告，不能静默算入支持数。"""
        wrong = ["[DELAY] 2", "[FRAME MAX] -1", "[FRAME MAX] 2147483647", "[IMAGE POS] 1 2",
                 "[SPECTRUM] 1 [SPECTRUM LIFE TIME] 2", "[FRAME000] [CLIP] 1 2 3",
                 "[FRAME000] [GRAPHIC EFFECT] `SPACEDISTORT` 9", "[FRAME000] [IMAGE] `a.img`",
                 "[FRAME000] [GRAPHIC EFFECT] `MONOCHROME` 1 2", "[FRAME000] [FLIP TYPE] `BAD`",
                 "[FRAME000] [DAMAGE TYPE] `BAD`", "[FRAME000] [FOO]", "[FRAME000] [PRELOAD]",
                 "[FRAME000] [DELAY] 2 3", "[FRAME000] [PLAY SOUND] `", "/* comment */"]
        files = [(f"bad-{i}.ani", s.encode()) for i, s in enumerate(wrong)]
        self.path.write_bytes(fixture(files + [("ok.ani", b"[FRAME000] [DELAY] 10"), ("empty.ani", b"")]))
        report = json.loads(call("ani-verify", self.path, ok=False).stdout)
        self.assertEqual((report["files"], report["parsed_files"], report["frames"]), (len(wrong) + 1, 1, 1))
        self.assertEqual({e["path"] for e in report["errors"]}, {name for name, _ in files})
        folder = self.path.parent / "inventory"
        call("inventory", self.path, folder)
        inventory = json.loads((folder / "inventory.json").read_bytes())
        self.assertEqual(inventory["text_ani"], report)
        self.assertEqual(inventory["binary_ani"]["files"], 0)

    @unittest.skipUnless(os.environ.get("CITRIS_TEST_PVF"), "requires CITRIS_TEST_PVF")
    def test_all_real_text_ani(self):
        """扫描所有实际 ANI，用独立逐行模型校验 Rust 结构摘要和条目集合。"""
        archive = Archive.open(Path(os.environ["CITRIS_TEST_PVF"]))
        expected = []
        digest = hashlib.sha256()
        for entry in archive.entries:
            path = entry["path"]
            if not path.endswith(".ani"):
                continue
            raw = archive.read(path)
            if decode(raw)[0] != "text_lexed":
                continue
            model = parse_baseline_text(raw)
            canonical = json.dumps(model, sort_keys=True, separators=(",", ":")).encode()
            digest.update(struct.pack("<I", len(path.encode())) + path.encode() + hashlib.sha256(canonical).digest())
            expected.append((path, raw))
        self.assertEqual(len(expected), 22)
        self.path.write_bytes(fixture(expected))
        actual = json.loads(call("ani-verify", self.path).stdout)
        self.assertEqual((actual["parsed_files"], actual["frames"]), (22, 90))
        self.assertEqual(actual["model_sha256"], digest.hexdigest())
        inventory = json.loads((ROOT / "docs/pvf-script/generated/inventory.json").read_bytes())
        self.assertEqual(inventory["text_ani"], actual)
