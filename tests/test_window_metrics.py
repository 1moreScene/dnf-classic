"""在隐藏的真实游戏窗口上核对顶层绘制、提交时间和频道连接生命周期。"""
import json
import os
import subprocess
import unittest

import test_characters as characters
from test_ui_runtime import png
from viewport import HEIGHT, INSET, SIZE, WIDTH, check_frame


@unittest.skipUnless(os.name == 'nt', '当前隐藏窗口验证使用 Windows')
class WindowMetrics(unittest.TestCase):
    """沿用临时频道、独立账号和证书，只启动测试自己的客户端和服务端。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer

    def capture(self, name, *args, frames=1, events=None):
        """保存同一次提交的帧计时和最后画布，禁止用离屏 tick 充当实际呈现。"""
        profile = self.root / (name + '.json')
        image = self.root / (name + '.png')
        command = [str(characters.CLIENT), '--window-smoke', *args]
        if events is not None:
            path = self.root / (name + '.events.json')
            path.write_text(json.dumps(events), encoding='utf-8')
            command += ['--characters', '--account', 'test', '--events', str(path),
                        '--server', f'{self.address[0]}:{self.address[1]}']
        env = dict(os.environ, DNF_PASSWORD=characters.FIXTURE_PASSWORD,
                   DNF_FRAME_PROFILE=str(profile), DNF_FRAME_PROFILE_FRAMES=str(frames),
                   DNF_FRAME_PROFILE_PNG=str(image))
        result = subprocess.run(command, cwd=characters.ROOT, env=env, capture_output=True, timeout=45)
        self.assertEqual(result.returncode, 0, result.stderr.decode('utf-8', errors='replace'))
        report = json.loads(profile.read_bytes())
        self.assertTrue(report['completed'])
        self.assertEqual(report['presented_frames'], frames)
        self.assertEqual({tuple(frame['surface']) for frame in report['frames']}, {SIZE})
        check_frame(image)
        self.assertEqual(report['frames'][-1]['elapsed_wall_ns'], report['elapsed_wall_ns'])
        return report['frames'], image

    def test_town_frames_and_ping(self):
        """从每次实际提交的纳秒时间独立复算下一帧读数，并在光标覆盖区检查两行白字。"""
        peer = self.peer()
        peer.roster()
        self.assertEqual(peer.create('帧率测试')[0], b'\x01')
        peer.close()
        wait = dict(type='wait_server')
        frames, image = self.capture('town', frames=2400, events=[
            wait, dict(type='key', key='Enter'), wait, dict(type='pointer', x=590+INSET, y=10)])
        times = [frame['elapsed_wall_ns'] for frame in frames]
        checks = []
        last = 0
        for i, now in enumerate(times):
            if now - times[last] >= 100_000_000:
                checks.append(i)
                last = i
        self.assertTrue(checks)
        updates = checks[::10]
        expected = '--'
        previous = 0
        for i, frame in enumerate(frames):
            fps, ping = frame['overlay'].splitlines()
            self.assertEqual(fps, f'fps : {expected}')
            self.assertRegex(ping, r'^ping : \d+ ms$')
            if i in updates:
                elapsed = times[i] - times[previous]
                expected = str(((i - previous) * 1_000_000_000 + elapsed // 2) // elapsed)
                previous = i
        self.assertNotIn('--', frames[-1]['overlay'])
        width, height, rows = png(image)
        self.assertEqual((width, height), SIZE)
        for y in (49, 63):
            white = [x for row in rows[y:y+14] for x in range(width - 90, width)
                     if row[3*x:3*x+3] == b'\xff' * 3]
            self.assertGreater(len(white), 50)
            self.assertIn(max(white), range(width - 13, width - 9))

    def test_logout_offline_and_preview(self):
        """注销丢弃本次频道样本，离线动作窗口仍显示两项，控件预览不叠加。"""
        logout, _ = self.capture('logout', events=[dict(type='wait_server'),
                                                   dict(type='key', key='Escape')])
        offline, _ = self.capture('offline', '--action-test')
        for frame in (logout[0], offline[0]):
            self.assertEqual(frame['overlay'], 'fps : --\nping : -- ms')
        preview, _ = self.capture('preview')
        self.assertNotIn('overlay', preview[0])

    def test_native_focus_pixels(self):
        """独立桌面上核对激活、失焦和恢复时的真实 HWND 像素，不能用游戏内部截图替代。"""
        import sys
        result = subprocess.run([sys.executable, '-X', 'utf8', 'tests/window_activation.py', str(characters.CLIENT)],
                                cwd=characters.ROOT, env=dict(os.environ, DNF_CONFIG_DIR=str(self.root)),
                                capture_output=True, timeout=55)
        self.assertEqual(result.returncode, 0, result.stderr.decode('utf-8', errors='replace'))

    def test_present_damage_resize_and_restore(self):
        """仅改变本次测试窗口，逐帧验证区域提交在缩放、系统失效及最小化恢复后覆盖完整物理图像。"""
        import ctypes
        from ctypes import wintypes
        import time

        user=ctypes.WinDLL('user32',use_last_error=True)
        callback=ctypes.WINFUNCTYPE(wintypes.BOOL,wintypes.HWND,wintypes.LPARAM)
        user.EnumWindows.argtypes=[callback,wintypes.LPARAM]
        user.GetWindowThreadProcessId.argtypes=[wintypes.HWND,ctypes.POINTER(wintypes.DWORD)]
        user.PostMessageW.argtypes=[wintypes.HWND,wintypes.UINT,wintypes.WPARAM,wintypes.LPARAM]
        user.GetWindowLongW.argtypes=[wintypes.HWND,ctypes.c_int]
        user.GetWindowRect.argtypes=[wintypes.HWND,ctypes.POINTER(wintypes.RECT)]
        user.GetClientRect.argtypes=[wintypes.HWND,ctypes.POINTER(wintypes.RECT)]
        user.SetWindowPos.argtypes=[wintypes.HWND,wintypes.HWND,ctypes.c_int,ctypes.c_int,ctypes.c_int,ctypes.c_int,wintypes.UINT]
        user.InvalidateRect.argtypes=[wintypes.HWND,ctypes.POINTER(wintypes.RECT),wintypes.BOOL]
        user.ShowWindowAsync.argtypes=[wintypes.HWND,ctypes.c_int]
        user.SetThreadDpiAwarenessContext.argtypes=[wintypes.HANDLE]
        user.SetThreadDpiAwarenessContext.restype=wintypes.HANDLE
        previous=user.SetThreadDpiAwarenessContext(ctypes.c_void_p(-4))
        profile=self.root/'present-resize.json'
        env=dict(os.environ,DNF_FRAME_PROFILE=str(profile),DNF_FRAME_PROFILE_FRAMES='6000',
            DNF_VERIFY_DRAW_CACHE='1',DNF_VERIFY_PRESENT_DAMAGE='1')
        process=subprocess.Popen([str(characters.CLIENT),'--window-smoke','--action-test'],
            cwd=characters.ROOT,env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
        try:
            found=[]

            @callback
            def owned_window(handle,_):
                """句柄必须属于本次启动的客户端进程，禁止匹配或改变用户现有窗口。"""
                owner=wintypes.DWORD()
                user.GetWindowThreadProcessId(handle,ctypes.byref(owner))
                rectangle=wintypes.RECT()
                if owner.value==process.pid and user.GetClientRect(handle,ctypes.byref(rectangle)) and (rectangle.right, rectangle.bottom)==SIZE:
                    found.append(handle)
                    return False
                return True

            deadline=time.monotonic()+15
            while not found and process.poll() is None and time.monotonic()<deadline:
                user.EnumWindows(owned_window,0)
                time.sleep(.02)
            self.assertTrue(found,'owned test window missing')
            handle=found[0]
            client=wintypes.RECT();outer=wintypes.RECT()
            self.assertTrue(user.GetClientRect(handle,ctypes.byref(client)))
            self.assertTrue(user.GetWindowRect(handle,ctypes.byref(outer)))
            border=[outer.right-outer.left-client.right,outer.bottom-outer.top-client.bottom]
            # GWL_STYLE 的 WS_CAPTION 位和客户区外边框都应消失。
            self.assertEqual(border,[0,0])
            self.assertEqual(user.GetWindowLongW(handle,-16)&0x80cf0000,0x80000000)
            # 定向投递给本次隐藏的 HWND，不操作桌面指针。原点、按下、位移和松开分帧进行。
            def mouse(message, button, x, y):
                """按 Windows 消息格式传递物理客户区坐标。"""
                self.assertTrue(user.PostMessageW(handle, message, button, x | (y << 16)))
                if message != 0x200 or button:
                    time.sleep(.06)

            def origin():
                """只读测试窗口的位置。"""
                rect = wintypes.RECT()
                self.assertTrue(user.GetWindowRect(handle,ctypes.byref(rect)))
                return rect.left, rect.top

            time.sleep(.15)
            initial = origin()
            center = WIDTH // 2
            for y in (23, 22):
                mouse(0x200, 0, center, y)
                mouse(0x201, 1, center, y)
                mouse(0x200, 1, center+32, y+16)
                mouse(0x202, 0, center, y)
                mouse(0x200, 0, center+80, y+16)
                self.assertEqual(origin(), initial if y==23 else (initial[0]+32,initial[1]+16))
            sizes = [(1280, 720), (WIDTH * 2, HEIGHT * 2), SIZE]
            for width, height in sizes:
                self.assertIsNone(process.poll())
                self.assertTrue(user.SetWindowPos(handle,None,0,0,width+border[0],height+border[1],0x16))
                self.assertTrue(user.InvalidateRect(handle,None,False))
                time.sleep(.08)
            user.ShowWindowAsync(handle,6)
            time.sleep(.1)
            restored=time.time_ns()
            user.ShowWindowAsync(handle,9)
            stdout,stderr=process.communicate(timeout=45)
            self.assertEqual(process.returncode,0,stderr.decode('utf-8',errors='replace'))
            report=json.loads(profile.read_bytes())
            frames=report['frames']
            for width, height in sizes:
                matching=[f for f in frames if f['surface']==[width,height]]
                self.assertTrue(matching,(width,height))
                self.assertTrue(any(f['present_damage'][1]>=width*height for f in matching))
            after=[f for f in frames if restored<=report['first_start_unix_ns']+f['elapsed_wall_ns']<restored+500_000_000]
            self.assertTrue(any(f['present_damage'][1]>=f['surface'][0]*f['surface'][1] for f in after),
                'restored window did not receive a complete frame')
            self.assertTrue(any(f['present_damage'][1]<f['surface'][0]*f['surface'][1] for f in frames))
        finally:
            if process.poll() is None:
                process.kill()
                process.communicate()
            if previous:
                user.SetThreadDpiAwarenessContext(previous)
