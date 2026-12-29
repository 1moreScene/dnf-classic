"""Citris 技能快捷栏。仅使用隔离 x86、离屏事件和临时回环会话。"""
from viewport import HEIGHT, INSET, WIDTH
from contextlib import closing
import json
import os
import mysql_database
import unittest
from unittest.mock import patch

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


def sealed(state):
    """从界面实际使用的技能实例读出封印，不按初始位置查找。"""
    return {row['icon']['id'] for row in state['game_ui']['hud']['skill_slots']
            if row['icon'] and row['icon']['command_blocked']}


def right(x, y, extra=()):
    """提交右键按下和释放，允许两者之间经过重绘或失焦。"""
    return [pointer(x, y), dict(type='right_mouse', down=True), *extra,
            dict(type='right_mouse', down=False), dict(type='pointer_leave')]


def seals_played(state):
    """只统计由封印改变产生的音效。"""
    return [tag for cmd in state['audio']['commands']
            if (tag := cmd.get('Play', {}).get('tag')) in ('SEAL_ON', 'SEAL_OFF')]


class SkillSlots(unittest.TestCase):
    """每项测试都在独立数据库和独立端口运行。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui

    def test_invalid_seal_encoding(self):
        """两字符字段必须都是十六进制数字，带正号的值即使累加校验相符也应忽略。"""
        peer = self.peer()
        peer.roster()
        peer.create('封印格式')
        peer.close()
        section = QuickSlotMachine().character_section('test', '封印格式', 0)
        value = '00'*46 + '+1' + '00'*(222-47) + '01'
        cfg = self.root/'DNF.cfg'
        cfg.write_text(f'[{section}]\nSKILL COMMAND SEAL={value}\n', encoding='utf-16')
        before = cfg.read_bytes()
        with patch.dict(os.environ, DNF_CONFIG_DIR=str(self.root)):
            result, _ = self.ui(ENTER)
        self.assertFalse(sealed(result))
        self.assertEqual(cfg.read_bytes(), before)

    def test_concurrent_seal_saves(self):
        """两个独立账号同时改同一个配置文件，重进后各自读取本角色的封印。"""
        from test_party import PartyTests
        accounts = [PartyTests.player(self, name, False) for name in ('封印甲', '封印乙')]
        sample = dict(type='checkpoint', name='read')
        actions = [ENTER + right(x, 451)*3 + [sample] for x in (390,420)]
        with patch.dict(os.environ, DNF_CONFIG_DIR=str(self.root)):
            saved = PartyTests.clients(self, accounts, actions)
            restored = PartyTests.clients(self, accounts, [ENTER + [sample]]*2)
        for pair in (saved, restored):
            self.assertEqual([sealed(result['read']) for result in pair], [{5}, {46}])

    def test_command_mode_cursor(self):
        """点击技能栏底部按钮后，指针在空格和快捷栏保持对应动画，退出模式后恢复。"""
        peer = self.peer()
        peer.roster()
        peer.create('技能光标')
        peer.close()
        down, up = [dict(type='mouse', down=value) for value in (True, False)]
        events = ENTER + [dict(type='key', key='K'), pointer(410, 379),
                          dict(type='checkpoint', name='normal')]
        for x, name in ((410, 'lock'), (490, 'unlock')):
            events += [pointer(x, 379), down, up, dict(type='checkpoint', name=name+'-button'),
                       pointer(365, 255), dict(type='checkpoint', name=name),
                       pointer(420, 451), down, dict(type='checkpoint', name=name+'-down'),
                       up, dict(type='checkpoint', name=name+'-up')]
        events += [dict(type='key', key='Escape'), pointer(365, 255),
                   dict(type='checkpoint', name='reset')]
        result, _ = self.ui(events)
        points = result['checkpoints']
        frames = {name: state['ui']['cursor']['frame'] for name, state in points.items()}
        self.assertEqual((frames['normal'], frames['reset']), (62, 62))
        for name, last in (('lock', 160), ('unlock', 164)):
            for suffix in ('-button', '', '-up'):
                self.assertIn(frames[name+suffix], range(last-3, last+1))
            self.assertEqual(frames[name+'-down'], last)
        self.assertEqual(sealed(points['lock-up']), {46})
        self.assertEqual(sealed(points['unlock-up']), set())

    def test_cancel_command_cursor(self):
        """右键在快捷栏、K 窗口和地图取消模式，取消后下一次右键才切换封印。"""
        peer = self.peer()
        peer.roster()
        peer.create('取消封印')
        peer.close()
        down, up = [dict(type='mouse', down=value) for value in (True, False)]
        events = ENTER + [dict(type='key', key='K')]
        for name, x, y in [('bar', 420, 451), ('panel', 367, 138), ('map', 170, 274)]:
            events += [pointer(410, 379), down, up, dict(type='checkpoint', name=name+'-armed')]
            events += right(x, y) + [pointer(365, 255), dict(type='checkpoint', name=name)]
        events += right(420, 451) + [dict(type='checkpoint', name='normal')]
        # 从另一个槽按下，解除命中释放格。重复解除不能反向封印。
        events += [pointer(490, 379), down, up, pointer(390, 451), down, pointer(420, 451), up,
                   dict(type='checkpoint', name='cross'), down, up, dict(type='checkpoint', name='repeat')]
        points = self.ui(events)[0]['checkpoints']
        for name in ('bar', 'panel', 'map'):
            self.assertIn(points[name+'-armed']['ui']['cursor']['frame'], range(157, 161))
            self.assertEqual(points[name]['ui']['cursor']['frame'], 62)
            self.assertFalse(sealed(points[name]))
            self.assertFalse(seals_played(points[name]))
        self.assertEqual(sealed(points['normal']), {46})
        for name in ('cross', 'repeat'):
            self.assertFalse(sealed(points[name]))
            self.assertIn(points[name]['ui']['cursor']['frame'], range(161, 165))

    def test_command_seal_persistence(self):
        """封印按技能号保存，跨客户端进程和换位仍有效，不污染同职业的其他角色。"""
        peer = self.peer()
        peer.roster()
        peer.create('封印验证')
        peer.create('封印隔离')
        peer.close()
        cfg = self.root/'DNF.cfg'
        cfg.write_text('[DNF COMMON]\nCONFIG VERSION=1\n', encoding='ascii')
        events = ENTER + right(550, 451)
        events += right(420, 451, [dict(type='window_focus', value=False),
                                   dict(type='window_focus', value=True)])
        events += drag((420, 451), (420, 451), right(420, 451))
        events += [dict(type='checkpoint', name='ignored')]
        events += right(420, 451, [dict(type='tick', milliseconds=90),
                                   dict(type='checkpoint', name='pressed')])
        events += [dict(type='checkpoint', name='sealed')]
        events += drag((420, 451), (390, 415))
        with patch.dict(os.environ, DNF_CONFIG_DIR=str(self.root)):
            saved, _ = self.ui(events, 'save')
            for name in ['ignored', 'pressed']:
                self.assertEqual(sealed(saved['checkpoints'][name]), set())
            self.assertEqual(sealed(saved['checkpoints']['sealed']), {46})
            self.assertEqual(seals_played(saved), ['SEAL_ON'])
            self.assertEqual(sealed(saved), {46})
            self.assertEqual(bar(saved)[216], 46)
            text = cfg.read_text(encoding='utf-16')
            self.assertIn('[DNF COMMON]\nCONFIG VERSION=1\n', text)
            section = QuickSlotMachine().character_section('test', '封印验证', 0)
            self.assertIn(f'[{section}]', text)
            data = bytes.fromhex(text.split('SKILL COMMAND SEAL=')[1].splitlines()[0])
            self.assertEqual(data, bytes(46) + b'\x01' + bytes(222-47) + b'\x01')
            if os.name == 'nt':
                import ctypes
                buf = ctypes.create_string_buffer(222)
                self.assertTrue(ctypes.windll.kernel32.GetPrivateProfileStructW(
                    section, 'SKILL COMMAND SEAL', buf, len(buf), str(cfg)))
                self.assertEqual(buf.raw, data[:-1])
            self.stop()
            self.start()
            events = ENTER + [dict(type='checkpoint', name='restore')]
            events += [dict(type='key', key='Escape'), dict(type='click', control='system:character'), dict(type='wait_server'),
                       dict(type='key', key='ArrowRight'), dict(type='key', key='Enter'),
                       dict(type='wait_server')]
            other, _ = self.ui(events, 'other')
            restored = other['checkpoints']['restore']
            self.assertEqual(bar(restored), {0: 5, 2: 169, 216: 46})
            self.assertEqual(sealed(restored), {46})
            self.assertEqual(seals_played(restored), [])
            self.assertEqual(bar(other)[1], 46)
            self.assertEqual(sealed(other), set())
            unlocked, _ = self.ui(ENTER + right(390, 415), 'unlock')
            self.assertEqual(sealed(unlocked), set())
            self.assertEqual(seals_played(unlocked), ['SEAL_OFF'])
            self.assertEqual(sealed(self.ui(ENTER, 'again')[0]), set())

    def test_empty_command_and_covered_slot(self):
        """魔法星弹的原始指令为空，窗口遮挡的技能不接收右键。"""
        peer = self.peer()
        peer.roster()
        peer.create('空指令', 3)
        peer.close()
        events = ENTER + right(390, 451)
        events += [dict(type='key', key='I'), pointer(440, 30), dict(type='mouse', down=True),
                   pointer(440, 165), dict(type='mouse', down=False)]
        events += right(420, 451)
        with patch.dict(os.environ, DNF_CONFIG_DIR=str(self.root)):
            result, _ = self.ui(events)
        self.assertEqual(bar(result), {0: 11, 1: 12, 2: 169})
        self.assertEqual(sealed(result), set())
        self.assertEqual(seals_played(result), [])
        self.assertFalse((self.root/'DNF.cfg').exists())

    def test_sealed_commands_and_shortcut(self):
        """真实副本中封印只禁止指令，快捷键仍扣蓝、冷却。解封后再次用 Z 和 ↓+C。"""
        peer = self.peer()
        peer.roster()
        peer.create('指令施放')
        peer.close()

        def check(name):
            """记录同帧 HUD 和实际地下城角色。"""
            return dict(type='checkpoint', name=name)

        events = gate_events()
        events[3:3] = right(420, 451) + drag((420, 451), (390, 415))
        events += [dict(type='click', control='worldmap-start'), dict(type='wait_server'),
                   dict(type='pointer_leave'), dict(type='tick', milliseconds=1000),
                   dict(type='wait_server'), dict(type='tick', milliseconds=2400),
                   dict(type='tick', milliseconds=32), check('start'),
                   key('KeyZ', True), check('blocked'), key('KeyZ', False),
                   key('KeyQ', True), check('shortcut'), key('KeyQ', False)]
        events += right(390, 415, [dict(type='tick', milliseconds=32)])
        events += [check('unlock'), dict(type='tick', milliseconds=3000), check('ready'),
                   key('KeyZ', True), check('command'), key('KeyZ', False),
                   dict(type='tick', milliseconds=3000), key('ArrowDown', True),
                   key('KeyC', True), check('back')]
        with patch.dict(os.environ, DNF_CONFIG_DIR=str(self.root)):
            result, _ = self.ui(events)
        states = result['checkpoints']
        d = {k: v['dungeon'] for k,v in states.items()}
        self.assertEqual(sealed(states['blocked']), {46})
        self.assertEqual(d['start']['mp'], d['blocked']['mp'])
        self.assertFalse(d['blocked']['z_cooling'])
        self.assertTrue(d['shortcut']['z_cooling'])
        self.assertLess(d['shortcut']['mp'], d['blocked']['mp'])
        self.assertEqual(sealed(states['unlock']), set())
        self.assertTrue(d['unlock']['z_cooling'])
        self.assertFalse(d['ready']['z_cooling'])
        self.assertTrue(d['command']['z_cooling'])
        self.assertLess(d['command']['mp'], d['ready']['mp'])
        self.assertEqual((d['back']['state'], d['back']['jump_mode']), ('Jump', 1))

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
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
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
        events += [dict(type='checkpoint', name='swap'), dict(type='key', key='Escape'), dict(type='click', control='system:character')] + ENTER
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
        """冷却中从 Q 互换至 A，逐像素核对灰图、居中读秒、原遮罩和到期闪光。"""
        peer = self.peer()
        peer.roster()
        peer.create('快捷验证')
        peer.close()
        # 默认 27900 的子类 2 读取 CHR 物理冷却单精度倍率 1.05，按原 x87 路径截断。
        import struct
        duration = int(2000 * struct.unpack('<f', struct.pack('<f', 1.05))[0])
        remaining_at_swap = duration - 598

        def check(name):
            """截图和状态来自同一离屏帧。"""
            return dict(type='checkpoint', name=name, screenshot=str(self.root/(name+'.png')))

        events = gate_events()
        events[3:3] = drag((420, 452), (389, 416)) + right(389, 416)
        events += [dict(type='click', control='worldmap-start'), dict(type='wait_server'),
                   dict(type='pointer_leave'), dict(type='tick', milliseconds=1000),
                   dict(type='wait_server'), dict(type='tick', milliseconds=2400),
                   dict(type='tick', milliseconds=32), key('KeyS', True), key('KeyS', False),
                   key('F1', True), key('F1', False), check('empty'),
                   key('KeyQ', True), dict(type='tick', milliseconds=598), check('used')]
        events += drag((389, 416), (390, 451))
        events += [check('swapped'), key('KeyQ', False), key('KeyA', True), check('retry')]
        samples = [('over', 1001, '2'), ('second', 1000, '1'), ('below', 999, '0.9'),
                   ('tenths', 599, '0.6'), ('tenth', 100, '0.1'), ('final', 1, '0.1')]
        previous = remaining_at_swap
        for name, remaining, _ in samples:
            events += [dict(type='tick', milliseconds=previous - remaining), check(name)]
            previous = remaining
        events += [dict(type='tick', milliseconds=previous), check('flash'),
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
        with patch.dict(os.environ, DNF_CONFIG_DIR=str(self.root)):
            data, _ = self.ui(events)
        states = data['checkpoints']
        self.assertEqual(sealed(states['used']), {46})
        self.assertEqual(sealed(states['swapped']), {46})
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
        for name, remaining, text in [('used', remaining_at_swap, '2'), ('swapped', remaining_at_swap, '2'),
                                      ('retry', remaining_at_swap, '2'), *samples, ('flash', 0, ''),
                                      ('last', -449, ''), ('ready', -450, ''), ('again', duration, '3')]:
            slot = states[name]['game_ui']['hud']['skill_slots'][6 if name == 'used' else 0]
            icon = slot['icon']
            self.assertEqual((icon['duration_ms'], icon['remaining_ms']), (duration, remaining), name)
            self.assertEqual(icon['disabled'] is not None, remaining > 0, name)
            mask, alpha, flash = native.cooldown(duration, remaining)
            x, y = (378, 405) if name == 'used' else (378, 441)

            def composite(background):
                """在黑白底各绘制一次，以排除能透出副本地图的透明角点。"""
                ref.canvas = bytearray([background])*(WIDTH*HEIGHT*3)
                if y == 405:
                    ref.sprite('interface/exskillquickslot.img', 0, (x, y))
                ref.sprite('character/swordman/effect/skillicon.img', 95 if text else 94, (x, y))
                level = 83 if text else 60
                ref.sprite('interface/skillbuywindow.img', level, (x+9, y))
                ref.sprite('interface/skillbuywindow.img', level+2, (x+24, y))
                ref.sprite('interface/base.img', 0x9c, (x, y))
                if mask is not None:
                    ref.sprite('interface/base.img', 84, (x, y), alpha=alpha, clip=(x, y, x+28, y+mask))
                if flash is not None:
                    ref.sprite('common/etc/cooltimeend.img', flash, (x, y), effect=2)
                if text:
                    height = max(font.height for font in ref.fonts)
                    ref.outlined_text(text, (x + 14 - ref.text_width(text)//2, y + 14 - height//2))
                ref.sprite('interface/option/shortcut.img', slot['key'], (x, y))
                return ref.canvas

            black, white = composite(0), composite(255)
            path = self.root/(name+'.png')
            actual = b''.join(png(path)[2])
            (destination/(name+'.png')).write_bytes(path.read_bytes())
            checked = 0
            for row in range(y, y+28):
                for col in range(x, x+28):
                    start = (row*WIDTH+INSET+col)*3
                    pixel = slice(start, start+3)
                    if black[pixel] == white[pixel]:
                        self.assertEqual(actual[pixel], black[pixel], (name, row, col))
                        checked += 1
            self.assertGreaterEqual(checked, 28*28-4)

    def test_touch_cooldown_pixels(self):
        """核对技能环上挑的普通帧、禁用帧与居中数字，四个透明角点露出底盘。"""
        from test_mobile_touch import LORIEN, play as touch_play, save, tick
        peer = self.peer()
        peer.roster()
        peer.create('技能环读秒')
        peer.close()
        events = gate_events() + LORIEN + [
            save('touch-ready', self.root), key('KeyS', True), tick(599), key('KeyS', False),
            save('touch-used', self.root), tick(910), save('touch-tenths', self.root),
            tick(590), save('touch-end', self.root),
        ]
        touch_play(self.root, events, self.address)
        ref = TownReference()
        cx, cy = WIDTH - INSET - 214 + 124*26//100, 308
        for name, text in [('touch-ready', ''), ('touch-used', '2'), ('touch-tenths', '0.6'), ('touch-end', '')]:
            ref.canvas = bytearray(WIDTH*HEIGHT*3)
            ref.sprite('character/swordman/effect/skillicon.img', 95 if text else 94, (cx-14, cy-14))
            if text:
                height = max(font.height for font in ref.fonts)
                ref.outlined_text(text, (cx - ref.text_width(text)//2, cy - height//2))
            actual = b''.join(png(self.root/(name+'.png'))[2])
            for y in range(cy-14, cy+14):
                width = 13 if y in (cy-14, cy+13) else 14
                start = (y*WIDTH + INSET + cx - width)*3
                row = slice(start, start + width*6)
                self.assertEqual(actual[row], ref.canvas[row], (name, y))

    def test_materials_and_attack_cancel(self):
        """一枚无色只够猛龙。普攻中强制上挑仍可用，未学强制鬼斩时鬼斩变灰。"""
        from test_mobile_touch import LORIEN, save, tick
        peer = self.peer()
        peer.roster()
        peer.create('灰显条件')
        peer.close()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60,grow_type=1')
            for skill, slot in [(72, 216), (73, 217)]:
                db.execute('INSERT INTO character_skills SELECT character_id,?,1 FROM characters', (skill,))
                db.execute('INSERT INTO character_skill_slots SELECT character_id,?,? FROM characters',
                           (skill, slot))
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                       'SELECT character_id,0,74,3037,1,0 FROM characters')
        events = gate_events()
        events[3:3] = [save('town')]
        events += LORIEN + [save('ready'), key('KeyX', True), tick(30), save('swing'),
                            key('KeyX', False), tick(1600), save('after')]
        states = self.ui(events)[0]['checkpoints']
        self.assertEqual(states['swing']['dungeon']['state'], 'NormalAttack')
        for name in ('town', 'ready', 'swing', 'after'):
            state = states[name]
            icons = {s['icon']['id']: s['icon'] for s in state['game_ui']['hud']['skill_slots'] if s['icon']}
            self.assertEqual(set(icons), {5, 46, 169, 72, 73})
            grey = {i for i, icon in icons.items() if icon['disabled']}
            self.assertEqual(grey, {5, 72, 73} if name == 'swing' else {73}, name)
            self.assertTrue(all(icon['remaining_ms'] <= 0 for icon in icons.values()))
            self.assertEqual(state['game_ui']['data']['inventory']['spaces']['0']['74']['additional'], 1)


class ShortcutKeys(unittest.TestCase):
    """确认原输入判定和各职业动作入口。"""
    def test_level_groups(self):
        """执行原图组初始化和取值分支，覆盖加级优先级、指定等级与禁用。"""
        native = QuickSlotMachine()
        for args, expected in [((1, 1), (60, 1)), ((3, 2), (60, 2)),
                               ((1, 1, True), (71, 1)), ((1, 2, True), (107, 2)),
                               ((1, 2, False, True), (83, 2)), ((1, 2, False, False, 3), (60, 3))]:
            self.assertEqual(native.level_label(*args), expected)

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
