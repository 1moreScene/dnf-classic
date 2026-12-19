"""用正式客户端的按键和怪物主体帧验证暗黑雷鸣废墟的主动攻击和受击恢复。"""
import json
import math
import os
import subprocess
import unittest

import test_career_dungeons as career
import test_characters as characters
from test_dungeon_battle import walk


class MonsterReaction(unittest.TestCase):
    """复用隐藏图任务存档，房间、位置、受击和后续动作由游戏产生。"""
    setUp = career.CareerDungeons.setUp
    tearDown = career.CareerDungeons.tearDown
    start = career.CareerDungeons.start
    stop = career.CareerDungeons.stop
    peer = career.CareerDungeons.peer
    create = career.CareerDungeons.create

    def test_dark_sunderland(self):
        """走进普通级首房，上挑后松键，等待同一只僵尸反弹、躺地并起身。"""
        self.in_first_room(self.check_recovery)

    def test_zombie_attack(self):
        """只走近不出招，检查僵尸自主选择的攻击能播完并释放玩家。"""
        self.in_first_room(self.check_attack)

    def in_first_room(self, check):
        """让频道选择暗黑雷鸣废墟的首房，随后用正式客户端读取战斗状态。"""
        self.create(active=(), done=(101, 201, 202, 203))
        events = career.CareerDungeons.gran_gate() + [
            dict(type='click', control='worldmap-dungeon-6'), dict(type='click', control='worldmap-start'),
            dict(type='wait_server'), dict(type='tick', milliseconds=1000), dict(type='wait_server'),
            dict(type='tick', milliseconds=2400), dict(type='stream_inputs')]
        path = self.root / 'zombie.json'
        path.write_text(json.dumps(events), encoding='utf8')
        command = [characters.CLIENT, '--characters', '--account', 'test', '--server',
                   '%s:%d' % self.address, '--events', path, '--inspect']
        with subprocess.Popen(command, cwd=characters.ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              text=True, encoding='utf8', env=dict(os.environ, DNF_CONFIG_DIR=str(self.root),
                                                                  DNF_PASSWORD=characters.FIXTURE_PASSWORD)) as client:
            try:
                check(client)
                client.communicate('null\n', timeout=30)
                self.assertEqual(client.returncode, 0)
            finally:
                if client.poll() is None:
                    client.kill()

    def check_attack(self, client):
        """固定观察首次主动出招的 UID，避免把另一只僵尸的站立当作收招。"""
        keys, held, uid, samples = {}, [], None, []
        for tick in range(420):
            keys = {k: k in held for k in set(keys) | set(held)}
            client.stdin.write(json.dumps(dict(ms=32, keys=keys)) + '\n')
            client.stdin.flush()
            r = json.loads(client.stdout.readline())
            self.assertIn(r['map_index'], (2801, 2802))
            monsters = [m for m in r['battle']['monsters'] if m['index'] == 210]
            held = []
            if uid is None:
                x, y, _ = r['position']
                m = min(monsters, key=lambda m: math.dist(m['position'][:2], (x, y)))
                if not m['state'].startswith('Attack('):
                    tx, ty, _ = m['position']
                    if abs(tx - x) > 44 or abs(ty - y) > 8:
                        held = walk(tx - x, ty - y)
                    continue
                uid = m['uid']
            m = next(m for m in monsters if m['uid'] == uid)
            sample = (m['state'], m['frame'], r['state'])
            if not samples or samples[-1][1:] != sample:
                samples.append((tick * 32, *sample))
            if m['state'] in ('Waiting', 'Moving') and r['state'] != 'Down':
                break
        self.assertIsNotNone(uid)
        self.assertIn(samples[-1][1], ('Waiting', 'Moving'), samples)
        self.assertNotEqual(samples[-1][3], 'Down', samples)
        self.assertGreater(len({s[2] for s in samples if s[1] == samples[0][1]}), 1, samples)
        self.assertLess(samples[-1][0] - samples[0][0], 4000, samples)

    def check_recovery(self, client):
        """跟踪首次浮空的 UID，落地后不能再显示起手帧或等待两段长帧自然结束。"""
        keys, held, samples = {}, [], []
        uid = None
        rest = 0
        for tick in range(420):
            keys = {key: key in held for key in set(keys) | set(held)}
            client.stdin.write(json.dumps(dict(ms=32, keys=keys)) + '\n')
            client.stdin.flush()
            r = json.loads(client.stdout.readline())
            held = []
            if tick == 0:
                self.assertIn(r['map_index'], (2801, 2802))
            monsters = r['battle']['monsters']
            if uid is None:
                target = next((m for m in monsters if m['index'] == 210 and m['state'] == 'Damage'
                               and m['position'][2] > 0 and m['hp'] > 0), None)
                if target:
                    uid = target['uid']
                else:
                    x, y, _ = r['position']
                    tx, ty, _ = min((m['position'] for m in monsters if m['index'] == 210),
                                    key=lambda p: math.dist(p[:2], (x, y)))
                    dx, dy = tx - x, ty - y
                    if abs(dx) < 93 and abs(dy) < 16 and r['facing'] == ('Left' if dx < 0 else 'Right'):
                        rest += 1
                        if rest >= 12 and tick % 2 == 0:
                            held = ['KeyS']
                    else:
                        rest = 0
                        held = walk(dx, dy)
                    continue
            m = next(m for m in monsters if m['uid'] == uid)
            self.assertGreater(m['hp'], 0)
            sample = (m['state'], m['frame'])
            if not samples or samples[-1][1:] != sample:
                samples.append((tick * 32, *sample))
            if m['state'] != 'Damage':
                break
        self.assertIsNotNone(uid)
        self.assertEqual(samples[-1][1], 'Sitting', samples)
        self.assertEqual([s[2] for s in samples[:-1]], [0, 1, 2, 3, 4], samples)
        self.assertAlmostEqual(samples[-1][0] - samples[-2][0], 1000, delta=32)
