"""在独立且不切到前台的 Win32 桌面测试本次创建的游戏窗口，退出进程即释放线程桌面。"""
import ctypes as c
from ctypes import wintypes as w
import os
from pathlib import Path
import subprocess
import sys
import time
import tempfile
from viewport import INSET, SIZE


class Startup(c.Structure):
    """STARTUPINFOW 的 lpDesktop 由 CreateProcessW 在首个窗口创建前指定。"""
    _fields_ = [('cb', w.DWORD), ('lpReserved', w.LPWSTR), ('lpDesktop', w.LPWSTR),
                ('lpTitle', w.LPWSTR), ('geometry_and_flags', w.DWORD * 8),
                ('wShowWindow', w.WORD), ('cbReserved2', w.WORD), ('lpReserved2', w.LPVOID),
                ('std_handles', w.HANDLE * 3)]


class Process(c.Structure):
    """CreateProcessW 返回的两个内核句柄和进程、线程编号。"""
    _fields_ = [('process', w.HANDLE), ('thread', w.HANDLE), ('pid', w.DWORD), ('tid', w.DWORD)]


user = c.WinDLL('user32', use_last_error=True)
kernel = c.WinDLL('kernel32', use_last_error=True)
gdi = c.WinDLL('gdi32', use_last_error=True)
callback = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
user.CreateDesktopW.argtypes = [w.LPCWSTR, w.LPCWSTR, w.LPVOID, w.DWORD, w.DWORD, w.LPVOID]
user.CreateDesktopW.restype = w.HANDLE
user.SetThreadDesktop.argtypes = [w.HANDLE]
user.SetThreadDpiAwarenessContext.argtypes = [w.HANDLE]
user.EnumDesktopWindows.argtypes = [w.HANDLE, callback, w.LPARAM]
user.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
user.GetWindowLongW.argtypes = [w.HWND, c.c_int]
user.GetClientRect.argtypes = [w.HWND, c.POINTER(w.RECT)]
user.GetWindowRect.argtypes = [w.HWND, c.POINTER(w.RECT)]
user.SetWindowPos.argtypes = [w.HWND, w.HWND, c.c_int, c.c_int, c.c_int, c.c_int, w.UINT]
user.GetWindowDC.argtypes = [w.HWND]
user.GetWindowDC.restype = w.HDC
user.ReleaseDC.argtypes = [w.HWND, w.HDC]
user.SendMessageTimeoutW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM, w.UINT, w.UINT, c.POINTER(w.WPARAM)]
user.ShowWindowAsync.argtypes = [w.HWND, c.c_int]
user.IsIconic.argtypes = [w.HWND]
gdi.GetPixel.argtypes = [w.HDC, c.c_int, c.c_int]
gdi.GetPixel.restype = w.DWORD
kernel.WaitForSingleObject.argtypes = [w.HANDLE, w.DWORD]
kernel.TerminateProcess.argtypes = [w.HANDLE, w.UINT]
kernel.CloseHandle.argtypes = [w.HANDLE]


def wait_for(predicate):
    """等待测试窗口建立、完成绘制或恢复，避免依赖客户端帧率。"""
    deadline = time.monotonic() + 12
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(.02)
    raise AssertionError(f'timeout: {predicate.__name__}')


