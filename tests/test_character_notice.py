"""验证原始中文编号资源、公共弹窗像素和指定测试窗口的实际点击延迟。"""
from __future__ import annotations
import ctypes
from ctypes import wintypes as w
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import socket
import tempfile
import time
import unittest
import struct
import zlib
from test_characters import CLIENT, ROOT
from test_ui_runtime import png
from reference_characters import Reference,region
from viewport import HEIGHT, INSET, WIDTH, check_frame

sys.path.insert(0,str(ROOT/'tools'))
from client_language import produce, resource, decompress
from version_manifest import load_sources


def notice_events():
    """走实际离线创建请求生成通知，不伪造业务响应或使用桌面输入。"""
    return [dict(type='click',control='create-character'),dict(type='click',control='confirm-job'),dict(type='text',text='延迟测试'),dict(type='key',key='Enter')]


def diagnostic_png(path,pixels):
    """仅在检查失败时保存本测试窗口的 RGB 像素，便于复核实际反馈。"""
    def chunk(kind,body):
        """生成标准 PNG 校验分块。"""
        return struct.pack('>I',len(body))+kind+body+struct.pack('>I',zlib.crc32(kind+body))
    assert len(pixels) == WIDTH * HEIGHT * 3
    rows=b''.join(b'\0'+pixels[y*WIDTH*3:(y+1)*WIDTH*3] for y in range(HEIGHT))
    path.write_bytes(b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>2I5B',WIDTH,HEIGHT,8,2,0,0,0))+chunk(b'IDAT',zlib.compress(rows))+chunk(b'IEND',b''))


class NoticeTests(unittest.TestCase):
    """独立核对语言、通知外观和实际 Win32 消息到提交像素的用时。"""
    def setUp(self):
        """隔离本次全部输入、日志和截图输出。"""
        self.temp=tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.folder=Path(self.temp.name)

    def render(self,name,events):
        """通过公共回放接口构造正常态、按下态与关闭后的确定帧。"""
        path=self.folder/(name+'.json')
        path.write_text(json.dumps(events,ensure_ascii=False),encoding='utf-8')
        output=self.folder/(name+'.png')
        result=subprocess.run([str(CLIENT),'--characters','--offline','--events',str(path),'--screenshot',str(output)],cwd=ROOT,capture_output=True,timeout=20)
        self.assertEqual(result.returncode,0,result.stderr.decode('utf-8',errors='replace'))
        check_frame(output)
        return json.loads(result.stdout),b''.join(png(output)[2])

    def test_original_chinese_resource_and_decompression(self):
        """独立 Windows 解压交叉核对全部六份原始语言资源，验证真实中文编号。"""
        raw,manifest=produce(load_sources()['client'])
        self.assertEqual(raw,(ROOT/'dnf-client/native/ui-numbered-zh.str').read_bytes())
        values=dict(l.split('>',1) for l in raw.decode('gbk').splitlines() if '>' in l)
        self.assertEqual(values['1244'],'通关[%s]的任意地下城， 可以获得额外的频道经验值加成')
        self.assertEqual(values['21080'],'公告')
        self.assertEqual(values['21400'],'确认')
        self.assertEqual(manifest['source']['resource'],[10,203,1033])
        if os.name=='nt':
            function=ctypes.WinDLL('ntdll').RtlDecompressBuffer
            function.argtypes=[ctypes.c_ushort,ctypes.c_void_p,ctypes.c_ulong,ctypes.c_void_p,ctypes.c_ulong,ctypes.POINTER(ctypes.c_ulong)]
            function.restype=ctypes.c_long
            for index in range(200,206):
                _,packed=resource(load_sources()['client']/'Citris.dll',10,index)
                actual=decompress(packed)
                output=ctypes.create_string_buffer(len(actual))
                done=ctypes.c_ulong()
                self.assertEqual(function(2,output,len(actual),packed[8:],len(packed)-8,ctypes.byref(done)),0)
                self.assertEqual(output.raw[:done.value],actual)
        for bad in [b'wrong',b'LZ5S\0\0\0\0',b'LZ5S\1\0\0\0\xff\xff']:
            with self.assertRaises(ValueError):
                decompress(bad)

    def test_original_notice_frame_and_button_geometry(self):
        """逐像素核对灰色消息边框与标题素材，核对居中的 57 像素短确认按钮。"""
        report,actual=self.render('notice',notice_events())
        self.assertEqual(report['flow']['modal']['type'],'notice')
        states=dict(zip(report['control_names'],report['ui']['states']))
        self.assertEqual(states['dialog-ok']['position'],[292,249])
        self.assertEqual(states['dialog-ok']['text'],'确认')
        self.assertEqual(states['message-title']['text'],'公告')
        self.assertNotIn('channel-tip-line1',states)
        self.assertEqual(len([n for n in states if n.startswith('message-body-')]),9)
        ref=Reference()
        ref.creation()
        # 两个固定角完全由原始 IMG 覆盖，独立解码结果不得出现自画边框。
        ref.sprite('interface/windowcommon.img',103,(225,272))
        self.assertEqual(region(actual,(225,272,11,11)),region(ref.canvas,(225,272,11,11)))
        closed,_=self.render('closed',notice_events()+[dict(type='click',control='dialog-ok')])
        self.assertIsNone(closed['flow']['modal'])

    def test_connection_error_confirm_only_closes_notice(self):
        """复现真实连接失败，确认后不发起重连、不重新弹回同一通知。"""
        with socket.socket() as reserved:
            reserved.bind(('127.0.0.1',0))
            address=f'127.0.0.1:{reserved.getsockname()[1]}'
            commands=self.folder/'failed-connection.json'
            commands.write_text(json.dumps([dict(type='wait_server'),dict(type='checkpoint',name='failed'),dict(type='click',control='dialog-ok'),dict(type='tick',milliseconds=1000)]),encoding='utf-8')
            result=subprocess.run([str(CLIENT),'--characters','--account','test','--server',address,'--events',str(commands),'--inspect'],cwd=ROOT,capture_output=True,timeout=20,env=dict(os.environ,DNF_PASSWORD='test'))
        self.assertEqual(result.returncode,0,result.stderr.decode('utf-8',errors='replace'))
        report=json.loads(result.stdout)
        self.assertEqual(report['checkpoints']['failed']['flow']['modal']['message'],'服务器连接失败')
        self.assertIsNone(report['flow']['modal'])
        self.assertFalse(report['flow']['pending'])
        self.assertFalse(report['flow']['connected'])

    @unittest.skipUnless(os.name=='nt','native window latency requires Windows')
    def test_native_confirm_feedback_latency(self):
        """只向本测试创建的窗口投递鼠标消息，测量按下像素和关闭反馈，不移动系统鼠标。"""
        from windows_capture import WindowsCapture
        probe=WindowsCapture()
        probe.bind(probe.user,'PostMessageW',w.BOOL,[w.HWND,w.UINT,w.WPARAM,w.LPARAM])
        probe.bind(probe.user,'GetCursorPos',w.BOOL,[ctypes.POINTER(w.POINT)])
        probe.bind(probe.user,'ClientToScreen',w.BOOL,[w.HWND,ctypes.POINTER(w.POINT)])
        report,_=self.render('normal',notice_events())
        index=report['control_names'].index('dialog-ok')
        hit=next(h['rect'] for h in report['ui']['hits'] if h['control']==index)
        x,y=hit[0]+hit[2]//2,hit[1]+hit[3]//2
        hover=notice_events()+[dict(type='pointer',x=x,y=y)]
        _,hovered=self.render('hover',hover)
        press=hover+[dict(type='mouse',down=True)]
        _,pressed=self.render('pressed',press)
        released,closed=self.render('released',press+[dict(type='mouse',down=False)])
        self.assertIsNone(released['flow']['modal'])
        crop=(hit[0]+2,hit[1]+2,hit[2]-4,hit[3]-4)
        expected_hover=region(hovered,crop)
        expected=region(pressed,crop)
        expected_closed=region(closed,crop)
        events=self.folder/'native.events.json'
        # 独立桌面没有真实输入指针，先按逻辑坐标悬停，再单独投递客户区的原生按下与释放消息。
        events.write_text(json.dumps(hover,ensure_ascii=False),encoding='utf-8')
        x += INSET  # Win32 消息和窗口位置使用客户区物理坐标。
        samples=[]
        for iteration in range(3):
            log_path=self.folder/f'window-{iteration}.log'
            with log_path.open('wb') as log:
                process=subprocess.Popen([str(CLIENT),'--characters','--offline','--events',str(events)],cwd=ROOT,stdout=log,stderr=log,creationflags=subprocess.CREATE_NO_WINDOW)
                try:
                    hwnd=probe.wait(process)
                    deadline=time.monotonic()+5
                    while b'controls drawn;' not in log_path.read_bytes():
                        self.assertLess(time.monotonic(),deadline)
                        time.sleep(.01)
                    # winit 捕获按钮时仍接收真实 WM_MOUSELEAVE；移动本测试窗口对齐现有指针，保持系统鼠标不动。
                    cursor=w.POINT()
                    origin=w.POINT()
                    outer=w.RECT()
                    probe.user.GetCursorPos(ctypes.byref(cursor))
                    probe.user.ClientToScreen(hwnd,ctypes.byref(origin))
                    probe.user.GetWindowRect(hwnd,ctypes.byref(outer))
                    probe.user.SetWindowPos(hwnd,None,cursor.x-x-(origin.x-outer.left),cursor.y-y-(origin.y-outer.top),0,0,0x0015)
                    # 首次窗口定位会产生额外重绘。等待宽屏悬停帧提交，再单独测量按键反馈。
                    deadline=time.monotonic()+5
                    while True:
                        width,height,pixels=probe.capture(hwnd)
                        self.assertEqual((width,height),(WIDTH,HEIGHT))
                        if region(pixels,crop)==expected_hover:
                            break
                        self.assertLess(time.monotonic(),deadline,'no hovered button pixels')
                        time.sleep(.01)
                    point=x|(y<<16)
                    started=time.perf_counter()
                    probe.user.PostMessageW(hwnd,0x201,1,point)
                    while True:
                        _,_,pixels=probe.capture(hwnd)
                        if region(pixels,crop)==expected:
                            break
                        if time.perf_counter()-started>=1:
                            diagnostic_png(ROOT/'artifacts/characters/latency-failed-native.png',pixels)
                            diagnostic_png(ROOT/'artifacts/characters/latency-expected-pressed.png',pressed)
                            print(log_path.read_text(encoding='utf-8',errors='replace'))
                        self.assertLess(time.perf_counter()-started,1,'no pressed button pixels')
                        time.sleep(.002)
                    down=(time.perf_counter()-started)*1000
                    started=time.perf_counter()
                    probe.user.PostMessageW(hwnd,0x202,0,point)
                    while True:
                        _,_,pixels=probe.capture(hwnd)
                        # 点击释放后通知直接关闭，其原始蓝色按钮图案必须消失。
                        if region(pixels,crop)==expected_closed:
                            break
                        self.assertLess(time.perf_counter()-started,1,'notice did not close')
                        time.sleep(.002)
                    up=(time.perf_counter()-started)*1000
                    samples.append(dict(pressed_ms=round(down,3),released_ms=round(up,3)))
                    self.assertLess(down,150)
                    self.assertLess(up,150)
                finally:
                    hwnd=probe.find(process.pid)
                    if hwnd:
                        probe.user.PostMessageW(hwnd,0x10,0,0)
                    try:
                        process.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        process.terminate()
                        process.wait(timeout=5)
        destination=ROOT/'artifacts/characters/notice-latency.json'
        destination.write_text(json.dumps(dict(samples=samples,scope='Posted messages and captured client pixels of owned test windows; no global mouse/keyboard input'),indent=2)+'\n',encoding='utf-8')


if __name__=='__main__':
    unittest.main()
