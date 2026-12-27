"""显式执行实际硬件测试。运行前先构建 dnf-client，设置 DNF_TEST_GPU=1。"""
import json
import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from test_ui_runtime import CLIENT, ROOT, png
from viewport import check_frame


@unittest.skipUnless(sys.platform == "win32", "只验证 Windows 默认策略")
class WindowsRenderer(unittest.TestCase):
    """普通启动固定使用软件绘制。"""

    def test_default_software(self):
        """未传 --gpu 时，遗留的环境变量也不能激活硬件。"""
        env = os.environ.copy()
        for key in ("DNF_RENDERER", "DNF_DISABLE_DRAW_CACHE", "DNF_VERIFY_DRAW_CACHE",
                    "DNF_VERIFY_PRESENT_DAMAGE", "DNF_DRAW_PROFILE", "DNF_FRAME_PROFILE_PNG"):
            env.pop(key, None)
        with tempfile.TemporaryDirectory() as folder:
            for mode in (None, "auto", "dx12"):
                with self.subTest(mode=mode):
                    if mode:
                        env["DNF_RENDERER"] = mode
                    path = Path(folder) / f"{mode}.json"
                    env.update(DNF_FRAME_PROFILE=str(path), DNF_FRAME_PROFILE_FRAMES="5")
                    result = subprocess.run([str(CLIENT), "--window-smoke", "--ui",
                                             "ui/simpleid/simpleidmylimitpopup.ui"],
                                            env=env, cwd=ROOT, capture_output=True, timeout=60)
                    log = result.stderr.decode("utf-8", errors="replace")
                    self.assertEqual(result.returncode, 0, log)
                    self.assertEqual([s for s in log.splitlines() if s.startswith("renderer=")],
                                     ["renderer=software"])
                    self.assertEqual(json.loads(path.read_bytes())["presented_frames"], 5)


