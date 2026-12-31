"""独立 Windows 安装包的资源暂存及静默安装核对，不依赖本机 ISCC。"""
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import package_windows as win
import package_desktop as desktop


class WindowsStaging(unittest.TestCase):
    """在临时目录模拟编译和解包，保留真实的文件清单与摘要比较。"""

    def setUp(self):
        """准备带空格的路径及与暂存内容不同的开发目录。"""
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name) / "临时 工程"
        self.output = self.root / "release"
        self.output.mkdir(parents=True)
        (self.output / win.SERVER).write_bytes(b"server")
        self.resources = {"ImagePacks2/live.npk": b"current", "ui-font.json": b'{"faces":[]}'}
        self.write(self.root / "dnf-client", {
            "ImagePacks2/stale.npk": b"unused", "native/wide-left.npk": b"embedded",
            "ui-font.json": b'{"faces":[{"source_path":"private"}]}',
        })

    @staticmethod
    def write(root, files):
        """按相对路径展开模拟资源文件。"""
        for name, data in files.items():
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)

    def stage(self, dest, windows):
        """模拟桌面脚本筛掉过期包并清理字体路径后的结果。"""
        self.assertTrue(windows)
        self.write(dest, self.resources)

    def install(self, command, *, cwd, check, timeout):
        """验证静默安装参数，并将模拟的安装内容写入客户端目录。"""
        self.assertEqual(command[0], self.output / win.INSTALLER)
        self.assertIn("/VERYSILENT", command)
        self.assertIn("/VERIFYPACKAGE=1", command)
        self.assertTrue(check)
        self.assertFalse((cwd / "dnf-client").exists())
        app = Path(command[-1].removeprefix("/DIR="))
        self.assertEqual(app.parent, cwd)
        self.write(app, {"LICENSE": b"license", "dnf-client.exe": b"client"})
        self.write(app / "dnf-client", self.installed)

    def test_build(self):
        """ISCC 只接收本次暂存目录，保留音乐与转职视频不压缩的规则。"""
        script = (win.ROOT / "tools/windows/client.iss").read_text("utf8")
        self.assertNotIn(r"..\..\dnf-client", script)
        self.assertIn(r'Source: "{#AssetDir}\*"; DestDir: "{app}\dnf-client"; '
                      'Excludes: "*.ogg,*.avi"; Flags: ignoreversion recursesubdirs', script)
        for pattern in (r"Music\*.ogg", r"Video\ClassChange*.avi"):
            self.assertRegex(next(line for line in script.splitlines() if pattern in line),
                             r"nocompression$")
        self.write(self.root / "target" / win.TARGET / "release", {win.SERVER: b"built"})
        with patch.object(win, "ROOT", self.root), \
             patch.object(desktop, "stage_resources", side_effect=self.stage) as stage, \
             patch.object(win.subprocess, "run") as run:
            assets = win.build(self.output, Path("ISCC.exe"))
        stage.assert_called_once_with(self.output.resolve() / "dnf-client", True)
        self.assertIn(f"/DAssetDir={assets}", run.call_args.args[0])
        self.assertEqual((self.output / win.SERVER).read_bytes(), b"built")

    def test_installed_images(self):
        """静默安装遗漏图包、携带旧包或正文变化时，必须在启动前报告差异。"""
        assets = self.output / "dnf-client"
        self.stage(assets, True)
        with patch.object(win, "ROOT", self.root), \
             patch.object(win.subprocess, "run", side_effect=self.install), \
             patch.object(win, "verify_session") as session:
            for case, images in (("缺包", {}), ("多包", {"live": b"current", "stale": b"stale"}),
                                 ("改包", {"live": b"changed"})):
                with self.subTest(case=case):
                    self.installed = {"ui-font.json": self.resources["ui-font.json"]}
                    self.installed.update({f"ImagePacks2/{name}.npk": data
                                           for name, data in images.items()})
                    with self.assertRaisesRegex(RuntimeError, r"\.npk"):
                        win.verify(self.output, assets=assets)
            session.assert_not_called()
            self.installed = self.resources
            win.verify(self.output, assets=assets)
            session.assert_called_once()

    def test_verify_only(self):
        """独立验证用新临时目录生成期望内容，忽略发布目录内的旧资源。"""
        self.write(self.output / "dnf-client", {"ImagePacks2/stale.npk": b"unused"})
        self.installed = self.resources
        with patch.object(sys, "argv", ["package_windows.py", "--verify-only"]), \
             patch.object(win, "OUTPUT", self.output), \
             patch.object(desktop, "stage_resources", side_effect=self.stage) as stage, \
             patch.object(win.subprocess, "run", side_effect=self.install), \
             patch.object(win, "verify_session") as session:
            win.main()
        stage.assert_called_once()
        session.assert_called_once()
        self.assertFalse(stage.call_args.args[0].exists())
        self.assertTrue((self.output / "dnf-client/ImagePacks2/stale.npk").is_file())


if __name__ == "__main__":
    unittest.main()
