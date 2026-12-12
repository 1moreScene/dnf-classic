"""通过 Win32 只读捕获指定项目窗口，供 Python 核对实际呈现像素。"""
from __future__ import annotations

import ctypes
from ctypes import wintypes as w
from pathlib import Path
import struct
import time
import zlib


class WindowsCapture:
    """封装窗口查询、客户区截图及测试窗口调整，不操作键盘和鼠标。"""

    def __init__(self):
        """声明全部指针类型，并让测试进程使用物理像素坐标。"""
        self.user = ctypes.WinDLL("user32", use_last_error=True)
        self.gdi = ctypes.WinDLL("gdi32", use_last_error=True)
        self.callback = ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
        self.bind(self.user, "SetProcessDpiAwarenessContext", w.BOOL, [ctypes.c_void_p])
        self.user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
        self.bind(self.user, "EnumWindows", w.BOOL, [self.callback, w.LPARAM])
        self.bind(self.user, "GetWindowThreadProcessId", w.DWORD, [w.HWND, ctypes.POINTER(w.DWORD)])
        self.bind(self.user, "GetWindowTextW", ctypes.c_int, [w.HWND, w.LPWSTR, ctypes.c_int])
        self.bind(self.user, "GetClientRect", w.BOOL, [w.HWND, ctypes.POINTER(w.RECT)])
        self.bind(self.user, "GetWindowRect", w.BOOL, [w.HWND, ctypes.POINTER(w.RECT)])
        self.bind(self.user, "GetDpiForWindow", w.UINT, [w.HWND])
        self.bind(self.user, "GetDC", w.HDC, [w.HWND])
        self.bind(self.user, "ReleaseDC", ctypes.c_int, [w.HWND, w.HDC])
        self.bind(self.user, "PrintWindow", w.BOOL, [w.HWND, w.HDC, w.UINT])
        self.bind(self.user, "SetWindowPos", w.BOOL,
                  [w.HWND, w.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, w.UINT])
        self.bind(self.user, "SendMessageW", w.LPARAM, [w.HWND, w.UINT, w.WPARAM, w.LPARAM])
        self.bind(self.gdi, "CreateCompatibleDC", w.HDC, [w.HDC])
        self.bind(self.gdi, "CreateCompatibleBitmap", w.HBITMAP, [w.HDC, ctypes.c_int, ctypes.c_int])
        self.bind(self.gdi, "SelectObject", w.HGDIOBJ, [w.HDC, w.HGDIOBJ])
        self.bind(self.gdi, "GetDIBits", ctypes.c_int,
                  [w.HDC, w.HBITMAP, w.UINT, w.UINT, ctypes.c_void_p, ctypes.c_void_p, w.UINT])
        self.bind(self.gdi, "DeleteObject", w.BOOL, [w.HGDIOBJ])
        self.bind(self.gdi, "DeleteDC", w.BOOL, [w.HDC])

    @staticmethod
    def bind(library, name, result, arguments):
        """为 Win32 函数设置返回值和参数类型，防止 64 位句柄截断。"""
        function = getattr(library, name)
        function.restype, function.argtypes = result, arguments

    def find(self, pid):
        """只查找指定进程的项目窗口，排除输入法等附属窗口。"""
        found = []

        @self.callback
        def visit(hwnd, _):
            """按进程编号和项目标题筛选顶层窗口。"""
            owner = w.DWORD()
            self.user.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
            if owner.value == pid:
                title = ctypes.create_unicode_buffer(512)
                self.user.GetWindowTextW(hwnd, title, len(title))
                if title.value.startswith("DNF60 UI") or title.value == "地下城与勇士":
                    found.append(hwnd)
            return True

        self.user.EnumWindows(visit, 0)
        return found[0] if found else None

    def size(self, hwnd):
        """读取客户区的真实物理像素尺寸。"""
        rect = w.RECT()
        assert self.user.GetClientRect(hwnd, ctypes.byref(rect))
        return rect.right, rect.bottom

    def resize(self, hwnd, width, height):
        """只调整指定测试窗口，保持位置、前后顺序和激活状态。"""
        rect = w.RECT()
        assert self.user.GetWindowRect(hwnd, ctypes.byref(rect))
        old_width, old_height = self.size(hwnd)
        assert self.user.SetWindowPos(hwnd, None, 0, 0,
                                      rect.right - rect.left + width - old_width,
                                      rect.bottom - rect.top + height - old_height, 0x0016)

    def capture(self, hwnd):
        """通过 PrintWindow 捕获客户区，窗口被遮挡时也不读取其他程序画面。"""
        width, height = self.size(hwnd)
        dc = self.user.GetDC(hwnd)
        memory = self.gdi.CreateCompatibleDC(dc)
        bitmap = self.gdi.CreateCompatibleBitmap(dc, width, height)
        assert dc and memory and bitmap
        previous = self.gdi.SelectObject(memory, bitmap)
        try:
            assert self.user.PrintWindow(hwnd, memory, 3), ctypes.get_last_error()
            self.gdi.SelectObject(memory, previous)
            pixels = ctypes.create_string_buffer(width * height * 4)
            header = struct.pack("<IiiHHIIiiII", 40, width, -height, 1, 32, 0, len(pixels), 0, 0, 0, 0)
            info = ctypes.create_string_buffer(header)
            assert self.gdi.GetDIBits(memory, bitmap, 0, height, pixels, info, 0) == height
            raw = pixels.raw
            rgb = bytearray(width * height * 3)
            rgb[0::3], rgb[1::3], rgb[2::3] = raw[2::4], raw[1::4], raw[0::4]
            return width, height, bytes(rgb)
        finally:
            self.gdi.SelectObject(memory, previous)
            self.gdi.DeleteObject(bitmap)
            self.gdi.DeleteDC(memory)
            self.user.ReleaseDC(hwnd, dc)

    def wait(self, process, timeout=10):
        """等待指定客户端建立客户区，崩溃或超时立即报告。"""
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            assert process.poll() is None, f"client exited: {process.returncode}"
            hwnd = self.find(process.pid)
            if hwnd and self.size(hwnd) != (0, 0):
                return hwnd
            time.sleep(0.05)
        raise AssertionError("client window did not open")


def save_png(path: Path, width: int, height: int, rgb: bytes):
    """使用标准库保存无损 RGB 截图，不进行缩放或锐化。"""
    def chunk(kind, data):
        """按 PNG 规范写入分块长度和 CRC32。"""
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    rows = b"".join(b"\0" + rgb[y * width * 3:(y + 1) * width * 3] for y in range(height))
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
                     + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))
