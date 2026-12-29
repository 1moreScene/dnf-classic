"""使用临时频道、洛兰的实际战斗角色和触点回放验证移动端随动作变化的技能键。"""
from contextlib import closing
import os
import sqlite3
import unittest

import test_mobile_touch as mobile
import test_touch_ring as ring


class TouchContext(unittest.TestCase):
    """沿用技能环的建角、进图和回放流程，避免向客户端直接注入技能或角色状态。"""

    setUp = ring.SkillRing.setUp
    start = ring.SkillRing.start
    stop = ring.SkillRing.stop
    tearDown = ring.SkillRing.tearDown
    peer = ring.SkillRing.peer
    create = ring.SkillRing.create
    play = ring.SkillRing.play

    def prepare(self, *skills):
        """只在独占的临时库中移除默认后跳和强制后跳，指定技能仅放在技能页。"""
        self.create()
        with closing(sqlite3.connect(self.root / 'characters.sqlite')) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.execute('DELETE FROM character_skill_slots WHERE skill_id IN (16,169,170)')
            db.execute('DELETE FROM character_skills WHERE skill_id IN (16,169,170)')
            for skill in skills:
                slot = {16: 40, 169: 194}[skill]
                db.execute('INSERT INTO character_skills SELECT character_id,?,1 FROM characters',
                           (skill,))
                db.execute('INSERT INTO character_skill_slots SELECT character_id,?,? FROM characters',
                           (skill, slot))

    def frame(self, name):
        """按需将提示、施放和恢复时的同帧画面保存在移动端报告目录。"""
        folder = self.root if os.environ.get('DNF_TOUCH_REPORT') == '1' else None
        return mobile.save('context-' + name, folder)

    def assert_unbound(self, state, skill):
        """确认被测技能没有出现在任何技能环或独立快捷键中。"""
        pad = state['touch_pad']
        self.assertNotIn(skill, [slot['id'] for group in pad['rings'] + pad['singles']
                                 for slot in group['slots'] if slot is not None])

    def test_battle_mage_teana(self):
        """自动炫纹攒够四颗后从技能环变身，点按苍天击和天地碎霸，等到自动还原。"""
        peer = self.peer()
        peer.roster()
        self.assertEqual(peer.create('变身验证', 3)[0], b'\x01')
        peer.close()
        with closing(sqlite3.connect(self.root / 'characters.sqlite')) as db, db:
            db.execute('UPDATE characters SET level=60,grow_type=19')
            db.execute('DELETE FROM character_skill_slots')
            for skill, level, slot in [(40, 10, 0), (83, 1, 1), (5, 4, 40), (12, 5, 2),
                                       (13, 5, 3), (84, 1, 42), (39, 1, 216), (37, 1, 217)]:
                db.execute('INSERT OR REPLACE INTO character_skills SELECT character_id,?,? FROM characters',
                           (skill, level))
                db.execute('INSERT INTO character_skill_slots SELECT character_id,?,? FROM characters',
                           (skill, slot))
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                       'SELECT character_id,0,74,3037,7,0 FROM characters')

        def swipe(offset):
            """从第一环上划自动炫纹，右划变身。"""
            return [ring.finger('start', ring.FIRST), ring.finger('move', ring.FIRST, offset),
                    ring.finger('end', ring.FIRST, offset)]

        def tap(point):
            """独立点按，不发送任何摇杆或键盘输入。"""
            return [mobile.touch(41, 'start', point), mobile.touch(41, 'end', point), mobile.tick(32)]

        # 854×480 默认布局的逻辑坐标。测试不从被测按钮回读点击位置。
        upper, swing = (387, 366), (455, 366)
        states = self.play([
            *swipe((0, -40)), *mobile.advance(1440), *[mobile.tick(1000) for _ in range(23)],
            mobile.save('chasers'), *swipe((40, 0)), *mobile.advance(96), mobile.save('casting'),
            *mobile.advance(4800), self.frame('teana'), *tap(upper), self.frame('upper'),
            *mobile.advance(830), mobile.save('cool'), *tap(swing), self.frame('swing'),
            *mobile.advance(1230), self.frame('both'),
            *tap(mobile.SKILL), mobile.save('gold'),
            *[mobile.tick(1000) for _ in range(6)], *mobile.advance(320),
            mobile.stick('start', 16, 38), mobile.tick(64), mobile.stick('move', 0, 38),
            mobile.tick(64), *tap(mobile.SKILL), mobile.save('directions'), mobile.stick('end'),
            *[mobile.tick(1000) for _ in range(36)], *mobile.advance(2200), self.frame('back'),
        ])
        for name in ('ready', 'chasers', 'casting', 'context-back'):
            self.assertIsNone(states[name]['touch_pad']['context']['commands'], name)
        for name in ('context-teana', 'context-upper', 'cool', 'context-swing', 'context-both'):
            pad = states[name]['touch_pad']
            self.assertEqual(pad['skill'], list(mobile.SKILL))
            self.assertEqual(pad['buff'], list(mobile.BUFF))
            self.assertEqual(pad['settings'], states['ready']['touch_pad']['settings'])
            self.assertEqual([c['geometry'][:2] for c in pad['context']['commands']],
                             [list(upper), list(swing)])
        self.assertEqual(states['chasers']['dungeon']['passive_objects'].count(23002), 4)
        for name in ('context-upper', 'gold'):
            self.assertEqual(states[name]['dungeon']['state'], 'JobSpecific(33)', name)
        for name in ('context-swing', 'directions'):
            self.assertEqual(states[name]['dungeon']['state'], 'JobSpecific(34)', name)
        self.assertEqual([c['frame'] for c in states['cool']['touch_pad']['context']['commands']], [223, 224])
        self.assertEqual([c['frame'] for c in states['context-both']['touch_pad']['context']['commands']], [222, 225])

    def test_airborne_skill(self):
        """起跳手指留在原位时只显示银光落刃，重新点击才会施放，落地后原位能再次起跳。"""
        self.prepare(16)
        states = self.play([
            mobile.touch(1, 'start', mobile.JUMP), *mobile.advance(224), self.frame('airborne'),
            *mobile.advance(64), mobile.save('held'),
            mobile.touch(1, 'end', mobile.JUMP), mobile.tick(16), mobile.save('released'),
            mobile.touch(2, 'start', mobile.JUMP), mobile.touch(2, 'end', mobile.JUMP),
            mobile.tick(32), self.frame('ashen-fork'),
            *mobile.advance(1600), self.frame('landed'),
            mobile.touch(3, 'start', mobile.JUMP), *mobile.advance(224), mobile.save('again'),
            mobile.touch(3, 'end', mobile.JUMP),
        ])
        self.assert_unbound(states['ready'], 16)
        for name in ('ready', 'context-landed'):
            pad = states[name]['touch_pad']
            self.assertEqual(pad['jump'], list(mobile.JUMP), name)
            self.assertIsNone(pad['context']['airborne'], name)
            self.assertEqual(states[name]['dungeon']['state'], 'Standing', name)
        for name in ('context-airborne', 'held', 'released'):
            actor = states[name]['dungeon']
            self.assertEqual((actor['state'], actor['jump_mode']), ('Jump', 0), name)
            self.assertGreater(actor['position'][2], 0, name)
            button = states[name]['touch_pad']['context']['airborne']
            self.assertIsNotNone(button, name)
            self.assertEqual(button['id'], 16, name)
            self.assertFalse(button['pressed'], name)
            self.assertEqual(button['geometry'][:2], list(mobile.JUMP), name)
            self.assertGreater(button['geometry'][2], 0, name)
        cast = states['context-ashen-fork']['dungeon']
        self.assertEqual(cast['state'], 'JobSpecific(25)')
        self.assertLess(cast['mp'], states['released']['dungeon']['mp'])
        again = states['again']['dungeon']
        self.assertEqual((again['state'], again['jump_mode']), ('Jump', 0))
        self.assertGreater(again['position'][2], 0)

    def test_airborne_mage(self):
        """实际建法师、起跳、点按临时图标，检查从角色状态到火球、爆炸与回收。"""
        peer = self.peer()
        peer.roster()
        self.assertEqual(peer.create('空中施法', 3)[0], b'\x01')
        peer.close()
        with closing(sqlite3.connect(self.root / 'characters.sqlite')) as db, db:
            db.execute('UPDATE characters SET level=60,grow_type=1')
            for skill, level, slot in [(15, 5, 40), (42, 1, 41)]:
                db.execute('INSERT OR REPLACE INTO character_skills SELECT character_id,?,? FROM characters',
                           (skill, level))
                db.execute('INSERT OR REPLACE INTO character_skill_slots SELECT character_id,?,? FROM characters',
                           (skill, slot))
        steps = [
            mobile.touch(1, 'start', mobile.JUMP), *mobile.advance(224),
            mobile.touch(1, 'end', mobile.JUMP), mobile.tick(16), self.frame('mage-air'),
            mobile.touch(2, 'start', mobile.JUMP), mobile.touch(2, 'end', mobile.JUMP),
            mobile.tick(16), mobile.save('mage-cast'),
        ]
        for i in range(20):
            steps.extend([*mobile.advance(64), self.frame('mage-' + str(i))])
        states = self.play(steps + [*mobile.advance(1000), mobile.save('mage-end')])
        air = states['context-mage-air']
        self.assertEqual(air['touch_pad']['context']['airborne']['id'], 15)
        self.assertEqual(states['mage-cast']['dungeon']['state'], 'Casting')
        self.assertLess(states['mage-cast']['dungeon']['mp'], air['dungeon']['mp'])
        timeline = [states['context-mage-' + str(i)]['dungeon']['passive_objects'] for i in range(20)]
        self.assertTrue(any(23008 in ids for ids in timeline), timeline)
        self.assertTrue(any(23016 in ids for ids in timeline), timeline)
        self.assertNotIn(23008, states['mage-end']['dungeon']['passive_objects'])
        self.assertNotIn(23016, states['mage-end']['dungeon']['passive_objects'])
        self.assertIsNone(states['mage-end']['touch_pad']['context']['airborne'])

    def test_unlearned(self):
        """未学习时保留原跳跃键，空中再按也不会施放，普攻下方没有后跳提示。"""
        self.prepare()
        states = self.play([
            mobile.touch(1, 'start', mobile.JUMP), *mobile.advance(224),
            mobile.touch(1, 'end', mobile.JUMP), mobile.tick(16), self.frame('unlearned'),
            mobile.touch(2, 'start', mobile.JUMP), mobile.touch(2, 'end', mobile.JUMP),
            mobile.tick(32), mobile.save('retap'),
        ])
        for name in ('ready', 'context-unlearned', 'retap'):
            pad = states[name]['touch_pad']
            self.assertEqual(pad['jump'], list(mobile.JUMP), name)
            for key in ('airborne', 'back_step', 'recovery'):
                self.assertIsNone(pad['context'][key], (name, key))
        for name in ('context-unlearned', 'retap'):
            actor = states[name]['dungeon']
            self.assertEqual((actor['state'], actor['jump_mode']), ('Jump', 0), name)
            self.assertGreater(actor['position'][2], 0, name)

    def test_back_step_swipe(self):
        """未学强制后跳时跨帧下滑仍可直接后跳，取消不出招，短按仍是普通攻击。"""
        self.prepare(16, 169)
        small = (mobile.ATTACK[0], mobile.ATTACK[1] + 6)
        down = (mobile.ATTACK[0], mobile.ATTACK[1] + 60)
        states = self.play([
            self.frame('back-step'),
            mobile.touch(1, 'start', mobile.ATTACK), mobile.tick(16),
            mobile.touch(1, 'cancel', mobile.ATTACK), *mobile.advance(96), mobile.save('cancel'),
            mobile.touch(4, 'start', mobile.ATTACK), mobile.touch(4, 'move', small),
            mobile.touch(4, 'cancel', small), *mobile.advance(64), mobile.save('cancel-swipe'),
            mobile.touch(2, 'start', mobile.ATTACK), mobile.tick(16), mobile.save('pending'),
            mobile.touch(2, 'move', small),
            *mobile.advance(64), mobile.save('sliding'),
            # 回放每条触摸事件都会采样。越过阈值当帧已提交，后续系统取消只清理捕获。
            mobile.touch(2, 'move', down), mobile.tick(16), mobile.save('committed'),
            mobile.touch(2, 'cancel', down),
            *mobile.advance(48), self.frame('back-step-air'),
            *mobile.advance(1280), mobile.save('rest'),
            mobile.touch(3, 'start', mobile.ATTACK), mobile.touch(3, 'end', mobile.ATTACK),
            *mobile.advance(64), self.frame('tap'),
        ])
        self.assert_unbound(states['ready'], 169)
        button = states['context-back-step']['touch_pad']['context']['back_step']
        self.assertIsNotNone(button)
        self.assertEqual(button['id'], 169)
        for name in ('cancel', 'cancel-swipe', 'pending', 'sliding', 'rest'):
            self.assertEqual(states[name]['dungeon']['state'], 'Standing', name)
        self.assertEqual(states['committed']['dungeon']['jump_mode'], 1)
        step = states['context-back-step-air']['dungeon']
        self.assertEqual((step['state'], step['jump_mode']), ('Jump', 1))
        self.assertGreater(step['position'][2], 0)
        # 同时学习银光落刃时，后跳腾空与主动跳跃仍须区分。
        self.assertIsNone(states['context-back-step-air']['touch_pad']['context']['airborne'])
        self.assertEqual(states['context-tap']['dungeon']['state'], 'NormalAttack')
        for name in ('cancel', 'context-back-step-air', 'rest', 'context-tap'):
            self.assertEqual(states[name]['touch_pad']['pressed'], [False] * 3, name)

    def test_attack_or_back_step(self):
        """保留新角色的强制后跳，首个移动较晚也只能出一招，换一次触点才允许取消普攻。"""
        self.create()
        down = (mobile.ATTACK[0], mobile.ATTACK[1] + 60)
        states = self.play([
            mobile.touch(1, 'start', mobile.ATTACK), *mobile.advance(96), mobile.save('waiting'),
            mobile.touch(1, 'end', down), mobile.tick(16), mobile.save('swipe'),
            *mobile.advance(1280),
            mobile.touch(2, 'start', mobile.ATTACK), *mobile.advance(mobile.HELD_ATTACK_MS), mobile.save('hold'),
            mobile.touch(2, 'move', down), mobile.tick(16), mobile.save('late-move'),
            mobile.touch(2, 'end', down), mobile.tick(16), mobile.save('late-end'),
            mobile.touch(3, 'start', mobile.ATTACK), mobile.touch(3, 'move', down),
            mobile.touch(3, 'end', down), mobile.tick(16), mobile.save('cancel-attack'),
        ])
        self.assertEqual(states['waiting']['dungeon']['state'], 'Standing')
        for name in ('swipe', 'cancel-attack'):
            actor = states[name]['dungeon']
            self.assertEqual((actor['state'], actor['jump_mode']), ('Jump', 1), name)
        for name in ('hold', 'late-move', 'late-end'):
            self.assertEqual(states[name]['dungeon']['state'], 'NormalAttack', name)
            self.assertIsNotNone(states[name]['touch_pad']['context']['back_step'], name)

    def test_gunner_down(self):
        """男神枪手的摇杆射击、滑铲和下滑后跳。"""
        self.check_gunner_attack(2)

    def test_female_gunner_down(self):
        """女神枪手也用同一组摇杆和按键输入核对实际弹种。"""
        self.check_gunner_attack(5)

    def check_gunner_attack(self, job):
        """先确认走跑状态，再检查初始武器的下射、平射、左右滑铲和跑动后跳。"""
        peer = self.peer()
        peer.roster()
        self.assertEqual(peer.create('下射验证', job)[0], b'\x01')
        peer.close()
        down = (mobile.ATTACK[0], mobile.ATTACK[1] + 60)
        tap = [mobile.touch(2, 'start', mobile.ATTACK), mobile.touch(2, 'end', mobile.ATTACK)]
        # 正下为第 8 档，正上为第 24 档。两侧第 2 档仍射击，第 3 档已经是斜跑滑铲。
        low = [('walk', 8, 38), ('down', 8, 72), ('down-right', 6, 72), ('down-left', 10, 72)]
        level = [('up', 24, 72), ('up-left', 22, 72), ('up-right', 26, 72)]
        slides = [('left', 16, 72), ('right', 0, 72), ('diagonal', 12, 72),
                  ('slide-right', 5, 72), ('slide-left', 11, 72),
                  ('slide-up-left', 21, 72), ('slide-up-right', 27, 72)]
        moves = low + level + slides
        steps = []
        for name, direction, radius in moves:
            steps.extend([
                mobile.stick('start'), mobile.stick('move', direction, radius), *mobile.advance(96),
                mobile.save(name + '-move'), *tap, *mobile.advance(320), mobile.save(name),
                mobile.stick('end'), *mobile.advance(1280),
            ])
        states = self.play(steps + [
            mobile.stick('start'), mobile.stick('move', 0, 72), *mobile.advance(96),
            mobile.touch(2, 'start', mobile.ATTACK), *mobile.advance(96), mobile.save('pending'),
            mobile.touch(2, 'move', down), mobile.tick(16), mobile.save('swipe'),
            mobile.touch(2, 'end', down), mobile.stick('end'),
        ])
        for name, direction, _ in moves:
            before = states[name + '-move']
            self.assertEqual(before['touch_pad']['index'], direction, name)
            self.assertEqual(before['dungeon']['state'], 'Standing' if name == 'walk' else 'Running', name)
        for shots, bullet in [(low, 22005), (level, 22004)]:
            for name, _, _ in shots:
                actor = states[name]['dungeon']
                self.assertEqual(actor['state'], 'NormalAttack', name)
                self.assertIn(bullet, actor['passive_objects'], name)
        for name, _, _ in slides:
            actor = states[name]['dungeon']
            self.assertEqual(actor['state'], 'DashAttack', name)
            self.assertTrue(actor['motion'].endswith('/dashattack.ani'), name)
        self.assertEqual(states['pending']['dungeon']['state'], 'Running')
        actor = states['swipe']['dungeon']
        self.assertEqual((actor['state'], actor['jump_mode']), ('Jump', 1))


if __name__ == '__main__':
    unittest.main()
