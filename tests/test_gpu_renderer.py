"""显式执行实际硬件测试。运行前先构建 dnf-client，设置 DNF_TEST_GPU=1。"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from test_ui_runtime import CLIENT, ROOT, png


@unittest.skipUnless(sys.platform == "win32", "只验证 Windows 默认策略")
class WindowsRenderer(unittest.TestCase):
    """自动模式不能依赖 GPU 初始化失败或绘制诊断开关才选择软件画布。"""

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
        """默认选择平台首选后端，Windows 还可单独指定 Vulkan。"""
        default = {"win32": "dx12", "darwin": "metal"}.get(sys.platform, "vulkan")
        self.backend = os.environ.get("DNF_RENDERER", default)
        self.assertIn(self.backend, ("dx12", "metal", "vulkan"))
        self.env = dict(os.environ, DNF_RENDERER=self.backend)
        self.env.pop("DNF_DISABLE_DRAW_CACHE", None)
        self.env.pop("DNF_VK_SYNC", None)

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

    def test_window(self):
        """隐藏窗口实际提交连续帧，最后一帧从显存读回并核对全部逻辑像素。"""
        with tempfile.TemporaryDirectory() as folder:
            images = []
            parallel = sys.platform == "win32" and self.backend == "vulkan"
            modes = [("software", False), (self.backend, False)]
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
                self.assertIn("renderer=" + mode, log.lower())
                report = json.loads(profile.read_bytes())
                self.assertEqual(report["presented_frames"], 5)
                self.assertTrue(report["completed"])
                self.assertEqual(report["frames"][-1]["draw_cache"][1], 0)
                frames = report["frames"]
                self.assertEqual(len(frames), 5)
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
