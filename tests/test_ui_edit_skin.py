"""用独立 NPK 像素核对 CNEdit 三段皮肤，并保留 PVF 编辑框单图背景语义。"""
from __future__ import annotations

import io
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import unittest

from reference_npk import read_index, parse_img, resolve, decode_pixels
from reference_pvf import fixture
from test_ui import record
import test_ui_runtime as runtime
from reference_font import BitmapFont
from viewport import INSET, SIZE


class EditSkinTests(unittest.TestCase):
    """比较实际示例与原帧合成，不依赖 Rust 的背景绘制函数生成预期。"""

    @classmethod
    def setUpClass(cls):
        """从当前打包素材取得只读清单与独立原图，不修改来源客户端。"""
        runtime.UiRuntimeTests.setUpClass.__func__(cls)
        cls.common = None
        for package in cls.manifest['packages']:
            raw = (runtime.BUNDLE / package['output']).read_bytes()
            for entry in read_index(io.BytesIO(raw), len(raw), cls.key):
                if entry['path'].lower() == 'sprite/interface/windowcommon.img':
                    cls.common = raw[entry['offset']:entry['offset'] + entry['bytes']]
        assert cls.common is not None
        cls.image = parse_img(cls.common)

    def setUp(self):
        """隔离各项测试输出和合成 PVF，不依赖历史 artifacts。"""
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.folder = Path(self.temp.name)

    def sprite(self, number):
        """按实际磁盘颜色 15 独立解码三段背景的 RGBA 像素。"""
        _, frame = resolve(self.image, number)
        _, raw = decode_pixels(self.common, self.image, number)
        self.assertEqual(frame['color'], 15)
        pixels = [tuple(((value >> shift) & 15) * 17 for shift in (8, 4, 0, 12))
                  for (value,) in struct.iter_unpack('<H', raw)]
        return frame, pixels

    def background(self, x, y, width, font_height, canvas_size):
        """按固定 EXE 三段坐标逐张合成，保留原图高度和 IMG 裁剪偏移。"""
        self.assertEqual(canvas_size, SIZE)
        cw, ch = canvas_size
        pixels = [tuple([39, 35, 43])] * (cw * ch)
        left, middle, right = [self.sprite(frame) for frame in (63, 64, 65)]
        top = y - ((middle[0]['height'] - font_height) // 2 + 1)

        def blit(sprite, origin):
            """独立使用直通 Alpha 混合，不调用 Rust 的 sprite 或 tile。"""
            frame, source = sprite
            for index, rgba in enumerate(source):
                xx = origin[0] + frame['trim_x'] + index % frame['width']
                yy = origin[1] + frame['trim_y'] + index // frame['width']
                if 0 <= xx < cw and 0 <= yy < ch:
                    old = pixels[yy * cw + xx]
                    alpha = rgba[3]
                    pixels[yy * cw + xx] = tuple((value * alpha + dst * (255 - alpha) + 127) // 255
                                                for value, dst in zip(rgba[:3], old))

        blit(left, (x - left[0]['width'] - 3, top))
        for xx in range(x - 3, x + width):
            blit(middle, (xx, top))
        blit(right, (x + width, top))
        return pixels

    def test_all_controls_edit_has_native_three_part_border(self):
        """示例为普通编辑框显式启用原三帧，外围全部像素与独立合成完全一致。"""
        example = runtime.CLIENT.parent / 'examples' / ('all_controls.exe' if os.name == 'nt' else 'all_controls')
        output = self.folder / 'all.png'
        report = json.loads(runtime.call(example, output).stdout)
        # 独立读取已登记 TTC 字面的行高度量，不把旧默认字体或固定字号作为期望。
        profile = self.font_profile['faces'][0]
        metrics = BitmapFont(runtime.BUNDLE / profile['path'], profile['face_index'], profile['pixel_size'])
        self.assertEqual(report['edit_font_height'], metrics.height)
        self.assertEqual(report['states'][5]['edit_skin'], dict(path='interface/windowcommon.img', frames=[63, 64, 65]))
        self.assertIsNone(report['parameters'][5]['parameters']['background'])
        width, height, rows = runtime.png(output)
        expected = self.background(INSET + 200, 130, 140, report['edit_font_height'], (width, height))
        for yy in range(123, 155):
            for xx in range(INSET + 190, INSET + 350):
                if 200 <= xx - INSET < 340 and 130 <= yy < 147:
                    continue  # 正文字形和光标由其他检查覆盖，这里独立核对背景边界。
                self.assertEqual(tuple(rows[yy][xx * 3:xx * 3 + 3]), expected[yy * width + xx], (xx, yy))

    def test_editable_combo_reuses_native_skin_without_vertical_stretch(self):
        """编辑型组合框的空正文允许比较背景全部像素，控件高度不改变原图高度。"""
        text = record('basic combo box', ['with edit'], [140, 3, 30, -1]).replace('-19\n25', '200\n130')
        root = runtime.UiRuntimeTests.fixture_assets(self, text)
        _, (width, height, rows) = runtime.UiRuntimeTests.render(self, root)
        example = runtime.CLIENT.parent / 'examples' / ('all_controls.exe' if os.name == 'nt' else 'all_controls')
        font_height = json.loads(runtime.call(example).stdout)['edit_font_height']
        expected = self.background(INSET + 200, 130, 140, font_height, (width, height))
        for yy in range(123, 155):
            for xx in range(INSET + 190, INSET + 350):
                self.assertEqual(tuple(rows[yy][xx * 3:xx * 3 + 3]), expected[yy * width + xx], (xx, yy))

    def test_pvf_single_image_background_remains_single_image(self):
        """普通 PVF 编辑框的一个帧号只画该帧，不将其扩展为相邻三帧。"""
        text = record('editbox', ['interface/windowcommon.img'], [63, 140, 17, 30, 0, 0]).replace('-19\n25', '200\n130')
        root = runtime.UiRuntimeTests.fixture_assets(self, text)
        edit, (_, _, edit_rows) = runtime.UiRuntimeTests.render(self, root, [dict(type='set_text', control=0, text='')])
        self.assertIsNone(edit['states'][0]['edit_skin'])
        image = record('image', ['interface/windowcommon.img'], [63]).replace('-19\n25', '200\n130')
        tables = runtime.ui_tables(runtime.PvfArchive.open(root / 'Script.pvf'))
        (root / 'Script.pvf').write_bytes(fixture([('test.ui', image.encode('cp949')), *tables], True))
        _, (_, _, image_rows) = runtime.UiRuntimeTests.render(self, root)
        self.assertEqual(edit_rows, image_rows)

    def test_text_caret_selection_and_preedit_stay_inside_same_line(self):
        """检查边框内部正文、光标、选区和预编辑；控件变高时它们仍使用同一字体行框。"""
        text = record('editbox', [''], [0, 140, 17, 30, 140, 0]).replace('-19\n25', '200\n130')
        root = runtime.UiRuntimeTests.fixture_assets(self, text)
        setup = [dict(type='edit_skin', control=0,
                      skin=dict(path='interface/windowcommon.img', frames=[63, 64, 65])),
                 dict(type='set_text', control=0, text='')]
        _, (_, _, empty) = runtime.UiRuntimeTests.render(self, root, setup)
        expected_focus = None
        for control_height in (17, 30):
            with self.subTest(control_height=control_height):
                body = setup + [dict(type='size', control=0, width=140, height=control_height),
                                dict(type='set_text', control=0, text='DNF 60 gj한')]
                focused = body + [dict(type='focus', control=0)]
                _, (_, _, unfocused_rows) = runtime.UiRuntimeTests.render(self, root, body)
                _, (_, _, focused_rows) = runtime.UiRuntimeTests.render(self, root, focused)
                _, (_, _, selected_rows) = runtime.UiRuntimeTests.render(
                    self, root, focused + [dict(type='key', key='SelectAll')])
                _, (_, _, preedit_rows) = runtime.UiRuntimeTests.render(
                    self, root, focused + [dict(type='preedit', text='한', cursor=[3, 3])])
                for mode, before, after in [('text', empty, unfocused_rows),
                                             ('caret', unfocused_rows, focused_rows),
                                             ('selection', focused_rows, selected_rows),
                                             ('preedit', focused_rows, preedit_rows)]:
                    changed = [yy for yy in range(115, 170)
                               if before[yy][(INSET+190)*3:(INSET+350)*3] != after[yy][(INSET+190)*3:(INSET+350)*3]]
                    self.assertTrue(changed, mode)
                    self.assertGreaterEqual(min(changed), 130, mode)
                    self.assertLessEqual(max(changed), 141, mode)
                if expected_focus is None:
                    expected_focus = focused_rows
                else:
                    self.assertEqual(focused_rows, expected_focus)


if __name__ == '__main__':
    unittest.main(verbosity=2)
