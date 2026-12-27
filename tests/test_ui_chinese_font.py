"""逐像素验证宋体九磅、简体中文覆盖和关闭抗锯齿的公共文字路径。"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import unittest
import test_ui_controls as controls
import test_ui_runtime as runtime
from reference_font import BitmapFont, outline_cache
from viewport import HEIGHT, INSET, WIDTH


class ChineseFontTests(unittest.TestCase):
    """用独立字体位图正文构造期望像素，覆盖空格、字距和缺字输入。"""

    @classmethod
    def setUpClass(cls):
        """核对已授权字体配置和打包字节摘要。"""
        controls.UiControlTests.setUpClass.__func__(cls)
        profile = json.loads((runtime.BUNDLE / 'ui-font.json').read_text(encoding='utf-8'))
        cls.record = profile['faces'][0]
        assert profile['monochrome'] is True
        assert (cls.record['family'], cls.record['pixel_size'], cls.record['face_index']) == ('SimSun', 12, 0)
        cls.font = BitmapFont(runtime.BUNDLE / cls.record['path'])
        assert hashlib.sha256(cls.font.raw).hexdigest() == cls.record['sha256']
        latin = profile['faces'][1]
        assert (latin['family'], latin['pixel_size'], latin['preferred_ranges']) == ('Dotum_Win7', 11, [[0, 127]])
        cls.latin = BitmapFont(runtime.BUNDLE / latin['path'], size=latin['pixel_size'])
        assert hashlib.sha256(cls.latin.raw).hexdigest() == latin['sha256']

    def setUp(self):
        """隔离素材副本、回放和截图。"""
        controls.UiControlTests.setUp(self)

    def test_source_bitmaps_and_spacing_without_antialiasing(self):
        """中文、标点与空格逐位一致，字形边缘不产生灰度混色。"""
        self.assert_source_bitmaps('地下城中文测试，。 地下城')

    def reference_width(self,value):
        """从原始点阵实际墨迹独立计算正文宽度。"""
        result=0
        for char in value:
            glyph=(self.latin if char.isascii() else self.font).glyph(char)
            result+=glyph['ink_width']+1+(2 if char=='1' else 0) if glyph['ink_width'] else glyph['advance']
        return result

    def draw_reference(self,expected,value,position,rgba=(255,255,255),outline=False):
        """先重建原版十六位缓存，再将每个缓存像素合成一次。"""
        pen=INSET+position[0]
        for char in value:
            glyph=(self.latin if char.isascii() else self.font).glyph(char);width=glyph['ink_width']
            cache=outline_cache(glyph) if outline else [[0xFFFF if v else 0 for v in row[glyph['ink_left']:glyph['ink_left']+width]] for row in glyph['mask']]
            for y,row in enumerate(cache):
                for x,word in enumerate(row):
                    xx,yy=pen+x-int(outline),position[1]+self.font.baseline-glyph['top']+y-int(outline)
                    if word and 0<=xx<WIDTH and 0<=yy<HEIGHT:
                        alpha=((word>>12)*17*(rgba[3] if len(rgba)==4 else 255)+127)//255
                        color=rgba[:3] if word==0xFFFF else (0,0,0)
                        at=xx*3;old=expected[yy][at:at+3]
                        expected[yy][at:at+3]=bytes((s*alpha+d*(255-alpha)+127)//255 for s,d in zip(color,old))
            pen+=width+1+(2 if char=='1' else 0) if width else glyph['advance']

    def assert_source_bitmaps(self, value,outline=False):
        """从原始字体位图独立构造整张期望画面，比较笔画、位置和字距。"""
        text = controls.control('text', [], [0, 600, 0, int(outline), 0, 1, 255, 255, 255], x=30, y=40)
        report = controls.UiControlTests.run_ui(self, text, [dict(type='set_text', control=0, text=value)], png=True)
        expected = [bytearray(bytes([39, 35, 43]) * WIDTH) for _ in range(HEIGHT)]
        self.draw_reference(expected,value,(30,40),outline=outline)
        self.assertEqual(report['_pixels'], [bytes(row) for row in expected])

    def test_cached_outline_and_plain_controls_do_not_share_style(self):
        """相邻控件分别开启和关闭描边；普通文字不能继承前一控件的黑边。"""
        value='中文Ab1 Lv.5';text='';events=[]
        expected=[bytearray(bytes([39,35,43])*WIDTH) for _ in range(HEIGHT)]
        for index,outline in enumerate([True,False,True]):
            position=(30,40+index*40)
            text+=controls.control('text',[],[0,600,0,int(outline),0,1,255,255,255],x=position[0],y=position[1],name=f'text-{index}')
            events.append(dict(type='set_text',control=index,text=value))
            self.draw_reference(expected,value,position,outline=outline)
        report=controls.UiControlTests.run_ui(self,text,events,png=True)
        self.assertEqual(report['_pixels'],[bytes(row) for row in expected])
        if capture:=os.environ.get('DNF_TEST_FONT_CAPTURE_DIR'):
            output=Path(capture)/'font-outline-plain.png'
            output.write_bytes((self.folder/f'{self.serial}.png').read_bytes())
            output.with_suffix('.json').write_text(json.dumps(dict(rows=['cached outline','plain','cached outline'],text=value,styles=report['parameters']),ensure_ascii=False,indent=2),encoding='utf-8')

    def test_source_cached_outline_contains_all_eight_neighbors(self):
        """开启的公共描边逐像素覆盖中文、数字和标点；邻域重叠仍为同一缓存颜色。"""
        self.assert_source_bitmaps('角色名 Lv.5 ABC 123',outline=True)

    def test_outline_overlap_has_one_quantized_alpha(self):
        """实心角点被多个邻点覆盖时仍只混合一次 C000，不能把黑边叠加到接近全黑。"""
        glyph=dict(ink_width=2,height=2,ink_left=0,mask=[[1,1],[1,1]])
        self.assertEqual(outline_cache(glyph),[[0xC000]*4,[0xC000,0xFFFF,0xFFFF,0xC000],
                                               [0xC000,0xFFFF,0xFFFF,0xC000],[0xC000]*4])
        self.assert_source_bitmaps('国田目中文ABC',outline=True)

    def test_cached_outline_obeys_text_opacity_and_bold(self):
        """描边和正文共用最终 RGBA；透明文字没有残留黑边，半透明正文下方不叠黑色。"""
        executable=runtime.CLIENT.parent/'examples'/('font_cache.exe' if os.name=='nt' else 'font_cache')
        output=self.folder/'font-cache.png'
        runtime.call(executable,output)
        expected=[bytearray(bytes.fromhex('51434d')*WIDTH) for _ in range(HEIGHT)]
        for index,(alpha,bold) in enumerate([(0,False),(64,False),(128,False),(255,False),(128,True),(255,True),(255,False),(255,True)]):
            for dx in range(2 if bold else 1):
                self.draw_reference(expected,'国田目ABC 123',(30+dx,40+index*40),(211,151,77,alpha),outline=True)
        self.assertEqual(runtime.png(output)[2],[bytes(row) for row in expected])
        if capture:=os.environ.get('DNF_TEST_FONT_CAPTURE_DIR'):
            (Path(capture)/'font-cache-alpha.png').write_bytes(output.read_bytes())

    def test_button_shadow_in_each_state(self):
        """文字按钮四态都保留独立纵向一像素阴影，按下时整体位移。"""
        value='Ab1文';text=controls.control('text button',[controls.COMMON],[12,13,14,15,5420])
        for state in range(4):
            events=[]
            if state in [1,2]:events.append(dict(type='pointer',x=25,y=25))
            if state==2:events.append(dict(type='mouse',down=True))
            if state==3:events.append(dict(type='disabled',control=0,value=True))
            baseline=controls.UiControlTests.run_ui(self,text,[dict(type='set_text',control=0,text='')]+events,png=True)
            report=controls.UiControlTests.run_ui(self,text,[dict(type='set_text',control=0,text=value)]+events,png=True)
            rect=report['hits'][0]['rect'];pressed=int(state==2)
            position=(rect[0]+max(0,rect[2]-self.reference_width(value))//2+1+pressed,rect[1]+max(0,rect[3]-self.font.height)//2+pressed)
            expected=[bytearray(row) for row in baseline['_pixels']]
            self.draw_reference(expected,value,(position[0],position[1]+1),(0,0,0))
            self.draw_reference(expected,value,position,[(221,197,141),(255,255,184),(255,255,184),(140,140,140)][state])
            self.assertEqual(report['_pixels'],[bytes(row) for row in expected],f'button state {state}')

    def test_list_shadow_and_edit_text_without_shadow(self):
        """列表条目有独立下移阴影；编辑正文保持原始无阴影点阵。"""
        value='Ab1文'
        for kind,integers,position,color,shadow in [('basic list box',[150,2,-1],(26,26),(221,197,147),True),('editbox',[0,150,17,20,0,5420],(20,20),(221,197,147),False)]:
            text=controls.control(kind,['without scroll bar'] if shadow else [''],integers)
            def events(value):
                """只改变正文，保留相同控件背景作为独立合成底图。"""
                return [dict(type='items',control=0,items=[value])] if shadow else [dict(type='set_text',control=0,text=value)]
            baseline=controls.UiControlTests.run_ui(self,text,events(''),png=True)
            report=controls.UiControlTests.run_ui(self,text,events(value),png=True)
            expected=[bytearray(row) for row in baseline['_pixels']]
            if shadow:self.draw_reference(expected,value,(position[0],position[1]+1),(0,0,0))
            self.draw_reference(expected,value,position,color)
            self.assertEqual(report['_pixels'],[bytes(row) for row in expected],kind)

    def test_ascii_uses_original_eleven_pixel_bitmaps(self):
        """全部可见 ASCII 与原包点阵逐像素一致，避免仅凭两色就漏掉变形笔画。"""
        self.assert_source_bitmaps(''.join(chr(code) for code in range(32, 127)))

    def test_mixed_chinese_and_ascii_share_baseline(self):
        """中英交错复用同一行基线，空格、数字和光标字符也走原包点阵。"""
        self.assert_source_bitmaps('中文AgimW 123 gj |测试 ABC')

    def test_chinese_input_survives_and_emoji_remains_invalid(self):
        """原字体缺少的简体字应保留，emoji 继续静默忽略，混合韩文仍由原包字体绘制。"""
        text = controls.control('editbox', [''], [0, 300, 17, 40, 300, 0])
        value = '中文测试😀 한글 ABC'
        report = controls.UiControlTests.run_ui(self, text, [dict(type='set_text', control=0, text=''),
                    dict(type='focus', control=0), dict(type='text', text=value)], png=True)
        self.assertEqual(report['states'][0]['editor']['text'], '中文测试 한글 ABC')


if __name__ == '__main__':
    unittest.main(verbosity=2)
