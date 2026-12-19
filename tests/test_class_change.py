"""转职与觉醒的最终交付，实际频道和离屏客户端。"""
import os
import unittest

import test_career_dungeons as career
from test_npc import ENTER, click
from test_characters import ROOT


class ClassChange(unittest.TestCase):
    """仅在临时库预置最终任务达成，职业变化必须经 G.S.D 交付。"""
    fixture = career.CareerDungeons
    setUp, start, stop = fixture.setUp, fixture.start, fixture.stop
    peer, ui, create, tearDown = fixture.peer, fixture.ui, fixture.create, fixture.tearDown

    def hand_in(self, quest):
        """截图记录等待、通知、结果及关闭，检查重复登录不会再触发。"""
        awake = quest == 977
        done = (101, 102, 201, 202, 203, 804, 805, 864)
        if awake:
            done += (806, *range(971, 977))
        self.create(active=((quest, 0),), done=done)
        if awake:
            with self.db as db:
                db.execute("UPDATE characters SET level=48,grow_type=1")
                db.execute("UPDATE character_progress SET experience=?,sp_awarded_level=48",
                           (career.source()[-1][46],))

        def save(name):
            """按需保留客户端原始截图，默认随临时库清理。"""
            return dict(type='checkpoint', name=name, screenshot=str(self.root/f'{quest}-{name}.png'))

        def button(name):
            """用控件命中位置执行一次按下与释放。"""
            return dict(type='click', control=name)

        def tick(ms):
            """推进城镇自身时钟。"""
            return dict(type='tick', milliseconds=ms)

        events = ENTER + career.enter_street() + career.walk('Down', 550) + career.walk('Right', 2700)
        events += [tick(300)] + click(440, 286) + [
            button('npc:quest'), button(f'quest:row:{quest}'), dict(type='key', key='Escape'),
            button('quest:finish'), dict(type='wait_server'), save('done'),
            tick(450), save('fx'), tick(849), save('before'), tick(1), save('popup')]
        if not awake:
            # 从 SP 通知外点击下层确认按钮所在处，再按回车只应收起 SP 通知。
            events += click(320, 436) + [save('blocked'), dict(type='key', key='Enter'), save('ack')]
        events += [button('class-change:close' if awake else 'class-change:accept'), tick(1400), save('closed')]
        cp = self.ui(events, str(quest))[0]['checkpoints']
        if os.getenv('DNF_CAREER_REPORT'):
            folder = ROOT/'artifacts/class-change'
            folder.mkdir(exist_ok=True, parents=True)
            for image in self.root.glob(f'{quest}-*.png'):
                (folder/image.name).write_bytes(image.read_bytes())
        for stage in ['done', 'fx', 'before', 'closed']:
            self.assertNotIn('class-change:accept', cp[stage]['control_names'], stage)
        paths = {c['parameters'].get('path', '').lower() for c in cp['fx']['ui']['parameters']
                 if isinstance(c['parameters'], dict)}
        self.assertTrue(any('/animation/classchange' in p for p in paths))
        result = cp['popup']
        self.assertNotIn('quest-result:accept', result['control_names'])
        self.assertEqual(result['control_names'].count('class-change:accept'), 1)
        if awake:
            self.assertIsNone(result['flow']['modal'])
        else:
            self.assertEqual(result['flow']['modal'], dict(type='notice', message='已初始化SP点数'))
            self.assertEqual(cp['blocked']['flow']['modal'], result['flow']['modal'])
            self.assertIn('class-change:accept', cp['blocked']['control_names'])
            result = cp['ack']
            self.assertIsNone(result['flow']['modal'])
            self.assertIn('class-change:accept', result['control_names'])
            self.assertIn('class-change:scroll', result['control_names'])
        for name in ('class-change:career', 'class-change:0:0:level', 'class-change:1:0:icon'):
            self.assertIn(name, result['control_names'])
        tags = [c.get('Play', {}).get('tag') for c in cp['closed']['audio']['commands']]
        self.assertEqual(tags.count('JOB_CONVERTER'), 1)
        self.assertLess(tags.index('QUEST_COMPLETE2'), tags.index('JOB_CONVERTER'))
        self.assertEqual(self.db.execute('SELECT grow_type FROM characters').fetchone(), (17 if awake else 1,))
        login = self.ui(ENTER + [tick(1500), save('login')], 'login')[0]['checkpoints']['login']
        self.assertNotIn('class-change:accept', login['control_names'])
        self.assertNotIn('JOB_CONVERTER', [c.get('Play', {}).get('tag') for c in login['audio']['commands']])

    def test_sword_master(self):
        """转职提示初始化 SP，按一次回车只关闭上层通知。"""
        self.hand_in(806)

    def test_awakening(self):
        """剑圣直接显示觉醒技能，不提示初始化 SP。"""
        self.hand_in(977)


if __name__ == '__main__':
    unittest.main()

