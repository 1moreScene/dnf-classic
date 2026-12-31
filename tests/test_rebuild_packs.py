"""在隔离目录重建 NPK，覆盖旧包、同名条目、跨包音频、限定来源与输出保护。"""
import hashlib
import struct
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import rebuild_packs as packs

KEY = bytes(range(256))


def archive(entries, marker=0):
    """独立构造最小测试包，名称末尾留非零填充以发现重新编码和排序错误。"""
    offset = 52 + len(entries) * 264
    result = bytearray(b"NeoplePack_Bill\0" + struct.pack("<i", len(entries)))
    for name, payload in entries:
        field = (name.encode("cp949") + b"\0").ljust(256, b"\xab")
        result.extend(struct.pack("<II", offset, len(payload)))
        result.extend(a ^ b for a, b in zip(field, KEY, strict=True))
        offset += len(payload)
    return bytes(result) + bytes([marker]) * 32 + b"".join(data for _, data in entries)


class RecipeTests(unittest.TestCase):
    """不依赖已安装的游戏和本机资源。"""

    def setUp(self):
        """准备同名异文的图片、两个音频来源及需要保留的 Git 文件。"""
        sandbox = tempfile.TemporaryDirectory()
        self.addCleanup(sandbox.cleanup)
        root = Path(sandbox.name)
        self.client = root / "Citris-60"
        self.workspace = root / "old"
        self.output = root / "clean"
        self.recipes = root / "recipes"
        a, b = ("sprite/한.img", b"unused"), ("sprite/한.img", b"picked-body")
        c = ("sprite/b.img", b"first-body")
        x, y = ("sound/x.wav", b"sound-x"), ("sound/y.wav", b"sound-y")
        self.originals = {
            "ImagePacks2/source.NPK": archive([a, b, c], 1),
            "SoundPacks/left.npk": archive([x], 2),
            "SoundPacks/right.npk": archive([y], 3),
        }
        self.expected = {
            "ImagePacks2/old.npk": archive([c, b], 1),
            "ImagePacks2/new.npk": archive([b], 1),
            "SoundPacks/item_move.npk": archive([y, x], 3),
        }
        self.install(self.client, self.originals)
        self.install(self.workspace, {**self.expected, packs.TRACKED: b"tracked"})
        baseline = {
            path: {"sha256": hashlib.sha256(data).hexdigest(), "bytes": len(data)}
            for path, data in self.originals.items()
        }
        self.enterContext(patch.object(packs, "_sources", return_value=baseline))
        self.enterContext(patch.object(packs, "RECIPES", self.recipes))
        self.enterContext(patch.object(packs.npk, "filename_key", return_value=KEY))
        packs.capture(self.client, self.workspace, self.recipes)

    @staticmethod
    def install(folder, files):
        """写入隔离样本，不触及仓库中的素材。"""
        for name, data in files.items():
            path = folder / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)

    def test_round_trip(self):
        """移走采集工作区后，仅凭原版和配方重放，逐字节核对全部目标。"""
        self.workspace.rename(self.workspace.with_name("moved"))
        records = (self.recipes / "ImagePacks2.tsv").read_text("utf8")
        self.assertIn('[["source.NPK",[2,1]]]', records)
        self.assertNotIn("picked-body", records)
        self.assertNotIn("pvp_90cn", records)
        self.install(self.output, {packs.TRACKED: b"preserved"})
        packs.rebuild(self.client, self.output)
        for root, files in ((self.client, self.originals),
                            (self.output, {**self.expected, packs.TRACKED: b"preserved"})):
            self.assertEqual({p.relative_to(root).as_posix(): p.read_bytes()
                              for p in root.rglob("*") if p.is_file()}, files)
        with self.assertRaises(FileExistsError):
            packs.rebuild(self.client, self.output)

    def test_modified_source(self):
        """即便只改动了未选正文，也必须拒绝包摘要不符的来源。"""
        source = self.client / "ImagePacks2/source.NPK"
        source.write_bytes(source.read_bytes().replace(b"unused", b"broken"))
        with self.assertRaisesRegex(ValueError, "SHA-256"):
            packs.rebuild(self.client, self.output)
        self.assertFalse(self.output.exists())

    def test_wrong_recipe(self):
        """拒绝输出越界、大小写重名、缺少来源、负索引和被调换的条目。"""
        recipe = self.recipes / "ImagePacks2.tsv"
        valid = recipe.read_text("utf-8")
        for old, new in (("new.npk", "../escape.npk"), ("old.npk", "NEW.NPK"),
                         ("source.NPK", "unknown.npk"), ("[1]", "[-1]"),
                         ("[1]", "[0]"), ("new.npk", "pvp_90cn.npk")):
            with self.subTest(new=new):
                recipe.write_text(valid.replace(old, new), encoding="utf-8")
                with self.assertRaises(ValueError):
                    packs.rebuild(self.client, self.output)
                self.assertFalse((self.output / "ImagePacks2/new.npk").exists())
        with self.assertRaises(ValueError):
            packs.rebuild(self.client, self.client / "out")

    def test_substituted_body(self):
        """目录扫描与选择之间若更改来源，按所选条目的原始摘要拦截。"""
        folder = self.client / "SoundPacks"
        source = folder / "right.npk"
        snapshot = packs._sources()["SoundPacks/right.npk"]
        index = packs.npk_selection.source_index(source, KEY, snapshot)
        source.write_bytes(source.read_bytes()[:-1] + b"!")
        with self.assertRaisesRegex(ValueError, "正文"):
            packs.npk_selection.assemble(folder, KEY, {source.name: index}, [[source.name, [0]]])

    def test_unknown_tail(self):
        """其他包即使使用相似的站点标记也不能绕过严格目录校验。"""
        source = self.client / "SoundPacks/right.npk"
        raw = source.read_bytes() + b"bbs.exrpg.com\0"
        source.write_bytes(raw)
        snapshot = {"bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}
        with self.assertRaisesRegex(ValueError, "unsupported trailing"):
            packs.npk_selection.source_index(source, KEY, snapshot)

    def test_unknown_asset(self):
        """遇到本地改过的素材应停止采集，不生成部分清单。"""
        self.install(self.workspace, {"SoundPacks/unknown.npk": archive([("sound/x.wav", b"x")], 2)})
        new = self.recipes.with_name("new-recipes")
        with self.assertRaisesRegex(ValueError, "无匹配条目"):
            packs.capture(self.client, self.workspace, new)
        self.assertFalse(new.exists())


class RecordedPlans(unittest.TestCase):
    """完整性测试读取仓库内配方，无需实际客户端。"""

    def test_all_sources(self):
        """核对两个目录均有目标，每个来源均登记在原始快照，且所有序号均非负。"""
        sources = packs._sources()
        for folder in packs.FOLDERS:
            records = packs._read_plan(folder, sources)
            self.assertTrue(records)
            for digest, sections in records.values():
                for name, indices in sections:
                    self.assertIn(f"{folder}/{name}", sources)
                    self.assertTrue(all(type(i) is int and i >= 0 for i in indices))


if __name__ == "__main__":
    unittest.main()
