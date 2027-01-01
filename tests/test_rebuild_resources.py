"""检查资源总表、清单重算、缺项范围与合并写入的保护。"""
from __future__ import annotations

from collections import Counter
import csv
import hashlib
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import rebuild_manifests as manifests
import rebuild_resources as build
import resource_inventory as resources
from reference_pvf import fixture
from verify_client_resources import verify


def asset(data: bytes) -> resources.Asset:
    """为单个临时文件建立验收记录。"""
    return resources.Asset("files", len(data), hashlib.sha256(data).hexdigest())


class ResourceRebuild(unittest.TestCase):
    """小型临时目录覆盖新电脑重建、失败恢复和重复运行。"""

    def setUp(self):
        """创建本用例独立的输入、暂存与目标目录。"""
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.source = self.root / "Citris-60"
        self.stage = self.root / "临时目录"
        self.output = self.root / "现有目录"
        for path in (self.source, self.stage, self.output):
            path.mkdir()

    def test_baseline(self):
        """逐种来源核对独立基线，不能从仓库带入字体、账号或二次生成的本机清单。"""
        rows = resources.inventory()
        self.assertEqual(Counter(row.producer for row in rows.values()),
                         dict(git=39, manifest=334, packs=1323, files=143, regression=1, pvf=2, font=2))
        self.assertFalse(rows.keys() & resources.LOCAL)
        self.assertEqual({p for p, row in rows.items() if row.producer == "manifest"},
                         set(json.loads(manifests.PLAN.read_bytes())))
        build.copy_tracked(self.stage, rows)
        self.assertEqual(len([f for f in self.stage.rglob("*") if f.is_file()]), 39)
        self.assertEqual(rows[resources.WARROOM_CAPTIONS].producer, 'git')
        self.assertEqual(rows[resources.DIALOG_PROFILE].producer, 'manifest')
        self.assertEqual(rows[resources.DIALOG_FONT].producer, 'font')
        captions = self.stage / resources.WARROOM_CAPTIONS
        self.assertTrue(captions.read_text('utf-8').strip())
        self.assertEqual(resources.fingerprint(resources.WARROOM_CAPTIONS, captions),
                         rows[resources.WARROOM_CAPTIONS][1:])
        self.assertFalse((self.stage / "Fonts").exists())
        self.assertNotIn(b"source_path", manifests.PLAN.read_bytes())

    def test_recipe_digests(self):
        """重建配方和总表必须逐文件匹配，单独换包、漏登记或仅替换摘要都应被发现。"""
        rows = resources.inventory()
        packs = {}
        for directory in ("ImagePacks2", "SoundPacks"):
            with (resources.BASE / "packs" / f"{directory}.tsv").open(encoding="utf-8", newline="") as stream:
                for row in csv.DictReader(stream, delimiter="\t"):
                    name = f"{directory}/{row['output']}"
                    self.assertNotIn(name, packs)
                    packs[name] = row["sha256"]
        self.assertEqual(packs, {name: row.digest for name, row in rows.items() if row.producer == "packs"})
        with (resources.BASE / "files/files.tsv").open(encoding="utf-8", newline="") as stream:
            files = {row["path"]: row["sha256"] for row in csv.DictReader(stream, delimiter="\t")}
        self.assertEqual(files, {name: row.digest for name, row in rows.items() if row.producer == "files"})

    def test_inventory_paths(self):
        """拒绝相对越界、驱动器路径、大小写冲突和冒充 Git 资源的字体。"""
        table = self.root / "bad.tsv"
        text = resources.TABLE.read_text("utf-8")
        for name, producer in (("../a", "files"), ("D:/a", "files"), ("script.pvf", "pvf"),
                               ("Fonts/anything.ttf", "git"), ("DNF.cfg", "manifest")):
            with self.subTest(name=name), self.assertRaises(ValueError):
                table.write_text(text + f"{name}\t{producer}\t1\t{'a' * 64}\n", encoding="utf-8")
                resources.inventory(table)

    def test_frozen_scripts(self):
        """同一路径的原始、宽屏修订与频道归档分开取值，字典和不同列序均可还原。"""
        (self.source / "Script.pvf").write_bytes(fixture([("a.map", b"original")], citris=True))
        (self.stage / "Script.pvf").write_bytes(fixture([("a.map", b"wide")], citris=True))
        (self.stage / "ChannelScript.pvf").write_bytes(b"channel")
        scripts = manifests.Scripts(self.source, self.stage)
        ordinary = {"a.map": asset(b"original").digest, "ChannelScript.pvf": asset(b"channel").digest}
        revised = [dict(size=4, sha256=asset(b"wide").digest, path="a.map")]
        for entries, changed in ((ordinary, []), (revised, ["a.map"])):
            spec = scripts.capture(entries)
            self.assertEqual(spec["wide"], changed)
            self.assertEqual(json.dumps(scripts.materialize(spec)), json.dumps(entries))
        with self.assertRaises(ValueError):
            scripts.capture({"a.map": "0" * 64})

    def test_warroom_transfer(self):
        """只构造三份战场文字资源，桌面和移动端都检查编码、字体路径、摘要和缺失状态。"""
        captions = self.stage / resources.WARROOM_CAPTIONS
        profile = self.stage / resources.DIALOG_PROFILE
        font = self.stage / resources.DIALOG_FONT
        captions.parent.mkdir()
        font.parent.mkdir()

        def errors(windows=False, missing=frozenset()):
            """小目录没有游戏代码和图包，单独取出资源校验器给出的战场文件错误。"""
            with patch('client_images.sources', return_value=[]), \
                 patch('verify_client_resources.baseline', return_value=[]), \
                 self.assertRaises(ValueError) as result:
                verify(self.stage, windows=windows, missing_fonts=missing)
            return [line for line in str(result.exception).splitlines()
                    if any(p.name in line for p in (captions, profile, font))]

        self.assertCountEqual(errors(), [f'缺少 {resources.DIALOG_PROFILE}',
                                         f'缺少 {resources.WARROOM_CAPTIONS}'])
        captions.write_bytes(b'\xff')
        config = json.loads(manifests.PLAN.read_bytes())[resources.DIALOG_PROFILE]
        config.update(path='Fonts/other.otf', sha256=asset(b'font').digest)
        profile.write_text(json.dumps(config), encoding='utf-8')
        self.assertTrue(any('UTF-8' in line for line in errors()))
        self.assertTrue(any('未正确登记' in line for line in errors()))
        captions.write_bytes((resources.ROOT / 'dnf-client' / resources.WARROOM_CAPTIONS).read_bytes())
        config['path'] = resources.DIALOG_FONT
        for field in ('family', 'height', 'face_index'):
            with self.subTest(missing=field):
                damaged = dict(config)
                del damaged[field]
                profile.write_text(json.dumps(damaged), encoding='utf-8')
                self.assertTrue(any('未正确登记' in line for line in errors()))
        profile.write_text(json.dumps(config), encoding='utf-8')
        self.assertEqual(errors(), [f'{resources.DIALOG_PROFILE} 缺少 {resources.DIALOG_FONT}'])
        self.assertFalse(errors(missing={resources.DIALOG_FONT}))
        font.write_bytes(b'damaged')
        self.assertEqual(errors(missing={resources.DIALOG_FONT}),
                         [f'{resources.DIALOG_PROFILE} 摘要不一致 {resources.DIALOG_FONT}'])
        font.write_bytes(b'font')
        for windows in (False, True):
            with self.subTest(windows=windows):
                self.assertFalse(errors(windows))

    def test_missing_fonts(self):
        """只有两份外部字体能列作缺项。即使指定缺项也不放行损坏或多余的文件。"""
        missing = set(resources.FONT_NAMES)
        rows = {"ok": asset(b"ok"), **dict.fromkeys(missing, asset(b"font"))}
        (self.stage / "ok").write_bytes(b"ok")
        resources.verify_tree(self.stage, rows, missing)
        with self.assertRaises(ValueError):
            verify(self.stage, missing_fonts={"ok"})
        with self.assertRaises(ValueError):
            resources.verify_tree(self.stage, rows, missing | {"ok"})
        (self.stage / "ok").write_bytes(b"bad")
        with self.assertRaises(ValueError):
            resources.verify_tree(self.stage, rows, missing)
        (self.stage / "unexpected").touch()
        with self.assertRaisesRegex(ValueError, "unexpected"):
            resources.verify_tree(self.stage, rows, missing)

    def test_merge_and_conflict(self):
        """保留个人文件和已校验资源，目标已有的手工修改不能被静默覆盖。"""
        records = {"Script.pvf": asset(b"original"), "new": asset(b"new")}
        config = self.output / "DNF.cfg"
        config.write_bytes(b"settings")
        target = self.output / "Script.pvf"
        target.write_bytes(b"edited")
        with self.assertRaisesRegex(ValueError, "Script.pvf"):
            build.existing_files(self.output, records)
        self.assertEqual(target.read_bytes(), b"edited")
        target.write_bytes(b"original")
        (self.stage / "new").write_bytes(b"new")
        present = build.existing_files(self.output, records)
        build.publish(self.stage, self.output, present, set(records))
        self.assertEqual(config.read_bytes(), b"settings")
        self.assertEqual(build.existing_files(self.output, records), set(records))

    def test_exclusive_fallback(self):
        """无硬链接的文件系统遇到并发创建时不覆盖，撤销本轮已加入的资源。"""
        for name in ("a", "b"):
            (self.stage / name).write_bytes(b"new")
        (self.output / "b").write_bytes(b"existing")
        with patch.object(build.os, "link", side_effect=OSError), self.assertRaises(FileExistsError):
            build.publish(self.stage, self.output, set(), {"a", "b"})
        self.assertFalse((self.output / "a").exists())
        self.assertEqual((self.output / "b").read_bytes(), b"existing")

    def test_case_sensitive_merge(self):
        """相同内容也要核对实际目录项的大小写，避免打包后找不到文件。"""
        (self.output / "ImagePacks2").mkdir()
        (self.output / "ImagePacks2/mixed.NPK").write_bytes(b"data")
        for name in ("ImagePacks2/mixed.npk", "imagepacks2/mixed.NPK"):
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "大小写"):
                build.existing_files(self.output, {name: asset(b"data")})

    def test_concurrent_profile_change(self):
        """补齐宋体前若配置已经被改动，保留修改并撤回本轮新增字体。"""
        (self.output / "ui-font.json").write_bytes(b"edited")
        (self.stage / "ui-font.json").write_bytes(b"new")
        (self.stage / "Fonts").mkdir()
        (self.stage / "Fonts/SimSun.ttc").write_bytes(b"font")
        with self.assertRaisesRegex(ValueError, "ui-font.json"):
            build.publish(self.stage, self.output, {"ui-font.json"},
                          {"ui-font.json", "Fonts/SimSun.ttc"}, b"old")
        self.assertEqual((self.output / "ui-font.json").read_bytes(), b"edited")
        self.assertFalse((self.output / "Fonts/SimSun.ttc").exists())

    def test_old_manifest(self):
        """发布会读取旧版根级清单，不能把只验证过临时目录的结果当作合并成功。"""
        old = self.output / "old-resources.json"
        old.write_bytes(b"old")
        with self.assertRaisesRegex(ValueError, "old-resources.json"):
            build.existing_files(self.output, {"new": asset(b"new")})
        self.assertEqual(old.read_bytes(), b"old")

    def test_overlap(self):
        """禁止把原版安装目录当作目标或临时目录。"""
        for name in ("Script.pvf", "ChannelScript.pvf", "ImagePacks2", "SoundPacks"):
            (self.source / name).touch()
        for target in (self.root, self.source, self.source / "client"):
            with self.assertRaisesRegex(ValueError, "重叠"):
                build.paths(self.source, target)
        self.assertEqual(build.paths(self.root, self.output), (self.source, self.output))


if __name__ == "__main__":
    unittest.main()
