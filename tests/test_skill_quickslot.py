"""Citris 技能快捷栏。仅使用隔离 x86、离屏事件和临时回环会话。"""
from contextlib import closing
import json
import sqlite3
import unittest

import test_characters as characters
from reference_npk import filename_key, read_index, sha256
from reference_skill_quickslot import QuickSlotMachine
from test_dungeon_session import gate_events
from test_job_actions import Replay, play
from test_town import TownReference
from test_ui_runtime import png
from version_manifest import load_sources

ROOT = characters.ROOT
ENTER = [dict(type='wait_server'), dict(type='key', key='Enter'), dict(type='wait_server')]
SLOTS = [0, 1, 2, 3, 4, 5, 216, 217, 218, 219, 220, 221]


def pointer(x, y):
    """通过与窗口相同的逻辑坐标更新指针。"""
    return dict(type='pointer', x=x, y=y)


def key(name, down):
    """使用物理键事件，检查窗口到角色的完整绑定。"""
    return dict(type='physical_key_state', key=name, down=down)


def drag(start, end, extra=()):
    """按下和放开之间允许插入失焦、重建和其它用户操作。"""
    return [pointer(*start), dict(type='mouse', down=True), *extra, pointer(*end),
            dict(type='mouse', down=False), dict(type='pointer_leave'), dict(type='wait_server')]


def bar(state):
    """从绘制投影提取非空槽，不用数据库替代 HUD 断言。"""
    return {row['slot']: row['icon']['id'] for row in state['game_ui']['hud']['skill_slots'] if row['icon']}


