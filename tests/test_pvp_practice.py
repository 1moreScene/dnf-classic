"""临时频道的决斗练习回放。通过正式决斗场入口和宽屏鼠标路径驱动本机战斗。"""
import json
import os
import subprocess
import unittest
from pathlib import Path
from unittest.mock import patch

import test_pvp as pvp
from test_options import ENTER, click
from test_pvp_wide import channel, wait
from test_skill_quickslot import drag


def tick(ms):
    """只推进回放时钟，选角和练习房快照另按控件等待。"""
    return dict(type='tick', milliseconds=ms)


def settle():
    """训练菜单开始滑动一帧，再走完 300 毫秒。"""
    return [tick(16), tick(300)]


def start_round():
    """等待换场遮罩和第一帧战斗更新结束。"""
    return [click('pvp:ready'), *settle(), tick(1400), tick(16), wait('pvp:practice-reset')]


def practice(frame):
    """取实际对手和玩家的战斗状态，避免只验证按钮显示值。"""
    return frame['dungeon']['pvp']['practice']


class Practice(unittest.TestCase):
    """独立角色库，离屏客户端只通过命令 53、55 进出练习。"""

    tearDown = pvp.Pvp.tearDown
    start = pvp.Pvp.start
    stop = pvp.Pvp.stop
    peer = pvp.Pvp.peer
    players = pvp.Pvp.players
    select = pvp.Pvp.select
    ui = pvp.Pvp.ui

    def setUp(self):
        """每次运行输出独立画面，重复验证也不会覆盖上一轮截图。"""
        pvp.Pvp.setUp(self)
        if target := os.environ.get('DNF_PVP_SCREENSHOTS'):
            folder = Path(target) / self.root.name
            folder.mkdir(parents=True, exist_ok=True)
            self.enterContext(patch.dict(os.environ, DNF_PVP_SCREENSHOTS=str(folder)))

    def lobby(self, items=()):
        """创建单人角色，按指定穿戴进入决斗频道大厅。"""
        host = self.peer()
        host.roster()
        host.create('练习甲')
        host.close()
        pvp.seed_items(self.root, items)
        return ENTER + channel() + [wait('pvp:practice')]

    def enter(self):
        """练习从空大厅开始，不需要客人或频道里的陪练号。"""
        return self.lobby() + [click('pvp:practice'), wait('pvp:ready')]

    def test_creature_waiting_map_clock(self):
        """携带宠物在大厅停留后进练习和普通房，换图清零时钟仍能跟随并绘制。"""
        report, _ = self.ui(self.lobby([(3, 19, 63003, 0, 0)]) + [
            tick(1200), pvp.shot('pet-lobby'),
            click('pvp:practice'), wait('pvp:ready'), tick(30), pvp.shot('pet-waiting'),
            *start_round(), click('pvp:practice-menu'), *settle(), tick(1000),
            pvp.shot('pet-paused'), click('pvp:practice-menu'), *settle(),
            click('pvp:practice-reset'), *settle(), tick(1700), pvp.shot('pet-reset'),
            click('pvp:practice-menu'), *settle(),
            click('pvp:close'), wait('pvp:ready'), tick(30), pvp.shot('pet-return'),
            click('pvp:close'), wait('pvp:create'), tick(1200),
            click('pvp:create'), click('pvp:confirm'), wait('pvp:map'),
            tick(30), pvp.shot('pet-normal'), click('pvp:close'), wait('pvp:create'),
        ])
        points = report['checkpoints']
        owner = points['pet-lobby']['town']['entry']['actor_id']
        for name, frame in points.items():
            self.assertIn(f'creature-{owner}-0', frame['control_names'], name)

    def test_practice(self):
        """单项开关、调节延迟、展开暂停、复位和两次返回。"""
        report, _ = self.ui(self.enter() + [
            pvp.shot('practice-room'), click('practice:stuck'), click('practice:delay'),
            pvp.shot('practice-picked'), *start_round(), pvp.shot('practice-play'),
            click('pvp:practice-menu'), *settle(), pvp.shot('practice-menu'),
            click('practice:recovery'), click('practice:stuck'), tick(1000), pvp.shot('practice-paused'),
            click('pvp:practice-menu'), *settle(), tick(16), pvp.shot('practice-resume'),
            click('pvp:practice-reset'), *settle(), tick(1700), pvp.shot('practice-reset'),
            click('pvp:practice-menu'), *settle(),
            # 854 列下轨道中心 (357,272)，按住跨越重绘后拖出左右端点。
            *drag((357, 272), (440, 272), [tick(30)]), pvp.shot('practice-maximum'),
            *drag((357, 272), (280, 272), [tick(30)]), pvp.shot('practice-zero'),
            click('pvp:close'), wait('pvp:ready'),
            pvp.shot('practice-waiting'), click('pvp:close'), wait('pvp:create'), pvp.shot('practice-back'),
        ])
        cp = report['checkpoints']
        play = practice(cp['practice-play'])
        self.assertEqual(play['id'], 5301)
        self.assertFalse(play['ai'])
        self.assertAlmostEqual(play['delay_ms'], 300, delta=4)
        self.assertEqual(play['protection'], [True, True, True, True, False])
        self.assertEqual(play['protection'], play['opponent_protection'])
        paused = practice(cp['practice-paused'])
        self.assertTrue(paused['paused'])
        self.assertEqual(paused['time'], practice(cp['practice-menu'])['time'])
        self.assertEqual(paused['protection'], [True, True, True, False, True])
        for key in ('practice-resume', 'practice-reset'):
            after = practice(cp[key])
            self.assertEqual(after['opponent_protection'], paused['protection'])
            self.assertEqual(after['protection'], paused['protection'])
            self.assertEqual(after['delay_ms'], play['delay_ms'])
            self.assertFalse(after['paused'])
        self.assertEqual(practice(cp['practice-maximum'])['delay_ms'], 600)
        self.assertEqual(practice(cp['practice-zero'])['delay_ms'], 0)
        self.assertIsNone(cp['practice-waiting']['dungeon'])
        self.assertNotIn('practice:delay', cp['practice-back']['control_names'])

    def test_private_room(self):
        """同时保留一间普通房，练习房不能入座、准备、记败或结算，退出后房主恢复公开目录。"""
        host, guest = self.players(2)
        name = pvp.chars.wire_string('正在进行决斗练习')
        self.assertEqual(pvp.request(host, 53, bytes(1) + name + bytes([0, 0, 0, 1])), bytes([1]))
        owned = pvp.until(host, 0, 41)
        self.assertEqual(owned[:2], bytes([1, 0]))
        self.assertEqual(owned[5:5 + len(name)], name)
        self.assertEqual(owned[5 + len(name) + 4], 5)
        self.assertEqual(pvp.request(guest, 54, owned[2:4] + bytes(1))[0], 0)
        self.assertEqual(pvp.request(guest, 53, bytes([1, 0, 0, 0, 0])), bytes([1]))
        public = pvp.until(guest, 0, 41)
        self.assertEqual(public[:2], bytes([1, 0]))
        self.assertNotEqual(public[2:4], owned[2:4])
        for op, data in ((56, b'\1'), (57, b'\1'), (58, bytes(2)), (60, b'')):
            self.assertEqual(pvp.request(host, op, data)[0], 0)
        self.assertEqual(pvp.request(host, 55, bytes([0, 254])), bytes([1]))
        self.assertEqual(pvp.until(host, 0, 41), public)

    def test_practice_selection(self):
        """九个地图入口、八个对手、AI 开关、全部保护禁用以及退房恢复默认。"""
        opponents = (5301, 20402, 10401, 20002, 15206, 604, 600, 5004)
        commands = self.enter()
        switches = ('standing', 'air', 'down', 'recovery', 'stuck')
        commands.extend(click(f'practice:{name}') for name in switches)
        page = 1
        for i in range(1, 10):
            commands.append(click('pvp:map'))
            if page != i // 4:
                commands.append(click('pvp:map-next' if page < i // 4 else 'pvp:map-prev'))
                page = i // 4
            commands.extend([
                click(f'pvp:choice:{i}'), click('pvp:map-confirm'),
                click(f'pvp:practice-apc:{i % 8}'), click(f'pvp:practice-ai:{i % 2}'),
                *start_round(), pvp.shot(f'practice-map-{i}'),
                click('pvp:practice-menu'), *settle(),
            ])
        commands.extend([
            click('pvp:close'), wait('pvp:ready'), click('pvp:close'), wait('pvp:create'),
            click('pvp:practice'), wait('pvp:ready'), *start_round(), pvp.shot('practice-reenter'),
        ])
        report, _ = self.ui(commands)
        cp = report['checkpoints']
        paths = set()
        for i in range(1, 10):
            frame = cp[f'practice-map-{i}']
            paths.add(frame['dungeon']['map_path'])
            state = practice(frame)
            self.assertEqual(state['id'], opponents[i % 8])
            self.assertEqual(state['ai'], bool(i % 2))
            self.assertEqual(state['protection'], [False] * 5)
            self.assertEqual(state['opponent_protection'], [False] * 5)
            self.assertGreater(state['opponent_hp'], 0)
        self.assertEqual(len(paths), 9)
        defaults = practice(cp['practice-reenter'])
        self.assertEqual(defaults['id'], opponents[0])
        self.assertEqual(defaults['protection'], [True] * 5)
        self.assertEqual(defaults['opponent_protection'], [True] * 5)
        self.assertEqual(defaults['delay_ms'], 0)

    def test_hit_delay(self):
        """练习酒馆中按方向键走近陪练，普攻命中在滑杆选定的时间后才扣血。"""
        actions = self.enter() + [
            click('pvp:map'), click('pvp:map-prev'), click('pvp:choice:3'), click('pvp:map-confirm'),
            click('practice:delay'), *start_round(), dict(type='stream_inputs'),
        ]
        path = self.root / 'practice.json'
        path.write_text(json.dumps(actions), encoding='utf8')
        chars = pvp.chars
        log = self.root / 'practice.log'
        with log.open('w', encoding='utf8') as errors, subprocess.Popen([
            str(chars.CLIENT), '--characters', '--account', 'test', '--server', '%s:%d' % self.address,
            '--events', str(path), '--inspect',
        ], cwd=chars.ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=errors, text=True,
            encoding='utf8', env=dict(os.environ, DNF_PASSWORD=chars.FIXTURE_PASSWORD,
                                      DNF_CONFIG_DIR=str(self.root))) as client:
            try:
                def frame(**keys):
                    """只发送按键和时间，取双方实际位置、伤害和战斗时钟。"""
                    client.stdin.write(json.dumps(dict(keys=keys, ms=20)) + '\n')
                    client.stdin.flush()
                    line = client.stdout.readline()
                    if not line:
                        self.fail(log.read_text('utf8')[-1400:])
                    return json.loads(line)['pvp']['practice']

                state = frame()
                for _ in range(240):
                    x, y, _ = state['position']
                    tx, ty, _ = state['opponent_position']
                    state = frame(ArrowRight=tx-x > 50, ArrowLeft=x-tx > 50,
                                  ArrowDown=ty-y > 6, ArrowUp=y-ty > 6)
                    if abs(tx-x) <= 50 and abs(ty-y) <= 6:
                        break
                else:
                    self.fail(f'未能走近练习对象 {state}')
                for _ in range(6):
                    state = frame()
                delay = state['delay_ms']
                self.assertEqual(delay, 300)
                hp = state['opponent_hp']
                # 普攻仍受 STUCK 影响，允许回避后再按一次攻击键。
                for _ in range(5):
                    at = None
                    for i in range(60):
                        state = frame(KeyX=i == 0)
                        if state['pending'] and at is None:
                            at = state['time']
                            self.assertEqual(state['opponent_hp'], hp)
                        if state['opponent_hp'] < hp:
                            self.assertIsNotNone(at)
                            self.assertEqual(state['time'] - at, delay)
                            self.assertEqual(state['pending'], 0)
                            return
                self.fail(f'未交付有效命中 {state}')
            finally:
                client.terminate()
                client.wait(timeout=10)
