"""使用临时频道和正式客户端的触摸事件验证技能环，不替换角色状态机或注入技能请求。"""
from contextlib import closing
import sqlite3
import unittest

import test_mobile_touch as mobile
import test_dungeon_session as session


# 按移动端 16:9 默认布局独立取样，不从被测技能环回读命中结果。
FIRST = (640 + mobile.INSET - 214, 308)
THIRD = (640 + mobile.INSET - 279, 188)


def finger(phase, center, offset=(0, 0), number=12):
    """从环内起点输入位移，保持真实手指编号。"""
    return mobile.touch(number, phase, (center[0] + offset[0], center[1] + offset[1]))


def group(state, i=0):
    """取得本帧绘制使用的环及其技能数据。"""
    return state['touch_pad']['rings'][i]


class SkillRing(unittest.TestCase):
    """复用移动端测试的临时 SQLite、账号和正式建角流程。"""

    setUp = mobile.MobileWorld.setUp
    start = mobile.MobileWorld.start
    stop = mobile.MobileWorld.stop
    tearDown = mobile.MobileWorld.tearDown
    peer = mobile.MobileWorld.peer
    create = mobile.MobileWorld.create

    def play(self, steps):
        """按实际门口进入洛兰，避免在测试端构造战斗角色。"""
        events = session.gate_events() + mobile.LORIEN + [mobile.save('ready')] + steps
        return mobile.play(self.root, events, self.address)

    def asura(self):
        """仅在本用例独占数据库预置一级邪光斩、修罗邪光斩与波动刻印。"""
        self.create()
        with closing(sqlite3.connect(self.root / 'characters.sqlite')) as db, db:
            db.execute('UPDATE characters SET level=60,grow_type=4')
            for skill, slot in [(50, 218), (51, 95), (47, 94)]:
                db.execute('INSERT OR REPLACE INTO character_skills SELECT character_id,?,1 FROM characters',
                           (skill,))
                db.execute('INSERT OR REPLACE INTO character_skill_slots SELECT character_id,?,? FROM characters',
                           (skill, slot))

    def test_shortcut(self):
        """空槽、回中和系统取消不发动。未学噬灵鬼斩时上滑松手走普通鬼斩，再次尝试受冷却限制。"""
        self.create()
        start = finger('start', FIRST)
        up = finger('move', FIRST, (0, -40))
        release = finger('end', FIRST, (0, -40))
        states = self.play([
            start, finger('end', FIRST), start, finger('move', FIRST, (-44, 0)),
            mobile.save('empty'), finger('end', FIRST, (-44, 0)),
            start, up, finger('move', FIRST), finger('end', FIRST),
            start, up, finger('cancel', FIRST), *mobile.advance(192), mobile.save('cancel'),
            start, up, *mobile.advance(256), mobile.save('selected', self.root),
            release, *mobile.advance(176), mobile.save('skill-hit', self.root),
            *mobile.advance(784), start, up, mobile.save('cooling'),
            release, *mobile.advance(32), mobile.save('blocked'),
        ])
        ready = states['ready']
        self.assertEqual(len(ready['touch_pad']['rings']), 1)
        self.assertEqual(group(ready)['slots'][0]['id'], 5)
        self.assertFalse(group(ready)['slots'][0]['charge'])
        self.assertEqual(group(states['empty'])['selected'], 3)
        self.assertIsNone(group(states['empty'])['slots'][3])
        self.assertEqual(group(states['selected'])['selected'], 0)
        self.assertFalse(group(states['selected'])['locked'])
        for name in ('cancel', 'selected'):
            self.assertEqual(states[name]['dungeon']['mp'], ready['dungeon']['mp'])
        self.assertLess(states['skill-hit']['dungeon']['mp'], ready['dungeon']['mp'])
        self.assertTrue(states['skill-hit']['dungeon']['motion'].endswith('/hardattack.ani'))
        self.assertEqual(group(states['cooling'])['slots'][0]['reason'], 'cooldown')
        self.assertEqual(states['cooling']['dungeon']['mp'], states['blocked']['dungeon']['mp'])
        self.assertEqual(states['cooling']['touch_pad']['haptic'], states['skill-hit']['touch_pad']['haptic'])

    def test_charge(self):
        """扩展栏第三环长按越界不换键，满蓄继续等待，抬手后出手一次。"""
        self.asura()
        states = self.play([
            finger('start', THIRD), finger('move', THIRD, (0, -34)),
            *mobile.advance(112), mobile.save('choosing'),
            *mobile.advance(112), mobile.save('cast'),
            finger('move', THIRD, (120, 5)), *mobile.advance(640),
            mobile.save('charging', self.root),
            *mobile.advance(656), mobile.save('full', self.root),
            finger('move', THIRD), *mobile.advance(224), mobile.save('waiting'),
            finger('end', THIRD), *mobile.advance(160), mobile.save('release', self.root),
            *mobile.advance(1152), mobile.save('done'),
        ])
        ready = states['ready']
        self.assertEqual(len(ready['touch_pad']['rings']), 3)
        slot = group(ready, 2)['slots'][0]
        self.assertEqual((slot['index'], slot['id'], slot['charge']), (8, 50, True))
        self.assertIsNone(slot['reason'])
        self.assertFalse(group(states['choosing'], 2)['locked'])
        self.assertEqual(states['choosing']['dungeon']['mp'], ready['dungeon']['mp'])
        for name in ('cast', 'charging', 'full', 'waiting'):
            ring = group(states[name], 2)
            self.assertTrue(ring['locked'], name)
            self.assertEqual(ring['selected'], 0)
            self.assertEqual(states[name]['dungeon']['state'], 'JobSpecific(27)')
            self.assertEqual(states[name]['dungeon']['frame'], 0)
        self.assertEqual(ready['dungeon']['mp'] - states['cast']['dungeon']['mp'], slot['mp'])
        self.assertEqual(group(states['cast'], 2)['progress'], 0.)
        self.assertGreater(group(states['charging'], 2)['progress'], 0.)
        self.assertLess(group(states['charging'], 2)['progress'], 1.)
        for name in ('full', 'waiting'):
            self.assertTrue(group(states[name], 2)['full'])
            self.assertEqual(group(states[name], 2)['progress'], 1.)
            self.assertEqual(states[name]['touch_pad']['haptic'], [1, 1])
        self.assertFalse(group(states['release'], 2)['pressed'])
        self.assertGreater(states['release']['dungeon']['frame'], 0)
        self.assertEqual(states['done']['dungeon']['state'], 'Standing')
        self.assertEqual(group(states['done'], 2)['slots'][0]['reason'], 'cooldown')

    def test_short_charge(self):
        """快速划过可蓄力入口后抬手，读条结束自动按普通技能释放，不触发满蓄反馈。"""
        self.asura()
        states = self.play([
            finger('start', THIRD), finger('move', THIRD, (0, -35)),
            *mobile.advance(64), finger('end', THIRD, (0, -35)),
            *mobile.advance(64), mobile.save('cast'), *mobile.advance(520), mobile.save('released'),
            *mobile.advance(960), mobile.save('done'),
        ])
        self.assertEqual(states['cast']['dungeon']['state'], 'JobSpecific(27)')
        self.assertLess(states['cast']['dungeon']['mp'], states['ready']['dungeon']['mp'])
        self.assertFalse(group(states['cast'], 2)['locked'])
        self.assertGreater(states['released']['dungeon']['frame'], 0)
        self.assertEqual(states['done']['dungeon']['state'], 'Standing')
        self.assertEqual(states['done']['touch_pad']['haptic'], [1, 0])


if __name__ == '__main__':
    unittest.main()