class SkillSlots(unittest.TestCase):
    """每项测试都在独立数据库和独立端口运行。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui

    def test_wire_and_initial_order(self):
        """覆盖六职业的初始表、非法请求、空端交换、隔离、旧存档补槽和重启。"""
        peer = self.peer()
        peer.roster()
        initial = [(5, 46), (5, 46), (4, 47), (11, 12), (1, 8), (4, 47)]
        for job in range(6):
            self.assertEqual(peer.create('键位' + str(job), job)[0], b'\1')

        def select(index):
            """按 Citris 单树正文逐行解码，检查无重复及无第二棵树尾部。"""
            peer.send(4, bytes([index]))
            self.assertEqual(peer.receive()[:2], (1, 4))
            opcode, body = peer.read_player_sync()[-1]
            self.assertEqual((opcode, body[:2], body[-1]), (19, b'\0\0', 0))
            skills = {body[i]: tuple(body[i+1:i+3]) for i in range(3, len(body)-1, 3)}
            self.assertEqual(len(skills), body[2])
            return {k: v for k, v in skills.items() if k in SLOTS}

        for index, (first, second) in enumerate(initial):
            self.assertEqual(select(index), {0: (first, 1), 1: (second, 1), 2: (169, 1)})
            if index == 0:
                for source, dest in [(6, 0), (0, 215), (0, 222), (5, 221)]:
                    peer.send(30, bytes([source, dest]))
                    self.assertEqual(peer.receive(), (1, 30, bytes([0, 0x15])))
                for source, dest in [(1, 221), (221, 0), (3, 221)]:
                    peer.send(30, bytes([source, dest]))
                    self.assertEqual(peer.receive(), (1, 30, bytes([1, dest, source])))
            peer.send(7)
            self.assertEqual(peer.receive(), (1, 7, b'\1\0'))
        peer.close()
        self.stop()
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            # 模拟只有技能等级而尚无槽号的旧角色，不改第一人的布局。
            db.execute('DELETE FROM character_skill_slots WHERE character_id IN '
                       '(SELECT character_id FROM characters WHERE slot_index=3)')
            db.execute('UPDATE character_skills SET level=0 WHERE skill_id=5 AND character_id IN '
                       '(SELECT character_id FROM characters WHERE slot_index=1)')
            db.commit()
        self.start()
        peer = self.peer()
        peer.roster()
        self.assertEqual(select(0), {0: (46, 1), 2: (169, 1), 3: (5, 1)})
        peer.send(7)
        self.assertEqual(peer.receive(), (1, 7, b'\1\0'))
        self.assertEqual(select(3), {0: (11, 1), 1: (12, 1), 2: (169, 1)})
        peer.send(7)
        self.assertEqual(peer.receive(), (1, 7, b'\1\0'))
        self.assertEqual(select(1), {1: (46, 1), 2: (169, 1)})
        peer.send(30, bytes([1, 0]))
        self.assertEqual(peer.receive(), (1, 30, bytes([1, 0, 1])))

    def test_drag_and_reenter(self):
        """槽外、间隙、失焦、上层窗口和空槽拖动均取消，跨排互换后重进仍有效。"""
        peer = self.peer()
        peer.roster()
        peer.create('栏位验证')
        peer.close()
        events = ENTER + drag((390, 451), (406, 446)) + drag((390, 451), (100, 50))
        events += drag((390, 451), (390, 451))
        events += drag((390, 451), (423, 451), [dict(type='window_focus', value=False),
                                               dict(type='window_focus', value=True)])
        events += drag((390, 415), (390, 451))
        events += [dict(type='key', key='I'), pointer(440, 30), dict(type='mouse', down=True),
                   pointer(440, 165), dict(type='mouse', down=False), dict(type='checkpoint', name='covered')]
        events += drag((390, 451), (423, 451))
        events += [dict(type='key', key='Escape'), dict(type='checkpoint', name='cancel')]
        events += drag((423, 451), (550, 415), [dict(type='tick', milliseconds=120)])
        events += [dict(type='checkpoint', name='moved')] + drag((550, 415), (390, 451))
        events += [dict(type='checkpoint', name='swap'), dict(type='key', key='Escape')] + ENTER
        result, _ = self.ui(events)
        states = result['checkpoints']
        hits = states['covered']['ui']['hits']
        over_slot = [hit['action']['type'] for hit in hits for x,y,w,h in [hit['rect']]
                     if x <= 390 < x+w and y <= 451 < y+h]
        self.assertIn('skill_slot', over_slot)
        self.assertNotEqual(over_slot[-1], 'skill_slot')
        self.assertEqual(bar(states['cancel']), {0: 5, 1: 46, 2: 169})
        self.assertEqual(bar(states['moved']), {0: 5, 2: 169, 221: 46})
        sounds = [c['Play']['tag'] for c in states['moved']['audio']['commands'] if 'Play' in c]
        self.assertEqual(sounds[-2:], ['ICON_PICK', 'ICON_DROP'])
        for state in (states['swap'], result):
            self.assertEqual(bar(state), {0: 46, 2: 169, 221: 5})
            self.assertEqual([s['slot'] for s in state['game_ui']['hud']['skill_slots']], SLOTS)
            self.assertEqual([s['key'] for s in state['game_ui']['hud']['skill_slots']],
                             [55 + ord(c) - ord('A') for c in 'ASDFGHQWERTY'])

    def test_dungeon_cooldown_pixels(self):
        """移动至 Q 施放上挑，冷却中互换至 A。用原 483A20 的参数逐像素核对冷却和结束帧。"""
        peer = self.peer()
        peer.roster()
        peer.create('快捷验证')
        peer.close()

        def check(name):
            """截图和状态来自同一离屏帧。"""
            return dict(type='checkpoint', name=name, screenshot=str(self.root/(name+'.png')))

        events = gate_events()
        events[3:3] = drag((420, 452), (389, 416))
        events += [dict(type='click', control='worldmap-start'), dict(type='wait_server'),
                   dict(type='pointer_leave'), dict(type='tick', milliseconds=1000),
                   dict(type='wait_server'), dict(type='tick', milliseconds=2400),
                   dict(type='tick', milliseconds=32), key('KeyS', True), key('KeyS', False),
                   key('F1', True), key('F1', False), check('empty'),
                   key('KeyQ', True), dict(type='tick', milliseconds=598), check('used')]
        events += drag((389, 416), (390, 451))
        events += [check('swapped'), key('KeyQ', False), key('KeyA', True), check('retry'),
                   dict(type='tick', milliseconds=1402), check('flash'),
                   dict(type='tick', milliseconds=449), check('last'),
                   dict(type='tick', milliseconds=1), check('ready'), key('KeyA', False),
                   key('KeyA', True), check('again')]
        events += [key('KeyA', False)]
        source = (390, 451)
        for column, letter in enumerate('WERTY', 1):
            target = (390 + column*30, 415)
            events += drag(source, target)
            events += [dict(type='tick', milliseconds=2500), key('F'+str(column+1), True),
                       key('F'+str(column+1), False), dict(type='checkpoint', name='old'+letter),
                       key('Key'+letter, True), dict(type='checkpoint', name=letter),
                       key('Key'+letter, False)]
            source = target
        data, _ = self.ui(events)
        states = data['checkpoints']
        self.assertFalse(states['empty']['dungeon']['z_cooling'])
        self.assertLess(states['used']['dungeon']['mp'], states['empty']['dungeon']['mp'])
        self.assertEqual(bar(states['used']), {0: 5, 2: 169, 216: 46})
        self.assertEqual(bar(states['swapped']), {0: 46, 2: 169, 216: 5})
        self.assertEqual(states['retry']['dungeon']['mp'], states['used']['dungeon']['mp'])
        self.assertFalse(states['ready']['dungeon']['z_cooling'])
        self.assertTrue(states['again']['dungeon']['z_cooling'])
        for column, letter in enumerate('WERTY', 1):
            before = states['old'+letter]['dungeon']
            after = states[letter]['dungeon']
            self.assertEqual(bar(states[letter])[216+column], 46)
            self.assertFalse(before['z_cooling'], letter)
            self.assertTrue(after['z_cooling'], letter)
            self.assertLess(after['mp'], before['mp'], letter)
        ref = TownReference()
        native = QuickSlotMachine()
        destination = ROOT/'artifacts/quickslot'
        destination.mkdir(parents=True, exist_ok=True)
        for name, remaining in [('used', 1402), ('swapped', 1402), ('retry', 1402),
                                ('flash', 0), ('last', -449), ('ready', -450), ('again', 2000)]:
            slot = states[name]['game_ui']['hud']['skill_slots'][6 if name == 'used' else 0]
            icon = slot['icon']
            self.assertEqual((icon['duration_ms'], icon['remaining_ms']), (2000, remaining), name)
            mask, alpha, flash = native.cooldown(2000, remaining)
            x, y = (378, 405) if name == 'used' else (378, 441)

            def composite(background):
                """在黑白底各绘制一次，以排除能透出副本地图的透明角点。"""
                ref.canvas = bytearray([background])*(640*480*3)
                if y == 405:
                    ref.sprite('interface/exskillquickslot.img', 0, (x, y))
                ref.sprite('character/swordman/effect/skillicon.img', 94, (x, y))
                ref.sprite('interface/skillbuywindow.img', 60, (x+9, y))
                ref.sprite('interface/skillbuywindow.img', 62, (x+23, y))
                if mask is not None:
                    ref.sprite('interface/base.img', 84, (x, y), alpha=alpha, clip=(x, y, x+28, y+mask))
                if flash is not None:
                    ref.sprite('common/etc/cooltimeend.img', flash, (x, y), effect=2)
                ref.sprite('interface/option/shortcut.img', slot['key'], (x, y))
                return ref.canvas

            black, white = composite(0), composite(255)
            path = self.root/(name+'.png')
            actual = b''.join(png(path)[2])
            (destination/(name+'.png')).write_bytes(path.read_bytes())
            checked = 0
            for row in range(y, y+28):
                for col in range(x, x+28):
                    start = (row*640+col)*3
                    pixel = slice(start, start+3)
                    if black[pixel] == white[pixel]:
                        self.assertEqual(actual[pixel], black[pixel], (name, row, col))
                        checked += 1
            self.assertGreaterEqual(checked, 28*28-4)


class ShortcutKeys(unittest.TestCase):
    """确认原输入判定和各职业动作入口。"""
    def test_repacked_icons(self):
        """用独立目录读取器按文件名对照原始 IMG 的正文，包括只有一个条目的公共技能包。"""
        source = load_sources()['client']
        root = ROOT/'dnf-client'
        key = filename_key(ROOT/'raw-exe/DNF.exe')
        manifest = json.loads((root/'skill-quickslot-resources.json').read_bytes())
        for package in manifest['packages']:
            original, repacked = source/package['source'], root/package['output']
            self.assertEqual(sha256(original), package['source_sha256'])
            self.assertEqual(sha256(repacked), package['sha256'])
            with original.open('rb') as before, repacked.open('rb') as after:
                entries = read_index(before, original.stat().st_size, key)
                by_name = {entry['path'].lower(): entry for entry in entries}
                packed = read_index(after, repacked.stat().st_size, key)
                for row, expected in zip(packed, package['entries'], strict=True):
                    self.assertEqual(row['path'], expected['path'])
                    entry = by_name[row['path'].lower()]
                    before.seek(entry['offset'])
                    after.seek(row['offset'])
                    self.assertEqual(before.read(entry['bytes']), after.read(row['bytes']))

    def test_held_and_priority(self):
        """原管理器两排同帧最多一个按下沿，持续按住不形成第二次触发。"""
        original = QuickSlotMachine()
        self.assertEqual(original.press(0, 7), [0])
        self.assertEqual(original.press(0, 7), [])
        self.assertEqual(original.press(7, 11), [11])
        self.assertEqual(original.press(1, 2, 6), [1])
        self.assertEqual(original.cooldown(-1, -1), (28, 128, None))
        self.assertEqual(original.cooldown(0, 0), (None, None, None))

    def test_six_jobs(self):
        """直接按各自槽位键，独立检查 Z 技能扣蓝、开始冷却、长按不重发和公共后跳。"""
        for job, name in enumerate(['KeyS','KeyA','KeyA','KeyS','KeyA','KeyA']):
            with self.subTest(job=job):
                r = Replay()
                r.tick(32)
                r.checkpoint('start')
                r.key(name)
                r.tick(32)
                r.checkpoint('used')
                r.tick(3000)
                r.checkpoint('held')
                r.key(name, False)
                r.key('KeyD')
                r.tick(32)
                r.checkpoint('back')
                states = play(job, r)
                self.assertTrue(states['used']['z_cooling'])
                self.assertLess(states['used']['mp'], states['start']['mp'])
                self.assertEqual(states['held']['z_cool_end'], states['used']['z_cool_end'])
                self.assertEqual(states['back']['state'], 6)


if __name__ == '__main__':
    unittest.main()
