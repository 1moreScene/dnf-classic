"""在用户授权的原客户端上记录窗口树、焦点与截图；不修改进程内存。"""
from __future__ import annotations

import argparse
import ctypes
from ctypes import wintypes as w
import hashlib
import json
from pathlib import Path
import struct
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tests"))
from windows_capture import WindowsCapture, save_png
from ui_resources import EXE_HASH
from exe_disasm import load_pe


class OriginalWindows:
    """只绑定标题、映像路径及哈希一致的 Dungeon & Fighter 客户端。"""

    def __init__(self):
        """校验唯一目标并仅申请查询和只读内存权限。"""
        self.capture = WindowsCapture()
        self.user = self.capture.user
        self.kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        bind = self.capture.bind
        bind(self.kernel, "OpenProcess", w.HANDLE, [w.DWORD, w.BOOL, w.DWORD])
        bind(self.kernel, "CloseHandle", w.BOOL, [w.HANDLE])
        bind(self.kernel, "QueryFullProcessImageNameW", w.BOOL, [w.HANDLE, w.DWORD, w.LPWSTR, ctypes.POINTER(w.DWORD)])
        bind(self.kernel, "ReadProcessMemory", w.BOOL, [w.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)])
        bind(self.kernel, "GetCurrentThreadId", w.DWORD, [])
        bind(self.user, "GetForegroundWindow", w.HWND, [])
        bind(self.user, "SetForegroundWindow", w.BOOL, [w.HWND])
        bind(self.user, "AttachThreadInput", w.BOOL, [w.DWORD, w.DWORD, w.BOOL])
        bind(self.user, "keybd_event", None, [w.BYTE, w.BYTE, w.DWORD, ctypes.c_size_t])
        bind(self.user, "ClientToScreen", w.BOOL, [w.HWND, ctypes.POINTER(w.POINT)])
        bind(self.user, "SetCursorPos", w.BOOL, [ctypes.c_int, ctypes.c_int])
        bind(self.user, "mouse_event", None, [w.DWORD, w.DWORD, w.DWORD, w.DWORD, ctypes.c_size_t])
        found = []

        @self.capture.callback
        def visit(hwnd, _):
            """只记录完整匹配原游戏标题的顶层窗口。"""
            title = ctypes.create_unicode_buffer(512)
            self.user.GetWindowTextW(hwnd, title, len(title))
            if title.value == "Dungeon & Fighter":
                pid = w.DWORD()
                self.user.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
                found.append((hwnd, pid.value))
            return True

        self.user.EnumWindows(visit, 0)
        assert len(found) == 1, f"expected exactly one original client: {found}"
        self.hwnd, self.pid = found[0]
        self.process = self.kernel.OpenProcess(0x1010, False, self.pid)
        assert self.process, ctypes.get_last_error()
        path, length = ctypes.create_unicode_buffer(32768), w.DWORD(32768)
        assert self.kernel.QueryFullProcessImageNameW(self.process, 0, path, ctypes.byref(length))
        self.path = Path(path.value)
        self.source_hash = hashlib.sha256(self.path.read_bytes()).hexdigest()
        assert self.source_hash in [EXE_HASH, "f76879c6bee75b29ca74807cb51e911b28abca5326a4d9c4f303801b7e532350"], "original EXE hash mismatch"
        raw, _, _, offset = load_pe(ROOT / "raw-exe/DNF.exe")
        assert hashlib.sha256(raw).hexdigest() == EXE_HASH
        # 原目录文件带加载包装；同时核对所观察函数的运行时正文，不能把文件哈希混为一谈。
        for start, end in [(0x94DE10, 0x94DE82), (0x95127B, 0x9512A2), (0xBC9870, 0xBC98C5)]:
            assert self.read(start, end - start) == raw[offset(start):offset(start) + end - start], hex(start)
        assert self.capture.size(self.hwnd) == (640, 480), "unexpected client coordinates"

    def read(self, address, size):
        """读取指定地址的完整字节；无效地址不补零。"""
        buffer, received = ctypes.create_string_buffer(size), ctypes.c_size_t()
        assert self.kernel.ReadProcessMemory(self.process, address, buffer, size, ctypes.byref(received)), hex(address)
        assert received.value == size
        return buffer.raw

    def u32(self, address):
        """读取 PE32 对象中的无符号整数字段。"""
        return struct.unpack("<I", self.read(address, 4))[0]

    def control(self, address, depth=1):
        """按已证实的 IControl 字段记录父子链和可见性。"""
        raw = self.read(address, 0x6C)
        result = dict(address=hex(address), vtable=hex(struct.unpack_from("<I", raw)[0]),
                      visible=bool(raw[0x10]), active=bool(raw[0x11]),
                      rect=struct.unpack_from("<4i", raw, 0x14), parent=hex(self.u32(address + 0x68)))
        if depth:
            head = self.u32(address + 0x60)
            node = self.u32(head)
            children = []
            while node != head:
                assert len(children) < 1024, "invalid child chain"
                children.append(self.control(self.u32(node + 8), depth - 1))
                node = self.u32(node)
            assert len(children) == self.u32(address + 0x64)
            result["children"] = children
        return result

    def snapshot(self):
        """记录管理器原字段及四个业务容器，避免从画面猜测层级。"""
        manager = self.u32(0x108C6F0)
        fields = {hex(offset): hex(self.u32(manager + offset)) for offset in [0xD0, 0xD4, 0x1A34, 0x1A38, 0x1A3C, 0x1A40, 0x19A0]}
        groups = {hex(offset): self.control(self.u32(manager + offset), 1) for offset in [0x3C, 0x40, 0x6C, 0xF8, 0xFC, 0x100]}
        active = []
        for type_id in range(191):
            begin, end = self.u32(manager + 0x108 + type_id * 16), self.u32(manager + 0x10C + type_id * 16)
            assert end >= begin and (end - begin) % 4 == 0 and end - begin < 4096
            for cursor in range(begin, end, 4):
                popup = self.u32(cursor)
                active.append(dict(type_id=type_id, object=hex(popup), root=self.control(self.u32(popup + 8), 0)))
        return dict(source_file_sha256=self.source_hash, analyzed_exe_sha256=EXE_HASH, runtime_code_ranges_verified=True,
                    pid=self.pid, manager=hex(manager), fields=fields, groups=groups, popups=active)

    def foreground(self):
        """将输入线程暂时联接到目标窗口，并确认前台目标后才发送按键。"""
        own = self.kernel.GetCurrentThreadId()
        threads = {self.user.GetWindowThreadProcessId(hwnd, None) for hwnd in [self.user.GetForegroundWindow(), self.hwnd]} - {own}
        for thread in threads:
            self.user.AttachThreadInput(own, thread, True)
        self.user.SetForegroundWindow(self.hwnd)
        for thread in threads:
            self.user.AttachThreadInput(own, thread, False)
        assert self.user.GetForegroundWindow() == self.hwnd, "refusing input to a different window"

    def key(self, name):
        """只发送本次窗口研究需要的三个可逆界面按键。"""
        self.foreground()
        key, scan = {"I": (0x49, 0x17), "M": (0x4D, 0x32), "Escape": (0x1B, 1)}[name]
        self.user.keybd_event(key, scan, 0, 0)
        time.sleep(0.08)
        self.user.keybd_event(key, scan, 2, 0)
        time.sleep(0.35)

    def drag(self, coordinates):
        """在客户区发送鼠标拖动；仅供已确认标题条或空白区域的实验。"""
        self.foreground()
        x, y, target_x, target_y = coordinates
        assert all(0 <= a < b for a, b in zip(coordinates, [640, 480, 640, 480]))
        start, end = w.POINT(x, y), w.POINT(target_x, target_y)
        assert self.user.ClientToScreen(self.hwnd, ctypes.byref(start))
        assert self.user.ClientToScreen(self.hwnd, ctypes.byref(end))
        self.user.SetCursorPos(start.x, start.y)
        time.sleep(0.12)
        self.user.mouse_event(2, 0, 0, 0, 0)
        time.sleep(0.12)
        for step in range(1, 11):
            self.user.SetCursorPos(start.x + (end.x - start.x) * step // 10, start.y + (end.y - start.y) * step // 10)
            time.sleep(0.025)
        self.user.mouse_event(4, 0, 0, 0, 0)
        time.sleep(0.3)


def main():
    """显式记录操作前后状态和截图，默认只读观察。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--key", choices=["I", "M", "Escape"], action="append", default=[])
    parser.add_argument("--drag", type=int, nargs=4)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    original = OriginalWindows()
    try:
        before = original.snapshot()
        for key in args.key:
            original.key(key)
        if args.drag:
            original.drag(args.drag)
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(dict(before=before, keys=args.key, drag=args.drag, after=original.snapshot()), ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        save_png(args.output.with_suffix(".png"), *original.capture.capture(original.hwnd))
        print(args.output)
    finally:
        original.kernel.CloseHandle(original.process)


if __name__ == "__main__":
    main()
