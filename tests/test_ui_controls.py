"""通过真实 Rust 公共接口及离屏回放验证所有 UI 控件的状态、交互和用法。"""
from __future__ import annotations
import json
import io
import struct
import os
import subprocess
import tempfile
import unittest
from pathlib import Path
import test_ui_runtime as runtime
from test_ui import record, reference
from viewport import INSET, SIZE, WIDTH
from reference_pvf import Archive, fixture
from test_pvf import call as pvf_call
from test_ani import pack, parameter, parameters, string
from reference_npk import read_index, parse_img, resolve, decode_pixels

ROOT=runtime.ROOT
CLIENT=runtime.CLIENT
EXAMPLE=CLIENT.parent/'examples'/('all_controls.exe' if os.name=='nt' else 'all_controls')
COMMON='interface/windowcommon.img'
DIGITS='interface/inputroomPassword/numbtn.img'


def control(kind,strings,integers,x=20,y=20,name='control'):
    """使用独立计数记录生成具名控件，避免依赖 Rust 序列化器造输入。"""
    return record(kind,strings,integers,name).replace('-19\n25',f'{x}\n{y}')


def click(x,y):
    """产生确定的按下及原处释放，不触碰用户桌面。"""
    return [dict(type='pointer',x=x,y=y),dict(type='mouse',down=True),dict(type='mouse',down=False)]


