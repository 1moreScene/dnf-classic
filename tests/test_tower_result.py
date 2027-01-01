"""从临时频道点选两塔。逐层清场后由客户端消费三条通知并在宽屏画布上检查每个阶段。"""
import json
import os
from pathlib import Path
import subprocess
import time
import unittest
from contextlib import closing

import mysql_database
import test_apc_tower as tower
import test_characters as characters
from test_dungeon_battle import walk as approach
from test_chat_input import key, text
from viewport import check_frame


def tick(ms):
    """推进正式客户端的界面时钟，不推进服务器结算时钟。"""
    return dict(type='tick', milliseconds=ms)


def enter(dungeon):
    """经西海岸进入亡者峡谷并点击实际地下城入口。"""
    events = tower.ENTER + tower.enter_street()
    for direction, ms in [('Down', 590), ('Left', 1480), ('Up', 950),
                          ('Up', 500), ('Left', 2200), ('Left', 5400)]:
        events += tower.walk(direction, ms) + [tick(1800)]
    if dungeon == 11001:
        events += [dict(type='click', control='worldmap-dungeon-1'), tick(1100)]
    sync = dict(type='wait_server')
    return events + [dict(type='click', control='worldmap-start'), sync, tick(1000), sync,
                     tick(2400), tick(16), sync, tick(16), dict(type='wait_status', tower_floor=1)]


