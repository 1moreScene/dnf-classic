"""使用 Python 核对实际 Windows 客户区、宽屏缩放和 DPI 变化后的逐像素输出。"""
from __future__ import annotations

import ctypes
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import unittest

from test_ui_runtime import CLIENT, ROOT, png
from viewport import HEIGHT, SIZE, WIDTH


@unittest.skipUnless(os.name == "nt", "native client pixels require Windows")
class WindowPresentationTests(unittest.TestCase):
    """将实际窗口截图与离屏源图独立比较，不把窗口存在等同于像素正确。"""

    @classmethod
    def setUpClass(cls):
        """读取静态界面的离屏基准，保持素材和 PVF 原样。"""
        if not (ROOT / "dnf-client/ui-resources.json").exists():
            raise unittest.SkipTest("run tools/ui_resources.py first")
        from windows_capture import WindowsCapture
        cls.probe = WindowsCapture()
        cls.temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.temp.cleanup)
        cls.folder = Path(cls.temp.name)
        reference = cls.folder / "source.png"
        subprocess.run([str(CLIENT), "--screenshot", str(reference)], cwd=ROOT,
                       capture_output=True, check=True, timeout=30)
        width, height, cls.rows = png(reference)
        assert (width, height) == SIZE, (width, height)

    def setUp(self):
        """启动隔离的原生测试窗口，结束时只关闭本次创建的进程。"""
        log_path = self.folder / f"{self.id().split('.')[-1]}.log"
        self.log = log_path.open("wb")
        self.addCleanup(self.log.close)
        self.process = subprocess.Popen([str(CLIENT), '--ui', 'ui/simpleid/simpleidmylimitpopup.ui'], cwd=ROOT, stdout=self.log, stderr=self.log,
                                        env=dict(os.environ, DNF_RENDERER="software"),
                                        creationflags=subprocess.CREATE_NO_WINDOW)
        self.addCleanup(self.close_client)
        self.hwnd = self.probe.wait(self.process)
        # Win32 句柄先于 winit 完成尺寸设置出现，等待首帧而非检查创建中的临时客户区。
        deadline = time.monotonic() + 5
        while b"controls drawn;" not in log_path.read_bytes():
            self.assertIsNone(self.process.poll())
            self.assertLess(time.monotonic(), deadline, "client did not render its first frame")
            time.sleep(0.02)

    def close_client(self):
        """优先请求正常关闭测试窗口，超时才终止本次进程。"""
        hwnd = self.probe.find(self.process.pid)
        if hwnd:
            self.probe.user.SendMessageW(hwnd, 0x0010, 0, 0)
        try:
            self.process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait(timeout=5)

    def expected(self, width, height, view):
        """按预期视口独立对宽屏 PNG 做最近邻采样，奇数留边多出一列或一行放右侧或底部。"""
        w, h = view
        left, top = (width - w) // 2, (height - h) // 2
        self.assertGreaterEqual(min(left, top), 0)
        background = bytes([16, 16, 16])
        columns = [x * WIDTH // w * 3 for x in range(w)]
        expanded = [background * left + b"".join(row[x:x+3] for x in columns)
                    + background * (width - w - left) for row in self.rows]
        rows = [background * width] * top
        rows.extend(expanded[y * HEIGHT // h] for y in range(h))
        rows.extend([background * width] * (height - top - h))
        return b"".join(rows)

    def assert_pixels(self, width, height, view=SIZE):
        """等待平台提交新帧，再逐字节核对客户区全部 RGB 像素。"""
        expected = self.expected(width, height, view)
        deadline = time.monotonic() + 5
        actual = None
        while time.monotonic() < deadline:
            self.assertIsNone(self.process.poll())
            if self.probe.size(self.hwnd) == (width, height):
                w, h, actual = self.probe.capture(self.hwnd)
                if (w, h) == (width, height) and actual == expected:
                    return
            time.sleep(0.05)
        self.fail(f"client pixels differ at {width}x{height}, view={view}; "
                  f"actual size {self.probe.size(self.hwnd)}, captured {actual is not None}")

    def test_native_pixels_and_widescreen_scaling(self):
        """验证 16∶9 物理像素、非整数缩放、上下与左右留边以及精确二倍放大。"""
        self.assert_pixels(*SIZE)
        double = (WIDTH * 2, HEIGHT * 2)
        for size, view in [((1280, 720), (1280, 720)), ((1280, 800), (1280, 719)),
                           ((1921, 960), double), (double, double), (SIZE, SIZE)]:
            with self.subTest(size=size, view=view):
                self.probe.resize(self.hwnd, *size)
                self.assert_pixels(*size, view)
        print(json.dumps(dict(check="native pixels", dpi=self.probe.user.GetDpiForWindow(self.hwnd),
                              initial_size=SIZE, all_rgb_pixels_equal=True)))

    def test_dpi_notifications_preserve_physical_pixels(self):
        """模拟跨屏 DPI 通知验证事件处理；不修改用户屏幕设置，也不冒充真实多屏验收。"""
        from ctypes import wintypes
        self.assert_pixels(*SIZE)
        for dpi in (96, 120, 144, 192, 120):
            with self.subTest(dpi=dpi):
                rect = wintypes.RECT()
                self.assertTrue(self.probe.user.GetWindowRect(self.hwnd, ctypes.byref(rect)))
                self.probe.user.SendMessageW(self.hwnd, 0x02E0, dpi | (dpi << 16), ctypes.addressof(rect))
                self.assert_pixels(*SIZE)


if __name__ == "__main__":
    unittest.main(verbosity=2)