def verify(desktop, process, expected):
    """从窗口 DC 读取静态登录页顶部，覆盖 WM_NCACTIVATE 在画布提交之后绘制的系统标题。"""
    found = []

    @callback
    def owned_window(hwnd, _):
        """只接受本次独立桌面内新建的客户端及其宽屏游戏窗口。"""
        pid, rect = w.DWORD(), w.RECT()
        user.GetWindowThreadProcessId(hwnd, c.byref(pid))
        if pid.value == process.pid and user.GetClientRect(hwnd, c.byref(rect)) and (rect.right, rect.bottom) == SIZE:
            found.append(hwnd)
            return False
        return True

    def created():
        """启动失败直接报告，不向其他桌面或进程查找备用句柄。"""
        assert kernel.WaitForSingleObject(process.process, 0) != 0, 'client exited on startup'
        user.EnumDesktopWindows(desktop, owned_window, 0)
        return bool(found)

    wait_for(created)
    hwnd = found[0]

    def send(message, value=0):
        """同步等待目标窗口处理完当前消息，保留普通的 lParam=0。"""
        result = w.WPARAM()
        if not user.SendMessageTimeoutW(hwnd, message, value, 0, 2, 3000, c.byref(result)):
            raise c.WinError(c.get_last_error())

    def pixels():
        """避开右侧性能叠字，从标题区域和其下方取样。"""
        dc = user.GetWindowDC(hwnd)
        try:
            return tuple(gdi.GetPixel(dc, INSET + x, y) for x in (20, 120, 320, 420) for y in range(34))
        finally:
            user.ReleaseDC(hwnd, dc)

    def check_frame(label):
        """校验窗口样式和系统实际显示的像素，不能只测 WS_CAPTION 位。"""
        assert user.GetWindowLongW(hwnd, -16) & 0x80cf0000 == 0x80000000, label
        actual = pixels()
        assert actual == before, (label, [(i, hex(a), hex(b)) for i, (a, b) in
                                         enumerate(zip(before, actual)) if a != b][:5])

    before = None

    def stable_login():
        """首帧可能正在覆盖系统白底，等静态纹理连续两次取样一致再记录基准。"""
        nonlocal before
        sample = pixels()
        # 登录页的石纹和中央徽标在各列都有明暗变化，不能把尚未覆盖的窗口背景当成基准。
        textured = all(len(set(sample[start:start + 25])) > 1 for start in range(0, len(sample), 34))
        stable = sample == before and 0xffffffff not in sample and textured
        before = sample
        return stable

    send(0)  # WM_NULL 等待创建窗口的事件线程处理完初始化。
    wait_for(stable_login)
    def position():
        """读取桌面物理坐标，检查下一次启动时外框原点没有偏移。"""
        rect = w.RECT()
        if not user.GetWindowRect(hwnd, c.byref(rect)):
            raise c.WinError(c.get_last_error())
        return rect.left, rect.top

    if expected is not None:
        assert position() == expected, (position(), expected)
        user.ShowWindowAsync(hwnd, 6)
        wait_for(lambda: user.IsIconic(hwnd))
        send(0x10)
        return expected

    for cycle in range(2):
        send(0x86, 1)  # WM_NCACTIVATE
        send(7)        # WM_SETFOCUS
        check_frame('activated')
        send(8)        # WM_KILLFOCUS
        send(0x86, 0)
        check_frame('inactive')
        time.sleep(.1)
        check_frame('inactive after partial presents')
        if cycle == 0:
            user.ShowWindowAsync(hwnd, 6)
            wait_for(lambda: user.IsIconic(hwnd))
            user.ShowWindowAsync(hwnd, 9)
            wait_for(lambda: not user.IsIconic(hwnd) and pixels() == before)
            check_frame('restored')
    target = (87, 61) if position() != (87, 61) else (43, 29)
    if not user.SetWindowPos(hwnd, None, *target, 0, 0, 0x15):
        raise c.WinError(c.get_last_error())
    wait_for(lambda: position() == target)
    send(0x10)  # WM_CLOSE
    return target


def main():
    """不切换交互桌面，窗口、进程和配置都仅用于本次回归。"""
    name = f'DnfWindowTest_{os.getpid()}'
    user.SetThreadDpiAwarenessContext(c.c_void_p(-4))
    desktop = user.CreateDesktopW(name, None, None, 0, 0x1ff, None)
    if not desktop or not user.SetThreadDesktop(desktop):
        raise c.WinError(c.get_last_error())
    with tempfile.TemporaryDirectory() as config:
        os.environ['DNF_CONFIG_DIR'] = config
        path = Path(config) / 'DNF.cfg'
        path.write_text('[ID test]\nSCREEN MODE=0\n[LOCAL WINDOW]\nX=invalid\nY=0\n', encoding='utf-16')
        target = run_client(desktop, name, None)
        run_client(desktop, name, target)
        saved = path.read_text(encoding='utf-16')
        assert '[ID test]\nSCREEN MODE=0' in saved, saved
        assert f'[LOCAL WINDOW]\nX={target[0]}\nY={target[1]}' in saved, saved


def run_client(desktop, name, expected):
    """每轮均等待客户端正常退出，确保位置已经写回。"""
    startup, process = Startup(), Process()
    startup.cb, startup.lpDesktop = c.sizeof(startup), name
    cmd = c.create_unicode_buffer(subprocess.list2cmdline([str(Path(sys.argv[1]).resolve()), '--characters']))
    if not kernel.CreateProcessW(None, cmd, None, None, False, 0x08000000, None, None,
                                 c.byref(startup), c.byref(process)):
        raise c.WinError(c.get_last_error())
    try:
        target = verify(desktop, process, expected)
        assert kernel.WaitForSingleObject(process.process, 10000) == 0
        return target
    finally:
        if kernel.WaitForSingleObject(process.process, 3000) == 258:
            kernel.TerminateProcess(process.process, 1)
        kernel.CloseHandle(process.thread)
        kernel.CloseHandle(process.process)


if __name__ == '__main__':
    main()
