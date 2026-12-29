"""针对官方对照图验证职业色态、空文本光标、选角休息动作与角色文字参数。"""
from __future__ import annotations
import ctypes
from ctypes import wintypes as w
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import unittest
import mysql_database
from test_characters import FIXTURE_PASSWORD, CLIENT,SERVER,ROOT,Peer,register_fixture
from test_character_notice import diagnostic_png
from test_ui_runtime import png
from reference_characters import Reference,region
from viewport import INSET, SIZE, WIDTH, check_frame


class CharacterComparisonTests(unittest.TestCase):
    """使用独立素材读取、真实角色服务和指定项目窗口验证本次差异。"""
    def setUp(self):
        """为每项检查创建独占目录，失败也回收本测试持有的文件。"""
        self.temp=tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.folder=Path(self.temp.name)

    def render(self,name,events,extra=None):
        """调用同一输入控制器，导出业务、参数和真实画布像素。"""
        path=self.folder/(name+'.events.json')
        path.write_text(json.dumps(events,ensure_ascii=False),encoding='utf-8')
        output=self.folder/(name+'.png')
        result=subprocess.run([str(CLIENT),'--characters',*(extra or ['--offline']),'--events',str(path),'--screenshot',str(output)],cwd=ROOT,capture_output=True,timeout=30,env=dict(os.environ,DNF_PASSWORD=FIXTURE_PASSWORD))
        self.assertEqual(result.returncode,0,result.stderr.decode('utf-8',errors='replace'))
        check_frame(output)
        return json.loads(result.stdout),b''.join(png(output)[2])

    def test_enabled_swordman_and_modal_input_scope(self):
        """鬼剑士使用正常四态，弹窗保留底层色态并阻止鼠标和 Tab 越过模态范围。"""
        create=[dict(type='click',control='create-character')]
        report,pixels=self.render('create',create)
        names=report['control_names']
        ghost=names.index('job-0')
        self.assertFalse(report['ui']['states'][ghost]['disabled'])
        self.assertEqual(report['ui']['parameters'][ghost]['parameters']['frames'],[13,14,15,16])
        reference=Reference()
        expected=reference.creation()
        self.assertEqual(region(pixels,(33,390,84,55)),region(expected,(33,390,84,55)))
        name=create+[dict(type='click',control='confirm-job')]
        modal,_=self.render('modal',name)
        self.assertFalse(modal['ui']['states'][modal['control_names'].index('job-0')]['disabled'])
        self.assertTrue(all(not modal['ui']['states'][modal['control_names'].index(f'job-{job}')]['disabled'] for job in [1,2,3,4,5]))
        blocked,_=self.render('blocked',name+[dict(type='click',control='back')])
        self.assertEqual(blocked['flow']['page'],'create')
        self.assertEqual(blocked['flow']['modal']['type'],'name')
        self.assertEqual(blocked['control_names'][blocked['ui']['focus']],'character-name')
        for count,focus in [(1,'dialog-ok'),(2,'dialog-cancel'),(3,'character-name')]:
            tabs,_=self.render(f'tab-{count}',name+[dict(type='key',key='Tab')]*count)
            self.assertEqual(tabs['control_names'][tabs['ui']['focus']],focus)

    def test_empty_caret_pixels_and_blink(self):
        """空文本在起点左一像素有同字体光标，眨眼只改变光标列；输入、删除后仍可见。"""
        setup=[dict(type='click',control='create-character'),dict(type='click',control='confirm-job')]
        on,visible=self.render('caret-on',setup)
        _,unfocused=self.render('caret-unfocused',setup+[dict(type='focus',control=None)])
        positions=[(at//3%WIDTH-INSET,at//3//WIDTH) for at,(a,b) in enumerate(zip(visible,unfocused)) if a!=b]
        self.assertTrue(positions,'empty focused field must have visible caret pixels')
        self.assertEqual({x for x,y in positions},{234})
        self.assertTrue(all(322<=y<334 for x,y in positions))
        _,hidden=self.render('caret-hidden',setup+[dict(type='tick',milliseconds=500)])
        self.assertEqual(unfocused,hidden)
        _,again=self.render('caret-again',setup+[dict(type='tick',milliseconds=1000)])
        self.assertEqual(visible,again)
        deleted,pixels=self.render('caret-delete',setup+[dict(type='text',text='A'),dict(type='key',key='Backspace')])
        self.assertEqual(deleted['ui']['states'][deleted['ui']['focus']]['editor']['text'],'')
        self.assertEqual(region(visible,(234,322,2,12)),region(pixels,(234,322,2,12)))

    def test_ime_enter_does_not_submit_uncommitted_name(self):
        """输入法预编辑的确认和取消先交给编辑框，不提前创建或关闭命名窗口。"""
        events=[dict(type='click',control='create-character'),dict(type='click',control='confirm-job'),dict(type='preedit',text='鬼',cursor=[3,3]),dict(type='key',key='Enter')]
        report,_=self.render('composing',events)
        self.assertEqual(report['flow']['modal']['type'],'name')
        self.assertEqual(report['ui']['states'][report['ui']['focus']]['editor']['preedit'],'鬼')
        cancelled,_=self.render('cancel-composition',events+[dict(type='key',key='Escape')])
        self.assertEqual(cancelled['flow']['modal']['type'],'name')
        self.assertEqual(cancelled['ui']['states'][cancelled['ui']['focus']]['editor']['preedit'],'')

    def test_selection_rest_animation_and_character_text(self):
        """从服务端创建默认鬼剑士，核对 Rest 九层及两行居中描边 COLORREF 文案。"""
        self.enterContext(mysql_database.database(self.folder/'characters.json'))
        process=subprocess.Popen([str(SERVER),'--listen','127.0.0.1:0','--database',str(self.folder/'characters.json')],cwd=ROOT,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,encoding='utf-8')
        peer=None
        try:
            address=json.loads(process.stdout.readline())['listening']
            host,port=address.rsplit(':',1)
            register_fixture((host,int(port)))
            peer=Peer((host,int(port)))
            peer.roster()
            self.assertEqual(peer.create('逐帧对照')[0],b'\1')
            report,pixels=self.render('rest',[dict(type='wait_server')],['--server',address,'--account','test'])
            names=report['control_names']
            layers=[p for n,p in zip(names,report['ui']['parameters']) if n.startswith('appearance-')]
            self.assertEqual(len(layers),9)
            self.assertTrue(all('/rest.ani/' in p['parameters']['path'] for p in layers))
            for label in ['character-name-0','character-level-0']:
                style=report['ui']['parameters'][names.index(label)]['parameters']
                self.assertEqual((style['width'],style['alignment'],style['outline'],style['rgba']),(120,1,True,[209,185,148,255]))
            reference=Reference()
            expected=reference.selection(actor=True)
            self.assertEqual(region(pixels,(56,54,129,147)),region(expected,(56,54,129,147)))
            for y,height in [(202,13),(215,13)]:
                gold=[x for yy in range(y,y+height) for x in range(62,178) if pixels[(yy*WIDTH+INSET+x)*3:(yy*WIDTH+INSET+x)*3+3]==bytes([209,185,148])]
                self.assertTrue(gold)
                self.assertLess(abs((min(gold)+max(gold))/2-119),3)
        finally:
            if peer:
                peer.close()
            process.terminate()
            process.wait(timeout=10)
            process.stdout.close()

    @unittest.skipUnless(os.name=='nt','native caret pixels require Windows')
    def test_native_empty_name_caret_blinks_after_create_click(self):
        """在本测试窗口实际点击创建后捕获空文本光标的明暗变化，不移动系统鼠标。"""
        from windows_capture import WindowsCapture
        probe=WindowsCapture()
        probe.bind(probe.user,'PostMessageW',w.BOOL,[w.HWND,w.UINT,w.WPARAM,w.LPARAM])
        probe.bind(probe.user,'GetCursorPos',w.BOOL,[ctypes.POINTER(w.POINT)])
        probe.bind(probe.user,'ClientToScreen',w.BOOL,[w.HWND,ctypes.POINTER(w.POINT)])
        events=self.folder/'window.events.json'
        events.write_text(json.dumps([dict(type='click',control='create-character')]),encoding='utf-8')
        log_path=self.folder/'window.log'
        with log_path.open('wb') as log:
            process=subprocess.Popen([str(CLIENT),'--characters','--offline','--events',str(events)],cwd=ROOT,stdout=log,stderr=log,creationflags=subprocess.CREATE_NO_WINDOW)
            try:
                hwnd=probe.wait(process)
                deadline=time.monotonic()+6
                while b'controls drawn;' not in log_path.read_bytes():
                    self.assertLess(time.monotonic(),deadline)
                    time.sleep(.01)
                x,y=INSET+398,343
                cursor=w.POINT();origin=w.POINT();outer=w.RECT()
                probe.user.GetCursorPos(ctypes.byref(cursor))
                probe.user.ClientToScreen(hwnd,ctypes.byref(origin))
                probe.user.GetWindowRect(hwnd,ctypes.byref(outer))
                probe.user.SetWindowPos(hwnd,None,cursor.x-x-(origin.x-outer.left),cursor.y-y-(origin.y-outer.top),0,0,0x0015)
                time.sleep(.05)
                point=x|(y<<16)
                for message,flags in [(0x200,0),(0x201,1),(0x200,1),(0x202,0)]:
                    probe.user.PostMessageW(hwnd,message,flags,point)
                seen=set()
                bright=None
                deadline=time.monotonic()+2
                while time.monotonic()<deadline:
                    width,height,pixels=probe.capture(hwnd)
                    self.assertEqual((width,height),SIZE)
                    state=any(pixels[(yy*WIDTH+INSET+234)*3:(yy*WIDTH+INSET+234)*3+3]==bytes([221,197,147]) for yy in range(322,334))
                    seen.add(state)
                    if state:
                        bright=pixels
                    time.sleep(.03)
                self.assertEqual(seen,{True,False},'actual empty editor must show and blink its text caret')
                diagnostic_png(ROOT/'artifacts/characters/native-name-caret.png',bright)
            finally:
                hwnd=probe.find(process.pid)
                if hwnd:
                    probe.user.PostMessageW(hwnd,0x10,0,0)
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.terminate();process.wait(timeout=5)


if __name__=='__main__':
    unittest.main()