@unittest.skipUnless(os.environ.get("DNF_TEST_GPU") == "1", "需要本机硬件 GPU")
class GpuRenderer(unittest.TestCase):
    """强制指定硬件后端，软件回退不得算作通过。"""

    def setUp(self):
        """默认选择平台首选后端，Windows 还可单独指定 DX11 或 Vulkan。"""
        default = {"win32": "dx12", "darwin": "metal"}.get(sys.platform, "vulkan")
        self.backend = os.environ.get("DNF_RENDERER", default)
        self.assertIn(self.backend, ("dx12", "dx11", "metal", "vulkan"))
        self.env = dict(os.environ, DNF_RENDERER=self.backend)
        for key in ("DNF_DISABLE_DRAW_CACHE", "DNF_VERIFY_DRAW_CACHE",
                    "DNF_VERIFY_PRESENT_DAMAGE", "DNF_DRAW_PROFILE", "DNF_VK_SYNC"):
            self.env.pop(key, None)

    @unittest.skipUnless(sys.platform == "darwin", "macOS 入口页面使用 Metal")
    def test_entry_sync(self):
        """默认设置下五个入口页面都走共享纹理，账号启用垂直同步时选角页恢复交换链。"""
        from benchmark_macos_entry import run
        with tempfile.TemporaryDirectory() as folder:
            report = run(CLIENT, Path(folder) / "entry", frames=1, visible=False)
            for page in ("login", "register", "channel", "select", "create"):
                self.assertEqual(report[page]["vsync"], 0, page)
            self.assertEqual(report["select-vsync"]["vsync"], 1)
            self.assertEqual(report["select-background"]["vsync"], 1)

    def test_shader_and_effects(self):
        """同帧核对混色、局部刷新、左右朝向、技能生命周期、过场和多目标打击。"""
        names = ["gpu_pixels", "swordman_render_ghost_fields", "swordman_render_ashen_fork",
                 "berserker_render_hellbenter", "berserker_render_blood",
                 "elemental_hit_layers", "skill_cutscene_hundred"]
        result = subprocess.run(
            ["cargo", "test", "--locked", "-p", "dnf-client", "--lib", "--",
             "--include-ignored", "--test-threads=1", "--nocapture", *names],
            cwd=ROOT, env=self.env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            timeout=1200)
        output = result.stdout.decode("utf-8", errors="replace")
        self.assertEqual(result.returncode, 0, output[-6000:])
        self.assertIn(f"{len(names)} passed", output)
        self.assertIn("backend: " + self.backend.capitalize(), output)

    @unittest.skipUnless(sys.platform == "win32", "Windows 固定绘制后端")
    def test_windows_battle(self):
        """核对诺斯玛尔首房和黑暗玄廊，确保负载变化时每一帧都使用指定的后端。"""
        build = subprocess.check_output(
            ["cargo", "test", "--locked", "-p", "dnf-client", "--lib",
             "--no-run", "--message-format=json"], cwd=ROOT, timeout=1200)
        exe = next(row["executable"] for row in map(json.loads, build.splitlines())
                   if row.get("executable"))
        with tempfile.TemporaryDirectory() as directory:
            def run(case, mode, count):
                """只驱动独立测试进程的隐藏窗口，保留成功提交的真实时序。"""
                path = Path(directory) / f"{case}-{mode}-{count}.json"
                env = dict(self.env, DNF_RENDERER=mode, DNF_RENDER_BENCHMARK=case,
                           DNF_FRAME_PROFILE=str(path), DNF_FRAME_PROFILE_FRAMES=str(count),
                           DNF_FRAME_PROFILE_PNG=str(path.with_suffix(".png")))
                for key in ("DNF_TEST_GPU", "DNF_DRAW_PROFILE", "DNF_VERIFY_DRAW_CACHE",
                            "DNF_VERIFY_PRESENT_DAMAGE", "DNF_VERIFY_DX11_PRESENT"):
                    env.pop(key, None)
                if mode == "dx11":
                    env["DNF_VERIFY_DX11_PRESENT"] = "1"
                result = subprocess.run([exe, "render_workload", "--ignored", "--nocapture"],
                                        cwd=ROOT, env=env, stdout=subprocess.PIPE,
                                        stderr=subprocess.STDOUT, timeout=120)
                log = result.stdout.decode("utf8", errors="replace")
                self.assertEqual(result.returncode, 0, log[-1500:])
                self.assertNotIn("GPU 绘制失败", log)
                self.assertNotIn("the underlying handle is not available", log)
                frames = json.loads(path.read_bytes())["frames"]
                self.assertTrue(frames)
                if not case.startswith("alternating"):
                    self.assertEqual(len(frames), count)
                self.assertEqual(log.count("renderer="), 1, log)
                hardware = mode not in ("software", "auto")
                self.assertTrue(all(("gpu" in f) == hardware for f in frames), log)
                return path.with_suffix(".png").read_bytes(), frames, log

            expected, _, _ = run("thief", "software", 23)
            chosen, _, _ = run("thief", self.backend, 23)
            self.assertTrue(chosen == expected, "硬件战斗画面与软件不一致")
            forced, _, log = run("thief", "gpu", 23)
            self.assertTrue(forced == expected, log)
            self.assertRegex(log.lower(), r"renderer=(dx12|dx11|vulkan) ")
            still, _, _ = run("expeller", "software", 1)
            for mode in ("auto", self.backend):
                with self.subTest(mode=mode):
                    final, frames, log = run("alternating_expeller", mode, 80000)
                    self.assertGreaterEqual(frames[-1]["elapsed_wall_ns"], 8_000_000_000, log)
                    self.assertTrue(final == still, "黑暗玄廊静止末帧与软件对照不一致")

    @unittest.skipUnless(sys.platform in ("win32", "darwin"), "Windows 和 macOS 启动器")
    def test_launcher(self):
        """用独立启动副本核对平台默认值、手动软件模式和 --gpu 的优先级。"""
        cases = [(None, []), (None, ["--gpu"])]
        if sys.platform == "darwin":
            cases.extend([("software", []), ("software", ["--gpu"])])
        for mode, options in cases:
            env = self.env.copy()
            if mode is None:
                env.pop("DNF_RENDERER", None)
            else:
                env["DNF_RENDERER"] = mode
            with self.subTest(mode=mode, options=options):
                result = subprocess.run(
                    [sys.executable, "-X", "utf8", "tools/start_dnf.py", "--client-only",
                     *options, "--window-smoke", "--", "--ui", "ui/simpleid/simpleidmylimitpopup.ui"],
                    cwd=ROOT, env=env, capture_output=True, timeout=60)
                log = result.stderr.decode("utf8", errors="replace")
                self.assertEqual(result.returncode, 0, log)
                self.assertEqual(log.count("renderer="), 1, log)
                if sys.platform == "darwin":
                    expected = "software" if mode == "software" and not options else "Metal"
                    self.assertIn("renderer=" + expected, log)
                elif options:
                    self.assertRegex(log.lower(), r"renderer=(dx12|dx11|vulkan) ")
                else:
                    self.assertIn("renderer=software", log)

    def test_window(self):
        """隐藏窗口实际提交连续帧，最后一帧从显存读回并核对全部逻辑像素。"""
        with tempfile.TemporaryDirectory() as folder:
            images = []
            parallel = sys.platform == "win32" and self.backend == "vulkan"
            modes = [("software", False), (self.backend, False)]
            if sys.platform == "darwin":
                modes.extend([("default", False), ("auto", False)])
            if parallel:
                modes.append((self.backend, True))
            for mode, sync in modes:
                path = Path(folder) / (mode + ("-sync" if sync else "") + ".png")
                profile = path.with_suffix(".json")
                env = dict(self.env, DNF_RENDERER=mode, DNF_FRAME_PROFILE=str(profile),
                           DNF_FRAME_PROFILE_FRAMES="5", DNF_FRAME_PROFILE_PNG=str(path))
                if sync:
                    env["DNF_VK_SYNC"] = "1"
                if mode == "default":
                    env.pop("DNF_RENDERER")
                expected = "metal" if mode in ("default", "auto") else mode
                options = ["--gpu"] if mode == self.backend else []
                result = subprocess.run([str(CLIENT), *options, "--window-smoke", "--ui",
                                         "ui/simpleid/simpleidmylimitpopup.ui"],
                                        cwd=ROOT, env=env, capture_output=True, timeout=60)
                log = result.stderr.decode("utf-8", errors="replace")
                self.assertEqual(result.returncode, 0, log)
                self.assertIn("renderer=" + expected, log.lower(), log)
                if sys.platform == "darwin":
                    geometry = re.search(r"macOS canvas=(\d+)x(\d+) surface=(\d+)x(\d+) scale=([\d.]+)", log)
                    self.assertIsNotNone(geometry, log)
                    w, h, width, height, scale = map(float, geometry.groups())
                    self.assertEqual((width, height), (round(w * scale), round(h * scale)), log)
                report = json.loads(profile.read_bytes())
                self.assertEqual(report["presented_frames"], 5)
                self.assertTrue(report["completed"])
                self.assertEqual(report["frames"][-1]["draw_cache"][1], 0)
                frames = report["frames"]
                self.assertEqual(len(frames), 5)
                if sys.platform == "darwin":
                    self.assertTrue(all(f["surface"] == [width, height] for f in frames), log)
                    if expected == "metal":
                        self.assertIn("macOS smoke surface=CAMetalLayer", log)
                        self.assertTrue(all(f["gpu"]["vsync"] for f in frames), log)
                self.assertEqual(report["elapsed_wall_ns"], frames[-1]["elapsed_wall_ns"])
                self.assertTrue(all(a["elapsed_wall_ns"] < b["elapsed_wall_ns"]
                                    for a, b in zip(frames, frames[1:])))
                if expected != "software":
                    self.assertEqual([f["gpu"]["overlap"] for f in frames],
                                     [False, True, True, True, False]
                                     if parallel and not sync else [False] * 5)
                    for f in frames:
                        self.assertGreater(f["gpu"]["swap_ns"], 0)
                        self.assertEqual(f["frame_work_ns"], f["update_ns"] + f["render_ns"]
                                         + f["previous_wait_ns"] + f["present_ns"])
                check_frame(path)
                images.append(png(path))
            self.assertTrue(all(image == images[0] for image in images), "窗口画布逐像素对照失败")


if __name__ == "__main__":
    unittest.main(verbosity=2)
