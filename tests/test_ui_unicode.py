"""通过真实编辑与绘制路径验证缺失字形静默忽略，避免 emoji 输入导致退出。"""
from __future__ import annotations

import unittest
import test_ui_controls as controls


class UnicodeInputTests(unittest.TestCase):
    """覆盖键入、粘贴、输入法、选区和容量边界，而非只检查字体字符表。"""

    @classmethod
    def setUpClass(cls):
        """复用原始素材和独立 PVF 构造环境。"""
        controls.UiControlTests.setUpClass.__func__(cls)

    def setUp(self):
        """为每项回放创建隔离资源与输出目录。"""
        controls.UiControlTests.setUp(self)

    def run_editor(self, events, combo=False):
        """通过同一平台输入入口回放并要求最终像素成功绘制。"""
        text = (controls.control('basic combo box', ['with edit'], [150, 2, 20, -1]) if combo else
                controls.control('editbox', [''], [0, 150, 17, 20, 0, 0]))
        return controls.UiControlTests.run_ui(self, text, [dict(type='focus', control=0),
                                                         dict(type='set_text', control=0, text='')] + events, png=True)

    def test_typing_paste_and_editable_combo_ignore_missing_glyphs(self):
        """混合输入保留有效正文，emoji 不占容量、不产生错误并能继续键入。"""
        for combo in (False, True):
            with self.subTest(combo=combo):
                report = self.run_editor([
                    dict(type='text', text='A😀B🦀C'),
                    dict(type='clipboard', text='D😀E'), dict(type='paste'),
                    dict(type='text', text='F'),
                ], combo)
                self.assertEqual(report['states'][0]['editor']['text'], 'ABCDEF')
                self.assertEqual(report['states'][0]['editor']['cursor'], 6)
                self.assertTrue(all('😀' not in str(event) for event in report['events']))

    def test_invalid_only_commit_preserves_selection(self):
        """全无效提交不会替换或删除已经选中的有效正文。"""
        report = self.run_editor([dict(type='text', text='keep'), dict(type='key', key='SelectAll'),
                                  dict(type='text', text='😀🦀')])
        editor = report['states'][0]['editor']
        self.assertEqual(editor['text'], 'keep')
        self.assertEqual({editor['anchor'], editor['cursor']}, {0, 4})
        changed = [event for event in report['events'] if event['kind']['type'] == 'text_changed']
        self.assertEqual([event['kind']['value'] for event in changed], ['', 'keep'])

    def test_preedit_filters_missing_glyph_and_remaps_byte_cursor(self):
        """预编辑过滤后游标按 UTF-8 字节重新映射，确认与取消都不会进入缺字绘制。"""
        events = [dict(type='text', text='old'), dict(type='key', key='SelectAll'),
                  dict(type='preedit', text='A😀한', cursor=[5, 8])]
        report = self.run_editor(events)
        editor = report['states'][0]['editor']
        self.assertEqual(editor['text'], 'old')
        self.assertEqual(editor['preedit'], 'A한')
        self.assertEqual(editor['preedit_cursor'], [1, 4])
        committed = self.run_editor(events + [dict(type='text', text='A😀한')])
        self.assertEqual(committed['states'][0]['editor']['text'], 'A한')
        self.assertEqual(committed['states'][0]['editor']['preedit'], '')
        cleared = self.run_editor(events + [dict(type='preedit', text='😀', cursor=[0, 4])])
        self.assertEqual(cleared['states'][0]['editor']['preedit'], '')
        self.assertEqual(cleared['states'][0]['editor']['text'], 'old')

    def test_invalid_characters_do_not_consume_capacity(self):
        """缺字出现在容量边界之前时，后续有效字仍能提交到最后一个容量位置。"""
        report = self.run_editor([dict(type='text', text='A' * 19 + '😀B'),
                                  dict(type='text', text='C')])
        editor = report['states'][0]['editor']
        self.assertEqual(editor['text'], 'A' * 19 + 'B')
        self.assertEqual(editor['cursor'], 20)


if __name__ == '__main__':
    unittest.main(verbosity=2)
