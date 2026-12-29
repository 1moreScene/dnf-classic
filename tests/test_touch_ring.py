"""在同一临时频道夹具下回放桌面物理键和触屏技能环，不替换角色状态机或注入技能请求。"""
from contextlib import closing
import sqlite3
import unittest

import test_characters as characters
import test_mobile_touch as mobile
import test_dungeon_session as session
from test_skill_quickslot import key


# 按移动端 16:9 默认布局独立取样，不从被测技能环回读命中结果。
FIRST = (mobile.RIGHT - 214, 308)
THIRD = (mobile.RIGHT - 279, 188)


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

    def sword_combo(self, skill, growth=1):
        """仅在临时数据库设置第一快捷槽，猛龙只带一次用量的无色小晶块。"""
        self.create()
        with closing(sqlite3.connect(self.root / 'characters.sqlite')) as db, db:
            db.execute('UPDATE characters SET level=60,grow_type=?', (growth,))
            db.execute('DELETE FROM character_skill_slots')
            for index, slot in [(skill, 0)] + ([(80, 94)] if skill == 77 else []):
                db.execute('INSERT OR REPLACE INTO character_skills SELECT character_id,?,1 FROM characters',
                           (index,))
                db.execute('INSERT INTO character_skill_slots SELECT character_id,?,? FROM characters',
                           (index, slot))
            if skill == 72:
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                           'SELECT character_id,0,74,3037,1,0 FROM characters')

    def test_keyboard_triple(self):
        """桌面只按住右方向并按三次 Z，不按快捷栏键。"""
        self.sword_combo(8)
        events = session.gate_events() + mobile.LORIEN + [key('ArrowRight', True), mobile.tick(16)]
        for i in range(1, 4):
            events.extend([key('KeyZ', True), mobile.tick(16), key('KeyZ', False),
                           mobile.save(str(i)), *mobile.advance(240)])
        result, _ = characters.CharacterTests.ui(self, events)
        for i in range(1, 4):
            motion = result['checkpoints'][str(i)]['dungeon']['motion']
            self.assertTrue(motion.endswith(f'/tripleslash{i}.ani'), motion)

    def test_keyboard_rapid(self):
        """只带一份晶块，四次完整键盘指令交替左右，检查每次移动及末段动作。"""
        self.sword_combo(72)
        events = session.gate_events() + mobile.LORIEN
        sides = ['Right', 'Left', 'Right', 'Left']
        for i, side in enumerate(sides):
            for name in ['ArrowUp', 'Arrow' + side, 'Arrow' + side, 'KeyZ']:
                events.extend([key(name, True), mobile.tick(12), key(name, False), mobile.tick(12)])
            events.extend([*mobile.advance(192), mobile.save(str(i)), *mobile.advance(192)])
        result, _ = characters.CharacterTests.ui(self, events)
        for i, side in enumerate(sides):
            state = result['checkpoints'][str(i)]['dungeon']
            suffix = 2 if i == len(sides) - 1 else 1
            self.assertTrue(state['motion'].endswith(f'/rapidmoveslashmove{suffix}.ani'), state['motion'])
            self.assertEqual(state['facing'], side)

    def test_rapid_move_followup(self):
        """猛龙移动段重新滑动，第二次准备只扣 MP，不因首段已用掉晶块而阻断。"""
        self.sword_combo(72)
        swipe = [finger('start', FIRST), finger('move', FIRST, (0, -40)), finger('end', FIRST, (0, -40))]
        states = self.play([*swipe, *mobile.advance(544), mobile.save('move'),
                            *swipe, mobile.tick(32), mobile.save('next')])
        move, after = states['move'], states['next']
        self.assertTrue(move['dungeon']['motion'].endswith('/rapidmoveslashmove1.ani'))
        self.assertTrue(after['dungeon']['motion'].endswith('/rapidmoveslashready1.ani'))
        slot = group(move)['slots'][0]
        self.assertIsNone(slot['reason'])
        self.assertGreater(slot['mp'], 0)
        self.assertEqual(move['dungeon']['mp'] - after['dungeon']['mp'], slot['mp'])

    def test_moonlight_followup(self):
        """月光斩从独立键进入第二段和满月斩，首段冷却持续递减，后续不再扣蓝。"""
        import test_touch_settings as ui
        self.sword_combo(77, growth=2)
        states = self.play([
            *ui.tap(ui.GEAR), *ui.drag(ui.RING_UP, ui.SINGLE), *ui.tap(ui.SAVE),
            *ui.tap(ui.SINGLE), *mobile.advance(416), mobile.save('first'),
            *ui.tap(ui.SINGLE), *mobile.advance(384), mobile.save('second'),
            *ui.tap(ui.SINGLE), mobile.tick(32), mobile.save('full'),
        ])
        previous = None
        for name, suffix in [('first', '1'), ('second', '2'), ('full', 'full')]:
            state = states[name]
            slot = state['touch_pad']['singles'][0]['slots'][0]
            self.assertTrue(state['dungeon']['motion'].endswith(f'/moonlightslash{suffix}.ani'))
            self.assertGreater(slot['remaining_ms'], 0)
            self.assertEqual(slot['reason'], 'cooldown' if name == 'full' else None)
            if previous:
                self.assertLess(slot['remaining_ms'], previous['touch_pad']['singles'][0]['slots'][0]['remaining_ms'])
                self.assertGreaterEqual(state['dungeon']['mp'], previous['dungeon']['mp'])
            previous = state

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