class UiControlTests(unittest.TestCase):
    """验证工厂、公共输入、变更事件、销毁和保存路径。"""
    @classmethod
    def setUpClass(cls):
        """共享原素材清单及只读 ANI 字节，所有测试写入独立目录。"""
        runtime.UiRuntimeTests.setUpClass.__func__(cls)
        cls.pvf=Archive.open(runtime.BUNDLE/'Script.pvf')

    def setUp(self):
        """隔离每项测试的可编辑 PVF、回放和 PNG 输出。"""
        self.temp=tempfile.TemporaryDirectory();self.addCleanup(self.temp.cleanup)
        self.folder=Path(self.temp.name);self.root=None;self.serial=0

    def run_ui(self,text,events=(),png=False,extra=(),ok=True):
        """从同一完整 PVF 接口加载构造 UI，经公开回放接口取得状态。"""
        if self.root is None:self.root=runtime.UiRuntimeTests.fixture_assets(self,text)
        self.serial+=1
        entries=[('test.ui',text.encode('cp949')),*runtime.ui_tables(self.pvf)]+[(entry if isinstance(entry,tuple) else (entry,self.pvf.read(entry))) for entry in extra]
        (self.root/'Script.pvf').write_bytes(fixture(entries,True))
        commands=self.folder/f'events-{self.serial}.json';commands.write_text(json.dumps(events,ensure_ascii=False),encoding='utf-8')
        output=self.folder/f'{self.serial}.png'
        args=['--assets',self.root,'--ui','test.ui','--events',commands]
        args+=['--screenshot',output] if png else ['--inspect']
        result=runtime.call(CLIENT,*args,ok=ok)
        if not ok:return result
        report=json.loads(result.stdout)
        if png:
            width, height, report['_pixels'] = runtime.png(output)
            self.assertEqual((width, height), SIZE)
        return report

    def test_public_example_creates_all_fifteen_types(self):
        """具名 Rust 构造器、全部公开 setter、序列化与真实绘制能直接使用。"""
        report=json.loads(runtime.call(EXAMPLE).stdout)
        self.assertEqual((report['controls'],report['drawn'],report['pending']),(15,15,[]))
        self.assertEqual(len({p['type'] for p in report['parameters']}),15)
        self.assertEqual(report['utf16_capacity']['text'],'A😀')
        self.assertEqual(report['utf16_capacity']['cursor'],2)
        self.assertEqual(report['states'][6]['value'],5)
        self.assertEqual(report['states'][14]['time'],[1,2,3])

    def test_native_tab_group_public_example(self):
        """独立可运行的原生页签示例通过公共 API 切页，旧页预编辑被取消。"""
        executable=EXAMPLE.with_name('native_tabs.exe' if os.name=='nt' else 'native_tabs')
        report=json.loads(runtime.call(executable).stdout)
        self.assertEqual(report['before']['tab_groups'][0]['selection'],0)
        self.assertEqual(report['after']['tab_groups'][0]['selection'],1)
        self.assertFalse(report['after']['states'][2]['visible'])
        self.assertTrue(report['after']['states'][3]['visible'])
        self.assertEqual(report['after']['states'][2]['editor']['preedit'],'')
        for spec in report['after']['parameters'][:2]:
            self.assertEqual(spec['parameters']['button']['frames'],[29,30,31,-1])

    @unittest.skipUnless(os.name=='nt','native example windows run on the current Windows host')
    def test_interactive_example_windows_present_and_exit(self):
        """通过共享窗口后端提交两个隐藏示例的一帧，验证入口可用且不操作用户桌面。"""
        for name in ('all_controls','native_tabs'):
            executable=EXAMPLE.with_name(name+'.exe')
            self.assertIn(b'example_window_smoke: presented 1 frame(s)',runtime.call(executable,'--window-smoke').stdout)

    def test_preview_wide_edges(self):
        """左右新增区域各放一个勾选框，验证负坐标和右侧坐标的点击、图像变化。"""
        positions = (-INSET + 20, WIDTH - INSET - 40)
        text = ''.join(control('basic check box', [], [0], x=x, y=20, name=str(i))
                       for i, x in enumerate(positions))
        before = self.run_ui(text, png=True)
        events = [event for x in positions for event in click(x+1, 21)]
        after = self.run_ui(text, events+[dict(type='pointer_leave')], png=True)
        self.assertEqual([s['checked'] for s in after['states']], [True, True])
        for x in positions:
            start = (x + INSET) * 3
            self.assertTrue(any(a[start:start+60] != b[start:start+60] for a, b in
                                zip(before['_pixels'][20:40], after['_pixels'][20:40])), x)

    def test_typed_parameters_and_exact_defaults(self):
        """所有可选参数按 EXE 默认值处理，文字对齐和选择序号保持不同语义。"""
        text=control('basic combo box',[],[],name='combo')+control('basic list box',[],[],x=300,name='list')
        report=self.run_ui(text)
        combo=report['parameters'][0]['parameters'];lst=report['parameters'][1]['parameters']
        self.assertEqual(combo,dict(list=dict(width=150,rows=10,alignment=0,scroll_bar=True,selection=100),editable=True,max_units=30))
        self.assertEqual(lst,dict(width=150,rows=10,alignment=0,scroll_bar=True,selection=100))
        text=control('basic combo box',['right suffix','center','without edit','without scroll bar'],[170,4,20,2])
        p=self.run_ui(text)['parameters'][0]['parameters']
        self.assertFalse(p['editable']);self.assertEqual(p['list']['alignment'],2)
        self.assertEqual((p['list']['rows'],p['list']['scroll_bar'],p['list']['selection']),(0,False,2))

    def test_number_sign_padding_alignment_and_clamping(self):
        """数字值超过位数时与边界值像素一致，负号、补零和右对齐各有实际输出。"""
        base=control('numberset',[DIGITS],[5,2,1,0,198,0],x=200)
        limit=self.run_ui(base,[dict(type='value',control=0,value=99)],png=True)
        clipped=self.run_ui(base,png=True)
        self.assertEqual(clipped['_pixels'],limit['_pixels'])
        negative=self.run_ui(base,[dict(type='value',control=0,value=-99)],png=True)
        self.assertNotEqual(negative['_pixels'],limit['_pixels'])
        padded=self.run_ui(control('numberset',[DIGITS],[5,2,1,0,3,1],x=200),png=True)
        normal=self.run_ui(base,[dict(type='value',control=0,value=3)],png=True)
        self.assertNotEqual(padded['_pixels'],normal['_pixels'])
        right=self.run_ui(control('numberset',[DIGITS],[5,2,1,2,3,0],x=200),png=True)
        self.assertNotEqual(right['_pixels'],normal['_pixels'])

    def test_edit_text_selection_copy_cut_paste_and_capacity(self):
        """键盘提交、选区替换及剪贴板回放共用 UTF-16 容量检查。"""
        text=control('editbox',[''],[0,150,17,6,0,5420])
        events=[dict(type='set_text',control=0,text='AB'),dict(type='focus',control=0),dict(type='text',text='한글'),
                dict(type='key',key='SelectAll'),dict(type='copy'),dict(type='cut'),dict(type='paste'),dict(type='text',text='123456')]
        report=self.run_ui(text,events)
        self.assertEqual(report['clipboard'],'AB한글')
        self.assertEqual(report['states'][0]['editor']['text'],'AB한글12')
        self.assertTrue(any(e['kind']['type']=='text_changed' for e in report['events']))
        events=[dict(type='set_text',control=0,text='ABCD'),dict(type='focus',control=0),dict(type='key',key='ArrowLeft',shift=True),dict(type='text',text='Z')]
        self.assertEqual(self.run_ui(text,events)['states'][0]['editor']['text'],'ABCZ')

    def test_ime_preedit_commit_and_focus_cancellation(self):
        """预编辑不提前写正文，提交一次写入，失去焦点取消预编辑。"""
        text=control('editbox',[''],[0,150,17,20,0,5420])
        base=[dict(type='set_text',control=0,text='AB'),dict(type='focus',control=0)]
        pre=base+[dict(type='preedit',text='한',cursor=[3,3])]
        before=self.run_ui(text,pre)['states'][0]['editor']
        self.assertEqual((before['text'],before['preedit'],before['preedit_cursor']),('AB','한',[3,3]))
        after=self.run_ui(text,pre+[dict(type='commit',text='한')])['states'][0]['editor']
        self.assertEqual((after['text'],after['preedit']),('AB한',''))
        canceled=self.run_ui(text,pre+[dict(type='window_focus',value=False)])
        self.assertIsNone(canceled['focus']);self.assertEqual(canceled['states'][0]['editor']['preedit'],'')
        middle=base+[dict(type='key',key='ArrowLeft',shift=True),dict(type='preedit',text='한',cursor=[3,3]),dict(type='key',key='Enter')]
        before=self.run_ui(text,middle)
        self.assertFalse(any(e['kind']['type']=='submitted' for e in before['events']))
        after=self.run_ui(text,middle+[dict(type='commit',text='한')])
        self.assertEqual(after['states'][0]['editor']['text'],'A한')

    def test_image_effects_match_independent_d3d_factors(self):
        """从原 IMG 独立解码像素，按 EXE 混合因子核对六种图像效果。"""
        for package in self.manifest['packages']:
            raw=(runtime.BUNDLE/package['output']).read_bytes()
            for entry in read_index(io.BytesIO(raw),len(raw),self.key):
                if entry['path'].lower()!='sprite/interface/windowcommon.img':continue
                data=raw[entry['offset']:entry['offset']+entry['bytes']];image=parse_img(data)
                _,frame=resolve(image,49);_,pixels=decode_pixels(data,image,49)
        self.assertEqual(frame['color'],15)
        source=[tuple(((v>>s)&15)*17 for s in (8,4,0,12)) for (v,) in struct.iter_unpack('<H',pixels)]
        samples=[(i,p) for i,p in enumerate(source) if p[3]>0]
        self.assertTrue(samples)
        dst=(39,35,43)
        for mode,name in enumerate(['NONE','DODGE','LINEARDODGE','DARK','XOR','MONOCHROME']):
            report=self.run_ui(control('image',[COMMON,name],[49,1]),png=True)
            for index,(r,g,b,a) in samples:
                expected=[]
                for s,d in zip((r,g,b),dst):
                    value=[(s*a+d*(255-a)+127)//255,(s*d+d*a+127)//255,(s*a+127)//255+d,
                           (s*(255-s)+d*(255-a)+127)//255,(s*(255-d)+127)//255,(d*(255-a)+127)//255][mode]
                    expected.append(min(255,value))
                x=INSET+20+frame['trim_x']+index%frame['width'];y=20+frame['trim_y']+index//frame['width']
                self.assertEqual(tuple(report['_pixels'][y][x*3:x*3+3]),tuple(expected),(mode,index))

    def test_animation_local_repeat_flags_finish_and_hidden_clock(self):
        """局部循环次数、首帧标记、结束通知及隐藏后继续计时有实际状态证据。"""
        first=parameters()+pack('hh2i',0,49,0,0)+parameters(parameter(12,pack('i',10)),parameter(23,pack('i',7)),parameter(25))
        second=parameters()+pack('hh2i',0,50,0,0)+parameters(parameter(12,pack('i',10)),parameter(23,pack('i',9)),parameter(26,pack('h',2)))
        raw=pack('hh',2,1)+string(COMMON.encode())+parameters()+first+second
        path='ui/test/local.ani';text=control('animation',[path],[])
        base=self.run_ui(text,extra=[(path,raw)])
        self.assertEqual(base['states'][0]['animation']['flag'],7)
        active=self.run_ui(text,[dict(type='tick',milliseconds=59)],extra=[(path,raw)])
        self.assertFalse(active['states'][0]['animation']['finished'])
        done=self.run_ui(text,[dict(type='visible',control=0,value=False),dict(type='tick',milliseconds=60)],extra=[(path,raw)])
        self.assertTrue(done['states'][0]['animation']['finished'])
        self.assertEqual(sum(e['kind']['type']=='animation_finished' for e in done['events']),1)
        self.assertEqual(done['states'][0]['animation']['flag'],9)

    def test_editor_mouse_drag_password_and_read_only(self):
        """鼠标按字体字距拖选，密码框禁止复制，禁用和只读阻止输入。"""
        text=control('editbox',[''],[0,150,17,20,0,5420])
        events=[dict(type='set_text',control=0,text='ABCDE'),dict(type='pointer',x=20,y=21),dict(type='mouse',down=True),
                dict(type='pointer',x=160,y=21),dict(type='mouse',down=False),dict(type='copy')]
        report=self.run_ui(text,events)
        self.assertEqual(report['clipboard'],'ABCDE')
        read_only=events+[dict(type='edit_mode',control=0,read_only=True),dict(type='text',text='Z'),dict(type='key',key='Backspace')]
        self.assertEqual(self.run_ui(text,read_only)['states'][0]['editor']['text'],'ABCDE')
        hidden=events+[dict(type='edit_mode',control=0,password=True),dict(type='clipboard',text='sentinel'),dict(type='copy')]
        self.assertEqual(self.run_ui(text,hidden)['clipboard'],'sentinel')

    def test_list_selection_disabled_items_keyboard_and_wheel(self):
        """列表键盘跳过禁用行，滚轮改变滚动位置而非选择。"""
        text=control('basic list box',[],[150,2,-1])
        items=['A',dict(text='B',enabled=False),'C','D','E']
        setup=[dict(type='items',control=0,items=items),dict(type='focus',control=0)]
        report=self.run_ui(text,setup+[dict(type='key',key='ArrowDown'),dict(type='key',key='ArrowDown')])
        self.assertEqual((report['states'][0]['selection'],report['states'][0]['scroll']),(2,1))
        report=self.run_ui(text,setup+[dict(type='select',control=0,value=0)]+click(30,40))
        self.assertEqual(report['states'][0]['selection'],0)
        report=self.run_ui(text,setup+[dict(type='select',control=0,value=0),dict(type='pointer',x=30,y=25),dict(type='wheel',lines=-3)])
        self.assertEqual((report['states'][0]['scroll'],report['states'][0]['selection']),(3,0))

    def test_list_and_combo_use_original_row_images(self):
        """独立解压原118..121帧，逐像素核对列表和下拉的常态、高亮与空列表背景。"""
        for package in self.manifest['packages']:
            raw=(runtime.BUNDLE/package['output']).read_bytes()
            for entry in read_index(io.BytesIO(raw),len(raw),self.key):
                if entry['path'].lower()=='sprite/interface/windowcommon.img':
                    body=raw[entry['offset']:entry['offset']+entry['bytes']]
                    image=parse_img(body)
        skins={}
        for number in (118,119,120,121):
            _,metadata=resolve(image,number)
            _,pixels=decode_pixels(body,image,number)
            self.assertEqual(metadata['color'],14)
            rgba=[]
            for (value,) in struct.iter_unpack('<H',pixels):
                rgb=tuple(((value>>shift)&31)*8+(((value>>shift)&31)>>2) for shift in (10,5,0))
                rgba.append((*rgb,255 if value&0x8000 else 0))
            skins[number]=(metadata['width'],rgba)

        def expected(highlight,x,y):
            """按EXE每行横向调用的帧和顺序，独立取样像素，不使用Rust拼接代码。"""
            frame,column=(118,0) if not highlight else ((119,x) if x<2 else ((121,x-148) if x>=148 else (120,0)))
            width,data=skins[frame];r,g,b,a=data[y*width+column]
            return tuple((channel*a+background*(255-a)+127)//255 for channel,background in zip((r,g,b),(39,35,43)))

        list_ui=control('basic list box',['without scroll bar'],[150,2,-1])
        items=[dict(type='items',control=0,items=['',''])]
        normal=self.run_ui(list_ui,items,png=True)
        selected=self.run_ui(list_ui,items+[dict(type='select',control=0,value=0)],png=True)
        hovered=self.run_ui(list_ui,items+[dict(type='pointer',x=30,y=25)],png=True)
        combo_ui=control('basic combo box',['without edit','without scroll bar'],[150,2,20,-1])
        combo=self.run_ui(combo_ui,items+click(25,25)+[dict(type='pointer',x=0,y=0)],png=True)
        for report,origin,highlight in ((normal,23,False),(selected,23,True),(hovered,23,True),(combo,39,False)):
            for y in range(16):
                for x in range(150):
                    self.assertEqual(tuple(report['_pixels'][origin+y][(INSET+21+x)*3:(INSET+22+x)*3]),expected(highlight,x,y),(origin,highlight,x,y))
        self.assertEqual(normal['hits'][0]['rect'],[21,23,150,16])
        empty=self.run_ui(list_ui,png=True)
        self.assertTrue(all(row==bytes([39,35,43])*WIDTH for row in empty['_pixels']))

    def test_combo_popup_capture_and_editable_text(self):
        """弹出列表在其他控件上方命中，选择不误触后面的按钮。"""
        text=control('basic combo box',['without edit'],[150,2,10,-1])+control('button',[COMMON],[12,13,14,15],x=20,y=40,name='behind')
        setup=[dict(type='items',control=0,items=['A','B','C'])]
        report=self.run_ui(text,setup+click(25,25)+click(25,55))
        self.assertEqual(report['states'][0]['selection'],1)
        self.assertFalse(any(e['control']==1 and e['kind']['type']=='clicked' for e in report['events']))
        editable=control('basic combo box',['with edit'],[150,2,10,-1])
        report=self.run_ui(editable,setup+[dict(type='focus',control=0),dict(type='text',text='hello')])
        self.assertEqual(report['states'][0]['editor']['text'],'hello')

    def test_combo_arrow_official_position_and_hit_bounds(self):
        """原帧宽决定箭头右对齐，纵向加二，移动和调整宽度后命中与像素同步。"""
        text=control('basic combo box',['without edit'],[150,2,10,-1],x=40,y=50)
        setup=[dict(type='items',control=0,items=['A','B','C'])]
        report=self.run_ui(text,setup,png=True)
        arrow=[h for h in report['hits'] if h['action']['type']=='combo' and h['part']!=0]
        self.assertEqual([h['rect'] for h in arrow],[[173,52,17,16]])
        # B92070 的完整边框覆盖按钮所在右端；旧实现这里没有边框。
        background=bytes([39,35,43])
        pixels=report['_pixels']
        self.assertNotEqual(pixels[51][(INSET+189)*3:(INSET+190)*3],background)
        self.assertNotEqual(pixels[68][(INSET+189)*3:(INSET+190)*3],background)
        # B9316C按箭头画布高定位下拉对象，B946A0再把首行向下偏移3；不是沿用箭头y+2。
        opened=self.run_ui(text,setup+click(180,55))
        self.assertEqual(min(h['rect'][1] for h in opened['hits'] if h['action']['type']=='list_row'),69)
        moved=setup+[dict(type='position',control=0,x=80,y=90),dict(type='size',control=0,width=200,height=20)]
        hit=self.run_ui(text,moved)['hits'][-1]
        self.assertEqual(hit['rect'],[263,92,17,16])
        # with edit 分支仅创建完整宽度的编辑框，不追加另一种控件的箭头。
        edited=self.run_ui(control('basic combo box',['with edit'],[150,2,10,-1]),setup)
        self.assertEqual([(h['action'],h['rect']) for h in edited['hits']],[({'type':'edit'},[20,20,150,14])])

    def test_resized_list_uses_visible_rows_for_scroll_and_selection(self):
        """缩短列表后仍能导航到末项，可见行、滚动范围及命中不脱节。"""
        text=control('basic list box',[],[150,5,-1])
        setup=[dict(type='items',control=0,items=['A','B','C','D','E']),dict(type='size',control=0,width=150,height=32),dict(type='focus',control=0)]
        report=self.run_ui(text,setup+[dict(type='select',control=0,value=4)])
        self.assertEqual(report['states'][0]['scroll'],3)
        self.assertTrue(any(h['part']==4 and h['action']['type']=='list_row' for h in report['hits']))

    def test_radio_original_skin_mouse_keyboard_and_mutual_exclusion(self):
        """原 PVF 单选组素材的三项可点击互斥，方向键切换，禁用后保持原选择。"""
        args=[3]+sum(([18,18,19,20,x,0] for x in (0,44,88)),[])+[0]
        text=control('radiobutton',['interface/chatting/chatting2.img'],args)
        before=self.run_ui(text,png=True)
        after=self.run_ui(text,click(110,25),png=True)
        self.assertEqual((before['states'][0]['selection'],after['states'][0]['selection']),(0,2))
        self.assertNotEqual(before['_pixels'],after['_pixels'])
        self.assertEqual([h['part'] for h in after['hits']],[0,1,2])
        left=self.run_ui(text,click(110,25)+[dict(type='key',key='ArrowLeft')])
        self.assertEqual(left['states'][0]['selection'],1)
        frozen=self.run_ui(text,[dict(type='disabled',control=0,value=True)]+click(110,25))
        self.assertEqual(frozen['states'][0]['selection'],0)

    def test_native_tab_group_switch_visibility_focus_move_and_destroy(self):
        """原生页签通过代码创建，切页恢复各成员原隐藏标志并取消旧页输入。"""
        text=control('button',[COMMON],[12,13,14,15],name='tab-a')+control('button',[COMMON],[12,13,14,15],x=80,name='tab-b')
        text+=control('editbox',[''],[0,150,17,20,0,5420],y=70,name='page-a')+control('basic check box',[],[0],x=200,y=70,name='page-a-hidden')
        text+=control('editbox',[''],[0,150,17,20,0,5420],y=100,name='page-b')
        setup=[dict(type='visible',control='page-a-hidden',value=False),dict(type='tab_group',tabs=[dict(button='tab-a',controls=['page-a','page-a-hidden']),dict(button='tab-b',controls=['page-b'])])]
        base=self.run_ui(text,setup)
        self.assertEqual([s['visible'] for s in base['states']],[True,True,True,False,False])
        switched=self.run_ui(text,setup+[dict(type='focus',control='page-a'),dict(type='preedit',text='한')]+click(85,25))
        self.assertEqual(switched['tab_groups'][0]['selection'],1)
        self.assertEqual([s['visible'] for s in switched['states']],[True,True,False,False,True])
        self.assertEqual(switched['states'][2]['editor']['preedit'],'')
        self.assertEqual([s['tab_selected'] for s in switched['states'][:2]],[False,True])
        restored=self.run_ui(text,setup+click(85,25)+[dict(type='tab_select',group=0,value=0)])
        self.assertEqual([s['visible'] for s in restored['states']],[True,True,True,False,False])
        moved=self.run_ui(text,setup+[dict(type='tab_move',group=0,x=120,y=120)])
        self.assertEqual(moved['states'][4]['position'],[120,200])
        hidden=self.run_ui(text,setup+[dict(type='tab_visible',group=0,value=False),dict(type='tab_select',group=0,value=1)])
        self.assertTrue(all(not s['visible'] for s in hidden['states']))
        destroyed=self.run_ui(text,setup+[dict(type='tab_destroy',group=0)])
        self.assertEqual([s['alive'] for s in destroyed['states']],[False,False,True,True,True])
        self.assertFalse(destroyed['tab_groups'][0]['alive'])
        self.run_ui(text,setup+[dict(type='tab_select',group=0,value=2)],ok=False)
        self.run_ui(text,setup+[dict(type='destroy',control='tab-a')],ok=False)

    def test_scroll_arrows_drag_range_and_disabled(self):
        """滚动最大值、箭头、鼠标捕获和拖动在同一范围内工作。"""
        text=control('vscroll',[COMMON,COMMON],[16,17,18,18,22,23,24,24,28,20,10])
        setup=[dict(type='size',control=0,width=9,height=120)]
        down=self.run_ui(text,setup+click(22,133))
        self.assertEqual(down['states'][0]['value'],1)
        dragged=self.run_ui(text,setup+[dict(type='pointer',x=22,y=33),dict(type='mouse',down=True),dict(type='pointer',x=22,y=1000),dict(type='mouse',down=False)])
        self.assertEqual(dragged['states'][0]['value'],10)
        limited=self.run_ui(text,setup+[dict(type='value',control=0,value=8),dict(type='range',control=0,value=3)])
        self.assertEqual(limited['states'][0]['value'],3)
        disabled=self.run_ui(text,setup+[dict(type='disabled',control=0,value=True)]+click(22,133))
        self.assertEqual(disabled['states'][0]['value'],0)

    def test_animation_delay_loop_interpolation_pause_and_seek(self):
        """实际 UI ANI 的帧边界、循环、插值和实例暂停可确定性重放。"""
        path='ui/expertjob/new2readyequipmenteffect.ani';text=control('animation',[path],[],x=100,y=100)
        zero=self.run_ui(text,extra=[path],png=True)
        middle=self.run_ui(text,[dict(type='tick',milliseconds=125)],extra=[path],png=True)
        self.assertEqual(middle['states'][0]['animation']['frame'],0)
        self.assertNotEqual(zero['_pixels'],middle['_pixels'])
        boundary=self.run_ui(text,[dict(type='tick',milliseconds=250)],extra=[path])
        self.assertEqual(boundary['states'][0]['animation']['frame'],1)
        loop=self.run_ui(text,[dict(type='tick',milliseconds=1000)],extra=[path])
        self.assertEqual((loop['states'][0]['animation']['frame'],loop['states'][0]['animation']['loops']),(0,1))
        paused=self.run_ui(text,[dict(type='play',control=0,playing=False),dict(type='tick',milliseconds=800),dict(type='seek',control=0,frame=2)],extra=[path])
        self.assertEqual((paused['states'][0]['animation']['frame'],paused['states'][0]['animation']['elapsed_ms']),(2,0))

    def test_time_is_explicit_three_part_display(self):
        """time 封装显示三个数值，推进 UI 动画时间不暗中修改时间显示。"""
        text=control('time',[DIGITS],[5,2,1,0,0,1,2,2,5],x=200,y=100)
        report=self.run_ui(text,[dict(type='time',control=0,hours=1,minutes=2,seconds=3),dict(type='tick',milliseconds=90000)])
        self.assertTrue(report['states'][0]['visible'])
        self.assertEqual(report['states'][0]['time'],[1,2,3])

    def test_tab_visibility_lifecycle_and_stable_ids(self):
        """隐藏和析构取消输入，Tab 跳过不可用控件，新增控件不复用悬空句柄。"""
        text=control('basic check box',[],[0],name='first')+control('basic check box',[],[0],x=70,name='second')
        events=[dict(type='key',key='Tab'),dict(type='disabled',control=1,value=True),dict(type='key',key='Tab'),dict(type='key',key='Space')]
        report=self.run_ui(text,events)
        self.assertEqual(report['focus'],0);self.assertTrue(report['states'][0]['checked'])
        added=control('basic check box',[],[1],name='new')
        report=self.run_ui(text,[dict(type='destroy',control=0),dict(type='add',script=added)])
        self.assertFalse(report['states'][0]['alive']);self.assertEqual(len(report['states']),3);self.assertTrue(report['states'][2]['checked'])
        self.run_ui(text,[dict(type='destroy',control=0),dict(type='checked',control=0,value=True)],ok=False)

    def test_duplicate_names_and_invalid_operations_fail_explicitly(self):
        """重复名称、无效 setter 和越界选择明确失败，不产生 panic。"""
        text=control('basic check box',[],[0])+control('basic check box',[],[0],x=70)
        self.run_ui(text,[dict(type='checked',control='control',value=True)],ok=False)
        self.run_ui(text,[dict(type='value',control=0,value=5)],ok=False)
        self.run_ui(control('basic list box',[],[]),[dict(type='select',control=0,value=999)],ok=False)

    def test_ui_reencode_preserves_all_fields_and_encoding(self):
        """UI 重新编码后全部具名记录不丢字段，CP949、UTF-8 和两种 UTF-16 均往返。"""
        text=control('button',[COMMON,'extra'],[12,13,14,15,888],name='한글')
        encodings=[text.encode('cp949'),b'\xef\xbb\xbf'+text.encode(),b'\xff\xfe'+text.encode('utf-16le'),b'\xfe\xff'+text.encode('utf-16be')]
        for i,raw in enumerate(encodings):
            pvf=self.folder/f'{i}.pvf';pvf.write_bytes(fixture([('test.ui',raw)],True));out=self.folder/f'{i}.ui'
            before=json.loads(pvf_call('ui',pvf,'test.ui').stdout)
            pvf_call('ui-reencode',pvf,'test.ui',out)
            rewritten=self.folder/f'{i}-after.pvf';rewritten.write_bytes(fixture([('test.ui',out.read_bytes())],True))
            after=json.loads(pvf_call('ui',rewritten,'test.ui').stdout)
            self.assertEqual(before['encoding'],after['encoding'])
            for a,b in zip(before['controls'],after['controls'],strict=True):
                for key in ['kind','type_name','name','position','strings','integers']:self.assertEqual(a[key],b[key])
            pvf_call('ui-reencode',pvf,'test.ui',out,ok=False)


if __name__=='__main__':unittest.main(verbosity=2)