class TowerResultFrames(unittest.TestCase):
    """使用临时角色和数据库，清场命令仅替代攻击，结算和发牌全部由频道执行。"""
    base = tower.TowerSelection
    setUp, start, stop, tearDown, peer = base.setUp, base.start, base.stop, base.tearDown, base.peer
    daily_items_claimed = False

    def run_tower(self, dungeon, total, limit, *, defeat=None):
        """等待 169 两次确认，等最后一层清场或战斗中死亡触发正常的整塔结算。"""
        with closing(self.peer()) as p:
            p.roster()
            self.assertEqual(p.create('试炼')[0], b'\1')
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.execute('INSERT INTO character_area SELECT character_id,3,2,474,234,5 FROM characters')
        destination = Path(os.environ.get('DNF_TOWER_FRAMES', self.root)).resolve()
        destination.mkdir(exist_ok=True, parents=True)
        files = {}

        def capture(stage):
            """每一帧保留独立文件名，避免覆盖另一座塔或前一次实测。"""
            path = destination / f'{dungeon}-{defeat or "clear"}-{stage}.png'
            files[stage] = path
            return dict(type='checkpoint', name=stage, screenshot=str(path))

        events = enter(dungeon)
        for n in range(1, (defeat or total) + 1):
            events += [tick(10200), tick(32), dict(type='wait_status', tower_floor=n, tower_stage=1)]
            if n == defeat:
                events += [dict(type='stream_inputs')]
                break
            events += [key(), text('//killall'), key(), dict(type='stream_inputs'),
                       tick(120), tick(240), dict(type='wait_status', tower_floor=n, tower_stage=2)]
            if n != total:
                events += [tick(5200), dict(type='wait_status', room_ready=False), tick(1000),
                           dict(type='wait_server'), dict(type='wait_status', tower_floor=n+1),
                           tick(1000), tick(16)]
        # 频道先后发出奖励和资格。等待网络时不走动画时间，即使三包全到仍需完整展示。
        events += [dict(type='wait_status', tower_notification=156), tick(500), tick(800),
                   dict(type='wait_status', tower_notification=157), tick(1200), tick(500),
                   dict(type='wait_status', tower_notification=158), capture('rank'),
                   tick(2500), tick(1499), capture('title'), tick(800), tick(600), capture('seats'),
                   tick(400), tick(230), capture('cards'), tick(100 * limit - 30), tick(25), capture('opening'),
                   tick(100 * limit), tick(100), tick(1005), tick(240), capture('flash'), tick(560), capture('reward'),
                   tick(1200), tick(580), tick(16), capture('fade'), tick(604), capture('menu'),
                   dict(type='click', control='eplp-action-2'), tick(32),
                   dict(type='wait_status', room=False, town_players=0)]
        path = self.root / 'tower-result.json'
        path.write_text(json.dumps(events), encoding='utf8')
        cmd = [str(characters.CLIENT), '--characters', '--account', 'test',
               '--server', f'{self.address[0]}:{self.address[1]}', '--events', str(path), '--inspect']
        with subprocess.Popen(cmd, cwd=characters.ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              text=True, encoding='utf8', env=dict(os.environ, DNF_PASSWORD=characters.FIXTURE_PASSWORD,
                                                                DNF_CONFIG_DIR=str(self.root))) as client:
            try:
                for floor in range(1, defeat or total + 1):
                    self.wait_clear(client, floor)
                if defeat:
                    self.fight(client)
                output, _ = client.communicate('null\n' if defeat else '', timeout=480)
                self.assertEqual(client.returncode, 0)
            finally:
                if client.poll() is None:
                    client.kill()
        final = json.loads(output)
        self.assertIsNone(final.get('dungeon'))
        self.assertNotIn('eplp-action-2', final['control_names'])
        data = final['checkpoints']
        for name, stage in [('rank', 'Ranking'), ('title', 'Title'), ('seats', 'Seats'), ('cards', 'Cards'),
                            ('opening', 'Cards'), ('flash', 'Experience'), ('reward', 'Experience'),
                            ('fade', 'Fade'), ('menu', 'Menu')]:
            check_frame(files[name])
            frame = data[name]
            result = frame['dungeon']['battle']['tower_result']
            self.assertEqual(result['stage'], stage, (name, result))
            self.assertEqual(result['notification'], 158)
            self.assertEqual(result['slots'], limit)
            self.assertEqual(result['floor'], max(1, defeat-1) if defeat else total)
            self.assertEqual(result['experience'], 0)
            self.assertEqual('eplp-action-2' in frame['control_names'], stage == 'Menu')
            self.assertNotIn('score-panel', frame['control_names'])
        reward = data['reward']
        banner, = [obj for obj in reward['dungeon']['objects'] if obj['id'] == 5108]
        digits = [a['path'].lower().split('/')[-1] for a in banner['animations'][1:]]
        self.assertEqual(digits, [f'dtdeco_banner_{n}.ani' for n in reversed(str(defeat or total))])
        issued, *other = reward['dungeon']['battle']['tower_result']['rewards']
        self.assertFalse(any(other))
        self.assertGreater(len(issued), 0)
        self.assertLessEqual(len(issued), limit)
        if defeat:
            self.assertEqual(reward['dungeon']['hp'], 0)
        self.assertIn('tower-experience', reward['control_names'])
        self.assertTrue(any(c.startswith('tower-party:') for c in reward['control_names']))
        self.assertIn('tower-record', data['rank']['control_names'])
        self.assertIn('tower-experience-flash', data['flash']['control_names'])

    def wait_clear(self, client, floor):
        """每层等战场收到击杀确认后再推进，不依赖聊天末行或发言冷却。"""
        for _ in range(1200):
            client.stdin.write('{"ms":16}\n')
            client.stdin.flush()
            line = client.stdout.readline()
            # 同一段回放也用于带状态入口的 Rust 测试程序。长回放中 libtest 可能插入耗时提示。
            while line and (line.strip() in ('', 'running 1 test') or
                            (line.startswith('test ') and 'has been running for over' in line)):
                line = client.stdout.readline()
            self.assertTrue(line, f'第{floor}层尚未清场客户端就已退出')
            if json.loads(line)['battle']['open']:
                client.stdin.write('null\n')
                client.stdin.flush()
                return
            time.sleep(.01)
        self.fail(f'第{floor}层未收到清场确认')

    def fight(self, client):
        """在指定层停止清场，走近在场敌人承受真实攻击。只用键盘移动，不改写 HP。"""
        deadline = time.monotonic() + 150
        held = []
        arrows = ('ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown')
        previous = None
        for i in range(3000):
            if time.monotonic() >= deadline:
                break
            step = dict(ms=60, keys={k: k in held for k in arrows})
            client.stdin.write(json.dumps(step) + '\n')
            client.stdin.flush()
            line = client.stdout.readline()
            self.assertTrue(line, 'unexpected exit before death')
            state = json.loads(line)
            if state['hp'] == 0 and state['revival']['wipe_ms'] is not None:
                self.assertEqual(state['revival']['remaining'], 0)
                return
            x, y, _ = state['position']
            targets = [o['position'] for o in state['battle']['monsters'] if o['hostile'] and o['hp'] > 0]
            if state['hp'] != previous and os.getenv('DNF_TOWER_TRACE'):
                print(i, state['hp'], state['position'], targets[:2], flush=True)
            previous = state['hp']
            if targets:
                tx, ty, _ = min(targets, key=lambda at: abs(at[0]-x) + abs(at[1]-y))
                held = approach(tx - x if abs(tx - x) > 45 else 0, ty - y if abs(ty - y) > 10 else 0)
        self.fail(f'角色未在时限内倒地，剩余 HP {previous}')

    def test_death(self):
        """死亡之塔末层正常通关。"""
        self.run_tower(11000, 45, 10)

    def test_illusion(self):
        """迷妄之塔末层正常通关。"""
        self.run_tower(11001, 25, 5)

    def test_death_defeat(self):
        """死亡之塔在截图对应的战斗中倒地，上一层成绩与当前层横幅分开核对。"""
        self.run_tower(11000, 45, 10, defeat=25)

    def test_illusion_defeat(self):
        """迷妄之塔在途中倒地，奖励少于脚本槽数也完整翻牌。"""
        self.run_tower(11001, 25, 5, defeat=20)
