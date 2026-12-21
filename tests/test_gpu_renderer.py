"""显式执行实际硬件测试。运行前先构建 dnf-client，设置 DNF_TEST_GPU=1。"""
import json
from itertools import groupby
import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from test_ui_runtime import CLIENT, ROOT, png


@unittest.skipUnless(sys.platform == "win32", "只验证 Windows 默认策略")
class WindowsRenderer(unittest.TestCase):
    """轻载时默认从软件开始，重载后才允许接管。"""

    def test_default_software(self):
        """无环境配置和显式 auto 都应直接提交软件帧。"""
        env = os.environ.copy()
        for key in ("DNF_RENDERER", "DNF_DISABLE_DRAW_CACHE", "DNF_VERIFY_DRAW_CACHE",
                    "DNF_VERIFY_PRESENT_DAMAGE", "DNF_DRAW_PROFILE", "DNF_FRAME_PROFILE_PNG"):
            env.pop(key, None)
        with tempfile.TemporaryDirectory() as folder:
            for mode in (None, "auto"):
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

    @unittest.skipUnless(sys.platform == "win32", "Windows 自动选择与原生 DX11")
    def test_windows_battle(self):
        """对照诺斯玛尔首房命中，检查硬件降级、真实后缓冲与重载切换后恢复的像素。"""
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
                            "DNF_VERIFY_PRESENT_DAMAGE", "DNF_VERIFY_DX11_PRESENT",
                            "DNF_TEST_AUTO_BACKEND", "DNF_VERIFY_GPU_PROBE"):
                    env.pop(key, None)
                if case.startswith("adaptive"):
                    env["DNF_VERIFY_GPU_PROBE"] = "1"
                if case == "adaptive_vignette":
                    env["DNF_TEST_AUTO_BACKEND"] = self.backend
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
                if not case.startswith("adaptive"):
                    self.assertEqual(len(frames), count)
                    self.assertTrue(all(("gpu" in f) == (mode != "software") for f in frames))
                return path.with_suffix(".png").read_bytes(), frames, log

            expected, _, _ = run("thief", "software", 23)
            chosen, _, _ = run("thief", self.backend, 23)
            self.assertTrue(chosen == expected, "硬件战斗画面与软件不一致")
            forced, _, log = run("thief", "gpu", 23)
            self.assertTrue(forced == expected, log)
            self.assertRegex(log.lower(), r"renderer=(dx12|dx11|vulkan) ")
            still, _, _ = run("thief", "software", 1)
            for case in ("adaptive", "adaptive_vignette"):
                with self.subTest(case=case):
                    restored, frames, log = run(case, "auto", 80000)
                    self.assertEqual(log.count("adaptive=init "), 1, log)
                    self.assertEqual(log.count("adaptive=measured "), 1, log)
                    self.assertEqual(log.count("adaptive=verified"), 1, log)
                    self.assertNotIn("硬件离屏合成失败", log)
                    self.assertGreaterEqual(frames[-1]["elapsed_wall_ns"], 8_000_000_000)
                    # 设备速度因机器而异，允许两轮都留在软件，或复用已预热的设备。
                    runs = [gpu for gpu, _ in groupby("gpu" in f for f in frames)]
                    self.assertIn(runs, ([False], [False, True, False],
                                         [False, True, False, True, False]), log)
                    self.assertEqual(log.count("adaptive=parked "), runs.count(True), log)
                    if runs.count(True) < 2:
                        self.assertIn("adaptive=software_cached ", log)
                    for previous, current in zip(frames, frames[1:]):
                        if ("gpu" in previous) != ("gpu" in current):
                            self.assertEqual(current["draw_cache"][1], 640 * 480)
                            self.assertEqual(current["present_damage"], [1, 640 * 480])
                    self.assertTrue(restored == still, "切回软件时未完整重绘")

    def test_window(self):
        """隐藏窗口实际提交连续帧，最后一帧从显存读回并核对全部逻辑像素。"""
        with tempfile.TemporaryDirectory() as folder:
            images = []
            parallel = sys.platform == "win32" and self.backend == "vulkan"
            modes = [("software", False), (self.backend, False)]
            if sys.platform == "darwin":
                modes.append(("auto", False))
            if parallel:
                modes.append((self.backend, True))
            for mode, sync in modes:
                path = Path(folder) / (mode + ("-sync" if sync else "") + ".png")
                profile = path.with_suffix(".json")
                env = dict(self.env, DNF_RENDERER=mode, DNF_FRAME_PROFILE=str(profile),
                           DNF_FRAME_PROFILE_FRAMES="5", DNF_FRAME_PROFILE_PNG=str(path))
                if sync:
                    env["DNF_VK_SYNC"] = "1"
                result = subprocess.run([str(CLIENT), "--window-smoke", "--ui",
                                         "ui/simpleid/simpleidmylimitpopup.ui"],
                                        cwd=ROOT, env=env, capture_output=True, timeout=60)
                log = result.stderr.decode("utf-8", errors="replace")
                self.assertEqual(result.returncode, 0, log)
                expected = "metal" if mode == "auto" else mode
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
                if mode != "software":
                    self.assertEqual([f["gpu"]["overlap"] for f in frames],
                                     [False, True, True, True, False]
                                     if parallel and not sync else [False] * 5)
                    for f in frames:
                        self.assertGreater(f["gpu"]["swap_ns"], 0)
                        self.assertEqual(f["frame_work_ns"], f["update_ns"] + f["render_ns"]
                                         + f["previous_wait_ns"] + f["present_ns"])
                images.append(png(path))
            self.assertTrue(all(image == images[0] for image in images), "窗口画布逐像素对照失败")


if __name__ == "__main__":
    unittest.main(verbosity=2)
