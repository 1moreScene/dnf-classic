"""验证换机配置、固定参考版本以及原始和维护后来源的明确区分。"""
from __future__ import annotations

import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import configure_sources
import npk_source_state
import version_manifest


class DevelopmentSourcesTests(unittest.TestCase):
    """确保换机只需重新指定安装目录，不读取旧机器路径或放宽版本校验。"""

    def test_configure_relative_references_and_environment_override(self):
        """在独立目录生成本机配置，环境变量可以替换失效的旧安装路径。"""
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            client = root / "本机客户端"
            client.mkdir()
            (client / "Script.pvf").write_bytes(b"PVF")
            (client / "ImagePacks2").mkdir()
            reference = root / "references/Citris60-Server"
            for relative in version_manifest.SERVER_REFERENCES:
                path = reference / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b"reference")
            with patch.object(configure_sources, "ROOT", root), patch.object(version_manifest, "ROOT", root), patch.dict(os.environ, {}, clear=True):
                configure_sources.configure(client)
                self.assertEqual(version_manifest.load_sources(), dict(client=client.resolve(), server=reference.resolve()))
                alternate = root / "新安装目录"
                alternate.mkdir()
                with patch.dict(os.environ, CITRIS_CLIENT=str(alternate)):
                    self.assertEqual(version_manifest.load_sources()["client"], alternate.resolve())
                (root / "config/sources.local.json").unlink()
                with patch.dict(os.environ, CITRIS_CLIENT=str(client)):
                    self.assertEqual(version_manifest.load_sources()["server"], reference.resolve())
                with self.assertRaises(ValueError):
                    version_manifest.load_sources()

    def test_vendored_server_references_match_immutable_manifest(self):
        """仓库内参考文件逐字节匹配已有快照，不以摘录替代原有证据。"""
        manifest = json.loads(version_manifest.DEFAULT_MANIFEST.read_text(encoding="utf-8"))
        rows = [r for r in manifest["files"] if r["source"] == "server"]
        self.assertEqual({r["path"] for r in rows}, set(version_manifest.SERVER_REFERENCES))
        for record in rows:
            path = ROOT / "references/Citris60-Server" / record["path"]
            self.assertEqual(path.stat().st_size, record["bytes"])
            self.assertEqual(version_manifest.sha256(path), record["sha256"])

    def test_installed_original_maintained_and_unknown_versions(self):
        """两种明确记录的安装版本分别保留正确诊断，未知改动必须失败且不改来源。"""
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            relative = "ImagePacks2/sample.NPK"
            path = root / relative
            path.parent.mkdir()
            path.write_bytes(b"original")
            original = dict(bytes=path.stat().st_size, sha256=version_manifest.sha256(path))
            path.write_bytes(b"maintained")
            maintained = dict(bytes=path.stat().st_size, sha256=version_manifest.sha256(path))
            diagnostic = dict(npk=relative, path="original.img", error="original diagnostic")
            history = root / "docs/resources/npk-img-scan.json"
            history.parent.mkdir(parents=True)
            history.write_text(json.dumps(dict(img_errors=[diagnostic])), encoding="utf-8")
            state = dict(originals={relative: original}, current={relative: maintained}, diagnostics=[], changes=[dict(recorded=True)])
            with patch.object(npk_source_state, "ROOT", root), patch.object(npk_source_state, "source_state", return_value=state):
                self.assertEqual(npk_source_state.installed_source_state(root)["profile"], "maintained")
                path.write_bytes(b"original")
                actual = npk_source_state.installed_source_state(root)
                self.assertEqual(actual["profile"], "original")
                self.assertEqual(actual["changes"], [])
                self.assertEqual(actual["diagnostics"], [dict(diagnostic, stage="img")])
                path.write_bytes(b"unknown")
                with self.assertRaises(ValueError):
                    npk_source_state.installed_source_state(root)
                self.assertEqual(path.read_bytes(), b"unknown")


if __name__ == "__main__":
    unittest.main()
