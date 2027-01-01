"""临时频道内按正常选角、选图、走近怪物、按键和商城确认流程检查复活。"""
from contextlib import closing
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import unittest

import mysql_database
import test_characters as characters
import test_dungeon_session as session
from test_dungeon_battle import walk
from test_mobile_touch import ATTACK, JUMP, touch
from test_revival_items import countdown_product
from viewport import check_frame


def attack():
    """按下并松开默认攻击键，每个事件都走正式窗口的按键入口。"""
    return [dict(type='physical_key_state', key='KeyX', down=v) for v in (True, False)]


def tap(point):
    """轻触界面或摇杆中的普攻，两次触点事件跨过正常的重绘与输入采样。"""
    return [touch(18, phase, point) for phase in ('start', 'end')]


def frame_folder(root, group):
    """Canvas 拒绝覆盖现有截图。每轮回放新建子目录，重复执行时保留上次的帧。"""
    folder = Path(os.environ.get('DNF_REVIVAL_FRAMES', root)).resolve()
    folder.mkdir(parents=True, exist_ok=True)
    return Path(tempfile.mkdtemp(prefix=group + '-', dir=folder))


class RevivalFrames(unittest.TestCase):
    """只初始化临时账号的余额，运行中不写数据库或战斗状态。"""
    base = characters.CharacterTests
    setUp, start, stop, tearDown, peer = base.setUp, base.start, base.stop, base.tearDown, base.peer
    create = session.DungeonSession.create

    def frame(self, client, ms=32, **kwargs):
        """只发送按键与时间，观察本机死亡动作、权威通知和付款应答。"""
        client.stdin.write(json.dumps(dict(ms=ms, **kwargs)) + '\n')
        client.stdin.flush()
        line = client.stdout.readline()
        self.assertTrue(line, '死亡或复活前客户端退出')
        state = json.loads(line)
        self.assertIsNotNone(state, '未收到预期结果就已离场')
        return state

    def die(self, client, paid):
        """靠近最近的敌人，验证零 HP、发送 43 和收到 32 是三个分开的时刻。"""
        held = []
        previous = None
        near_death = None
        last_change = 0
        for i in range(18000):
            keys = {k: k in held for k in ('ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown')}
            state = self.frame(client, 60, keys=keys)
            life = state['revival']
            if state['hp'] != previous:
                last_change = i
                if os.getenv('DNF_REVIVAL_TRACE'):
                    print(i, state['hp'], state['position'], life, flush=True)
            previous = state['hp']
            if previous == 0:
                held = []
                if near_death is None:
                    near_death = i
                    self.assertFalse(life['sent'])
                if life['wipe_ms'] is not None:
                    self.assertTrue(life['sent'])
                    self.assertGreaterEqual((i - near_death) * 60, 1000)
                    self.assertEqual(life['paid'], paid)
                    client.stdin.write('null\n')
                    client.stdin.flush()
                    return
                if i - near_death > 120:
                    self.fail((life, state.get('state'), state.get('motion')))
                if life['sent']:
                    time.sleep(.01)
                continue
            x, y, _ = state['position']
            targets = [m['position'] for m in state['battle']['monsters'] if m['hostile'] and m['hp'] > 0]
            if targets:
                tx, ty, _ = min(targets, key=lambda pos: abs(pos[0] - x) + abs(pos[1] - y))
                # 回放中与哥布林重叠时可能长时间不掉血。若持续原地等待，交替向两侧走几步再接近。
                idle = i - last_change
                if idle >= 120 and idle % 120 < 8:
                    held = ['ArrowLeft' if (idle // 120) % 2 else 'ArrowRight']
                else:
                    held = walk(tx - x if abs(tx - x) > 45 else 0, ty - y if abs(ty - y) > 10 else 0)
        self.fail((previous, state['position'], targets))

    def replay(self, events, mobile=False):
        """将选角、选图和连续战斗输入交给同一宽屏客户端。"""
        path = self.root / 'revival.json'
        path.write_text(json.dumps(events), encoding='utf8')
        cmd = [str(characters.CLIENT), '--characters', '--account', 'test',
               '--server', f'{self.address[0]}:{self.address[1]}', '--events', str(path), '--inspect']
        if mobile:
            cmd.append('--touch-pad')
        return subprocess.Popen(cmd, cwd=characters.ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                text=True, encoding='utf8', env=dict(os.environ, DNF_PASSWORD=characters.FIXTURE_PASSWORD,
                                                                   DNF_CONFIG_DIR=str(self.root)))

    def test_grappler_controls(self):
        """GBL 教孵化场王者级，复活后第一帧按普攻，再在保护结束前跳跃。"""
        from test_chat_input import ENTER, key, text, wait_echo
        from test_town_presence import STREET_WAIT, walk as town_walk

        with closing(self.peer()) as peer:
            peer.roster()
            self.assertEqual(peer.create('发言甲', 1)[0], b'\1')
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET grow_type=4,level=60')
            db.execute('UPDATE character_progress SET revival_coins=1')
            db.execute('INSERT INTO dungeon_permissions SELECT character_id,112,3 FROM characters')
        folder = frame_folder(self.root, 'grappler')
        events = ENTER + [key(), text('//move 3 9'), key(), key(), text('到达'), key(), wait_echo('到达'),
                          dict(type='tick', milliseconds=STREET_WAIT)]
        events += town_walk('Left', 3800) + [dict(type='tick', milliseconds=1800),
                    dict(type='click', control='worldmap-dungeon-2'), dict(type='tick', milliseconds=1150)]
        events += [dict(type='click', control='worldmap-next')] * 3
        stream = dict(type='stream_inputs', render_frames=True)
        events += [dict(type='checkpoint', name='selection'), dict(type='click', control='worldmap-start'),
                   dict(type='wait_server'), dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                   dict(type='tick', milliseconds=2400), stream, dict(type='wait_status', control='revival-use'),
                   *attack(), stream]
        with self.replay(events) as client:
            try:
                self.die(client, 0)
                for _ in range(150):
                    state = self.frame(client, 16)
                    if state['hp']:
                        break
                    time.sleep(.01)
                self.assertTrue(state['map_path'].startswith('map/gbl3/'))
                self.assertEqual(state['hp'], state['max_hp'])
                self.assertEqual(state['state'], 'Standing')
                self.assertIn(48001, state['passive_objects'])
                state = self.frame(client, 16, keys={'KeyX': True})
                self.assertEqual(state['state'], 'NormalAttack')
                for _ in range(90):
                    state = self.frame(client, 16, keys={'KeyX': False})
                    self.assertEqual(state['hp'], state['max_hp'])
                    if state['state'] == 'Standing':
                        break
                self.assertEqual(state['state'], 'Standing')
                image = folder / 'jump.png'
                state = self.frame(client, 16, keys={'KeyC': True}, screenshot=str(image))
                self.assertEqual(state['state'], 'Jump')
                self.assertEqual(state['revival']['paid'], 1)
                check_frame(image)
                output, _ = client.communicate('null\n', timeout=28)
                self.assertEqual(client.returncode, 0)
                self.assertEqual(json.loads(output)['checkpoints']['selection']['worldmap']['difficulty'], 3)
            finally:
                if client.poll() is None:
                    client.kill()

    def test_countdown_purchase_and_return(self):
        """从零币购买、取消、重新确认，用币后再次死亡，验证第二次应答及下一轮超时回城。"""
        self.countdown(False)

    def test_touch_purchase(self):
        """点购买面板，取消后轻点普攻再次询价，最终在面板上点按用币。"""
        self.countdown(True)

    def countdown(self, mobile):
        """触屏和按键检查同一交易在 32、44、67 以及账号余额上的结果。"""
        self.create()
        count = 1 if mobile else 2
        _, price = countdown_product()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('REPLACE INTO account_currency(account_id,cera) SELECT account_id,? FROM characters',
                       (count * price,))
            db.execute('UPDATE character_progress SET revival_coins=0')
        folder = frame_folder(self.root, 'touch' if mobile else 'desktop')
        paths = {}

        def capture(name):
            """保存原生宽屏帧及同帧控件树。"""
            paths[name] = folder / f'{name}.png'
            return dict(type='checkpoint', name=name, screenshot=str(paths[name]))

        stream = dict(type='stream_inputs')
        sync = dict(type='wait_server')
        events = session.gate_events() + [
            dict(type='click', control='worldmap-start'), sync, dict(type='tick', milliseconds=1000),
            sync, dict(type='tick', milliseconds=2400)]
        # 截图取整张宽屏，触点使用居中的原界面坐标。购买面板和用币面板均覆盖此点。
        action = tap((320, 278)) if mobile else attack()
        for n in range(1, count + 1):
            events += [stream, dict(type='wait_status', control='revival-buy'), capture(f'buy-{n}'), *action,
                       dict(type='wait_status', control='dialog-ok'), capture(f'ask-{n}')]
            if n == 1:
                second = tap(ATTACK) if mobile else attack()
                events += [dict(type='click', control='dialog-cancel'), *second,
                           dict(type='wait_status', control='dialog-ok')]
            events += [dict(type='click', control='dialog-ok'), sync,
                       dict(type='wait_status', control='revival-use'), capture(f'coin-{n}'), *action, stream]
        if not mobile:
            events += [stream, capture('empty'), dict(type='wait_status', room=False, town_players=0),
                       dict(type='tick', milliseconds=60), capture('town')]
        with self.replay(events, mobile) as client:
            try:
                for n in range(1, count + 1):
                    self.die(client, n - 1)
                    for _ in range(150):
                        state = self.frame(client)
                        if state['hp'] and state['revival']['paid'] == n:
                            break
                        time.sleep(.01)
                    self.assertEqual(state['hp'], state['max_hp'])
                    self.assertEqual(state['revival']['paid'], n)
                    self.assertEqual(state['revival']['revivals'], n)
                    self.assertIsNone(state['revival']['pending'])
                    self.assertIsNone(state['revival']['wipe_ms'])
                    if mobile:
                        jump = self.frame(client, 16, touches=[touch(19, 'start', JUMP)])
                        self.assertEqual(jump['state'], 'Jump')
                        self.frame(client, 16, touches=[touch(19, 'end', JUMP)])
                    self.frame(client, screenshot=str(folder / f'live-{n}.png'))
                    check_frame(folder / f'live-{n}.png')
                    client.stdin.write('null\n')
                    client.stdin.flush()
                if not mobile:
                    self.die(client, count)
                output, _ = client.communicate(timeout=28)
                self.assertEqual(client.returncode, 0)
            finally:
                if client.poll() is None:
                    client.kill()
        data = json.loads(output)['checkpoints']
        for name, image in paths.items():
            check_frame(image)
            names = data[name]['control_names']
            self.assertEqual('revival-countdown' in names, name != 'town')
            self.assertEqual('revival-use' in names, name.startswith('coin-'))
            self.assertEqual('dialog-ok' in names, name.startswith('ask-'))
            account = data[name]['game_ui']['data']
            purchased = name.startswith('coin-')
            self.assertEqual(account['inventory']['spaces']['0']['1']['additional'], int(purchased))
            spent = int(name[-1]) - int(not purchased) if '-' in name else count
            self.assertEqual(account['cera'], (count - spent) * price)
            if name != 'town':
                self.assertEqual(data[name]['dungeon']['hp'], 0)
        if not mobile:
            self.assertNotIn('revival-buy', data['empty']['control_names'])
            self.assertIsNone(data['town'].get('dungeon'))
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            self.assertEqual(db.execute('SELECT cera FROM account_currency').fetchone(), (0,))
            self.assertEqual(db.execute('SELECT revival_coins FROM character_progress').fetchone(), (0,))


if __name__ == '__main__':
    unittest.main()
