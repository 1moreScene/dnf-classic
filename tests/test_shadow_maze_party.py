"""正式客户端从城镇组队，经阿法利亚进入暗影迷宫。回放只发送键鼠和时间。"""
from collections import deque
from pathlib import Path
from contextlib import closing, ExitStack
import json
import math
import os
import mysql_database
import subprocess
import tempfile
import time
import unittest

import test_characters as characters
import test_party as party
import test_town_presence as town
from test_dungeon_session import return_to_selection
from test_dungeon_battle import route, walk


def entry(leader):
    """从艾尔文防线向南穿过连接区，两人先走到同一地下城入口再组队。"""
    def wait(**values):
        """按频道通知和实际对等连接等待。"""
        return dict(type='wait_status', **values)

    def click(control):
        """按真实控件矩形点击。"""
        return dict(type='click', control=control)

    sync = dict(type='wait_server')
    events = [sync, dict(type='key', key='Enter'), sync] + town.enter_street() + town.walk('Down', 600)
    for key, ms in [('Right', 1375), ('Down', 900), ('Down', 410), ('Right', 2150),
                    ('Right', 4480), ('Down', 1450), ('Down', 415)]:
        events += town.walk(key, ms) + [dict(type='tick', milliseconds=3000)]
    events += [wait(town_players=1)]
    roster = dict(type='key', key=']')
    ready = wait(party_size=2, connected=True)
    if leader:
        events += [roster, click('party-edit'), click('party-save'), sync, wait(invitation=True),
                   dict(type='key', key='Enter'), sync, ready]
        events += town.walk('Right', 3100) + [dict(type='tick', milliseconds=1700),
                   click('worldmap-dungeon-2'), click('worldmap-start'), sync]
    else:
        events += [wait(party_count=1), roster, click('party-details-1'), click('party-join-1'),
                   sync, ready, wait(worldmap=True)]
    return events + [wait(room=True), dict(type='tick', milliseconds=1000), sync,
                     dict(type='tick', milliseconds=2400), dict(type='stream_inputs'),
                     *return_to_selection()]


class Client:
    """每一端独立启动正式程序，使用临时配置和真实频道连接。"""
    def __init__(self, stack, case, account, leader):
        """构造输入文件和进程，发生断言错误时也回收子进程。"""
        config = case.root / account
        config.mkdir()
        events = config / 'events.json'
        events.write_text(json.dumps(entry(leader)), encoding='utf8')
        args = [characters.CLIENT, '--characters', '--account', account, '--server',
                '%s:%d' % case.address, '--events', events, '--inspect']
        env = dict(os.environ, DNF_PASSWORD=characters.FIXTURE_PASSWORD, DNF_CONFIG_DIR=str(config))
        self.process = stack.enter_context(subprocess.Popen(
            args, cwd=characters.ROOT, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            text=True, encoding='utf8'))
        stack.callback(self.process.kill)
        self.keys = set()
        self.grid = self.room = self.goal = self.keepers = None
        self.path = []
        self.anchor = None
        self.idle = 0

    def step(self, held, ms):
        """从上一帧的按键状态生成边沿，读取本端实际战场。"""
        keys = {key: key in held for key in self.keys.union(held)}
        self.keys = set(held)
        self.process.stdin.write(json.dumps(dict(ms=ms, keys=keys, passable=self.grid is None)) + '\n')
        self.process.stdin.flush()
        line = self.process.stdout.readline()
        if not line:
            raise RuntimeError(f'客户端提前退出 {self.process.poll()}')
        state = json.loads(line)
        if state is None:
            raise RuntimeError('战场已关闭')
        room = state['map_index']
        keepers = state['gate_keepers']
        if self.keepers != keepers:
            self.keepers, self.grid, self.goal, self.path = keepers, None, None, []
        if room != self.room or state['phase'] != 'Ready':
            self.room, self.grid, self.goal, self.path = room, None, None, []
        if state['phase'] == 'Ready' and 'passable' in state:
            self.grid = state['passable']
        return state

    def finish(self):
        """松键后通过系统菜单回城并返回角色选择。"""
        self.step([], 16)
        out, _ = self.process.communicate('null\n', timeout=30)
        if self.process.returncode or json.loads(out)['flow']['page'] != 'select':
            raise RuntimeError('回城失败')


class ShadowMazeParty(unittest.TestCase):
    """隔离账号、证书、临时数据库和随机回环端口。"""
    def setUp(self):
        """只注册实际出场的两个账号，不创建额外的测试角色。"""
        folder = characters.ROOT / 'artifacts/characters'
        folder.mkdir(parents=True, exist_ok=True)
        self.temp = tempfile.TemporaryDirectory(prefix='maze-', dir=folder)
        self.root = Path(self.temp.name).resolve()
        self.peers = []
        self.process = None
        self.addCleanup(characters.CharacterTests.tearDown, self)
        self.start()

    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    player = party.PartyTests.player

    def peer(self, login=True):
        """建角时允许调试版频道在并行构建期间完成密码派生。"""
        peer = characters.CharacterTests.peer(self, login)
        peer.sock.settimeout(45)
        return peer

    def test_handover(self):
        """换装后由原控制者回城，继任者完成领主战和翻牌。"""
        self.play(True)

    def test_party_reward(self):
        """双方留队完成领主战，分别验证结算和翻牌。"""
        self.play(False)

    def play(self, handover):
        """只准备角色存档，迷宫、怪物、归属和奖励全部来自正常游戏流程。"""
        accounts = [self.player(n, False) for n in ('迷宫队长', '迷宫队员')]
        database = self.root / 'characters.json'
        with closing(mysql_database.Session(database)) as db, db:
            # 独立 setUp 不安装 CharacterTests 的教学完成触发器，需还原相同进城前提。
            db.execute('UPDATE characters SET level=60,tutorial_completed=1')
            db.execute('INSERT INTO dungeon_permissions SELECT character_id,26,1 FROM characters')
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,durability) '
                           'SELECT character_id,3,?,?,? FROM characters',
                           [(9,27568,35),(11,11316,40),(12,15306,32),(13,13315,34),(14,19308,26),
                            (15,17274,26),(16,20114,0),(17,22109,0),(18,24115,0)])
            db.execute('UPDATE character_items SET attribute=15')
        with ExitStack() as stack:
            clients = [Client(stack, self, a, i == 0) for i, a in enumerate(accounts)]
            proof = self.fight(clients, handover)
        with closing(mysql_database.Session(database)) as db:
            rows = db.execute('SELECT name,difficulty,gold FROM characters '
                              'JOIN dungeon_permissions USING(character_id) '
                              'JOIN character_progress USING(character_id) '
                              'WHERE dungeon_id=37 ORDER BY character_id').fetchall()
            self.assertEqual([row[0] for row in rows],
                             ['迷宫队员'] if handover else ['迷宫队长', '迷宫队员'])
            for (name, difficulty, gold), reward in zip(rows, proof['rewards'], strict=True):
                self.assertEqual(difficulty, 1)
                self.assertEqual(gold - proof['before_reward'][name], reward[2])
            proof['settlement'] = rows
        folder = characters.ROOT / 'artifacts/shadow-maze'
        folder.mkdir(exist_ok=True)
        path = folder / ('handover.json' if handover else 'party.json')
        path.write_text(json.dumps(proof, ensure_ascii=False, indent=2), encoding='utf8')

    def next_gate(self, state, rooms, hunted):
        """从已知门区做广度优先搜索，击杀条件怪之前只去普通房，之后优先找领主。"""
        start = tuple(state['start']['position'])
        boss = tuple(state['boss'])
        queue = deque([(start, None)])
        seen = {start}
        frontier = []
        while queue:
            cell, first = queue.popleft()
            for gate in rooms[cell]:
                if gate['destination'] is None:
                    continue
                target = tuple(gate['destination'])
                if target in seen:
                    continue
                seen.add(target)
                step = first or gate
                if target == boss:
                    if hunted:
                        return step
                elif target in rooms:
                    queue.append((target, step))
                else:
                    frontier.append((target, step))
        self.assertTrue(frontier, (start, rooms, hunted))
        return min(frontier, key=lambda pair: math.dist(pair[0], boss))[1] if hunted else frontier[0][1]

    def drive(self, c, state, frame, rooms, hunted):
        """依只读通行网格接近存活的敌人，清房后走向领主房。"""
        b = state['battle']
        if not c.grid or b['moving'] or b['clear'] or not state['hp'] or b['open'] and state['apcs']:
            return []
        x, y, _ = state['position']
        if b['open']:
            # 两位存活成员都要走到同一扇门。先到者松键等候，避免触发卡位脱困。
            gate = self.next_gate(state, rooms, hunted)
            if b['gate_directions'][state['local_seat']] == gate['direction']:
                c.idle = 0
                return []
        if c.anchor is None or math.dist(c.anchor, (x, y)) > 24:
            c.anchor, c.idle = (x, y), 0
        else:
            c.idle += 1
        if c.idle >= 45:
            # 破坏可攻击障碍，重新采样通行区域，避免原路反复顶住同一处。
            if c.idle % 45 < 16:
                c.goal = None
                return [['ArrowDown', 'ArrowUp', 'ArrowRight', 'ArrowLeft'][c.idle // 45 % 4]]
            if c.idle % 45 == 16:
                c.grid = None
                return []
            if c.idle % 3 == 1:
                return ['KeyX']
        alive = [m for m in b['monsters'] if m['hostile'] and m['hp'] > 0]
        alive += [a for a in state['apcs'] if a['hp'] > 0]
        if alive:
            target = min(alive, key=lambda m: math.dist((x, y), m['position'][:2]))
            tx, ty, z = target['position']
            dx, dy = tx - x, ty - y
            if abs(dx) < 85 and abs(dy) < 32:
                c.goal = None
                face = 'Left' if dx < 0 else 'Right'
                held = walk(dx if abs(dx) > 25 else 0, dy)
                if state['facing'] != face and 'Arrow'+face not in held:
                    held.append('Arrow'+face)
                if abs(dy) <= 14 and state['facing'] == face and z < 75 and not frame % 2:
                    held.append('KeyA' if frame % 8 == 0 else 'KeyX')
                return held
        elif b['open']:
            direction = gate['direction']
            tx, ty = gate['position']
            if b['locked']:
                c.goal = None
                entrance = min((g for g in state['gates'] if g['destination'] is not None),
                               key=lambda g: math.dist((x, y), g['position']))
                return ['Arrow' + dict(Left='Right', Right='Left', Up='Down', Down='Up')[entrance['direction']]]
            if direction in ('Up', 'Down'):
                if -70 <= x - tx < 70 and -20 <= y - ty < 20:
                    return ['Arrow' + direction]
            else:
                tx += 60 if direction == 'Left' else -60
                if -60 <= x - tx < 60 and -53 <= y - ty < 53:
                    return ['Arrow' + direction]
        else:
            return []
        if c.goal is None or math.dist(c.goal, (tx, ty)) > 48 or c.path and math.dist(c.path[-1], (x, y)) > 55:
            c.goal = tx, ty
            c.path = route(c.grid, (x, y), c.goal)
        while c.path and math.dist(c.path[-1], (x, y)) <= 12:
            c.path.pop()
        if not c.path and not alive:
            keys = walk(tx - x, ty - y)
            return keys if keys else ['Arrow' + direction]
        px, py = c.path[-1] if c.path else c.goal
        return walk(px - x, py - y)

    def fight(self, clients, handover):
        """核对通知 29、击杀、换装、控制权、领主确认、翻牌归属及奖励。"""
        rooms = {}
        proof = dict(rooms=[], hunt=None, gates=[])
        previous = initial = before = successor = None
        armor = [11274, 13274, 15273, 19274, 17273]
        inputs = [[], []]
        last_progress = 0
        cell = None
        for i in range(9000):
            self.assertLess(i - last_progress, 850, (cell, previous, inputs))
            step = 1 if handover and before is not None and successor is None else 48
            states = [c.step(held, step) for c, held in zip(clients, inputs, strict=True)]
            s = states[0]
            b = s['battle']
            inputs = [[] for _ in clients]
            if any(v['phase'] != 'Ready' or v['battle']['moving'] or
                   v['start']['position'] != s['start']['position'] for v in states):
                time.sleep(.006)
                continue
            if cell != tuple(s['start']['position']):
                cell = tuple(s['start']['position'])
                rooms[cell] = s['gates']
                if len(states) == 2:
                    self.assertEqual(s['start'], states[1]['start'])
                proof['rooms'].append(dict(map=s['map_index'], cell=cell,
                    seed=s['start']['map_random_seed'], monsters=[m['index'] for m in b['monsters']]))
                print('房间', s['map_index'], cell, '领主位置', s['boss'], flush=True)
            for m in b['monsters']:
                if m['index'] == 50097 and m['confirmed']:
                    proof['hunt'] = dict(map=s['map_index'], uid=m['uid'])
            if s['gate_keepers'] and not s['apcs']:
                if not proof['hunt']:
                    self.assertFalse(any(opened for _, _, opened in s['gate_keepers']))
                elif b['open']:
                    if any(not v['gate_keepers'] or not all(k[2] for k in v['gate_keepers']) for v in states):
                        continue
                    self.assertEqual(s['gate_keepers'], states[1]['gate_keepers'])
                    gate = dict(map=s['map_index'], peers=[v['gate_keepers'] for v in states])
                    if gate not in proof['gates']:
                        proof['gates'].append(gate)
                        print('守门对象放行', gate, flush=True)
            alive = [m for m in b['monsters'] if m['hp'] and m['hostile']]
            key = (cell, len(alive), tuple(a['hp'] for a in s['apcs']), b['open'], b['clear'], b['result_stage'])
            if key != previous:
                last_progress, previous = i, key
            if i % 250 == 0:
                print(i, key, [v['position'] for v in states], flush=True)
            if s['apcs']:
                self.assertIsNotNone(proof['hunt'])
                self.assertTrue(proof['gates'])
                self.assertEqual(s['start']['position'], s['boss'])
                self.assertIn(s['map_index'], (7027, 7028, 7029, 7030))
                bosses = [next(a for a in v['apcs'] if a['index'] == 1301) for v in states]
                a = bosses[0]
                if before is None:
                    other = bosses[1]
                    if initial is None:
                        self.assertEqual([a['controlling'], other['controlling']], [True, False])
                        self.assertEqual(a['identity'], other['identity'])
                        self.assertEqual(a['master'], other['master'])
                        self.assertEqual(a['equipment'], other['equipment'])
                        self.assertTrue(set(armor).isdisjoint(item for _, item in a['equipment']))
                        for side in bosses:
                            self.assertTrue(side['appearance_synced'])
                            self.assertEqual(side['quick_equipment'],
                                             [[j, item, False] for j, item in enumerate(armor, 4)])
                        initial = a
                        proof['initial'] = bosses
                        print('领主', a, flush=True)
                    self.assertGreater(a['hp'], 0)
                    if a['hp'] * 100 <= initial['max_hp'] * 40:
                        if all(set(armor) <= {item for _, item in u['equipment']} for u in bosses):
                            self.assertEqual(a['equipment'], other['equipment'])
                            returned = [[j, dict(initial['equipment'])[slot], True]
                                        for j, slot in enumerate((11, 13, 12, 14, 15), 4)]
                            for side in bosses:
                                self.assertTrue(side['appearance_synced'])
                                self.assertEqual(side['quick_equipment'], returned)
                            # 4CBD70 对自然回复延迟一秒合并，等两端真实收敛后才离队。
                            if a['hp'] != other['hp']:
                                time.sleep(.01)
                                continue
                            self.assertEqual(a['max_hp'], other['max_hp'])
                            before = a
                            proof['changed'] = bosses
                            print('换装完成', before, flush=True)
                            if handover:
                                clients.pop(0).finish()
                                inputs = [[]]
                        continue
                elif handover and successor is None:
                    if not a['controlling']:
                        time.sleep(.01)
                        continue
                    self.assertTrue(s['controller'])
                    self.assertNotEqual(a['master'], before['master'])
                    for field in ('identity', 'equipment', 'quick_equipment', 'appearance_synced', 'hp', 'max_hp'):
                        self.assertEqual(a[field], before[field])
                    proof['successor'] = successor = a
                    print('换主后', a, flush=True)
            if b['clear'] and 'before_reward' not in proof:
                self.assertFalse(any(v['battle']['claimed'] for v in states))
                with closing(mysql_database.Session(self.root / 'characters.json')) as db:
                    proof['before_reward'] = dict(db.execute(
                        'SELECT name,gold FROM characters JOIN character_progress USING(character_id)'))
            if all(v['battle']['claimed'] for v in states):
                # 自己的领取回执与其他席位的翻牌广播分别抵达，两端均收齐后再比较归属。
                if any(sum(owner != 255 for owner in v['battle']['owners']) < len(states)
                       for v in states):
                    time.sleep(.01)
                    continue
                self.assertIsNotNone(before)
                if handover:
                    self.assertIsNotNone(successor)
                self.assertTrue(all(a['confirmed'] and a['hp'] == 0 for a in bosses))
                for v in states:
                    battle = v['battle']
                    self.assertTrue(battle['clear'] and battle['result'] and battle['reward'])
                    self.assertEqual(battle['owners'], b['owners'])
                self.assertEqual(sum(owner != 255 for owner in b['owners']), len(states))
                proof.update(owners=b['owners'], rewards=[v['battle']['reward'] for v in states],
                             results=[v['battle']['result'] for v in states], final=bosses)
                print('结算', proof['rewards'], flush=True)
                # 各端独立推进翻牌时钟，系统菜单只能在全屏结算结束后打开。
                for _ in range(250):
                    if all(v['battle']['result_stage'] == 'finished' for v in states):
                        break
                    states = [c.step([], 160) for c in clients]
                else:
                    self.fail('翻牌结束后未进入 EPLP')
                for c in clients:
                    c.finish()
                return proof
            self.assertGreater(max(v['hp'] for v in states), 0)
            if b['clear'] or not alive and not b['open'] and not s['apcs']:
                time.sleep(.01)
            inputs = [self.drive(c, v, i, rooms, proof['hunt']) for c, v in zip(clients, states)]
            if initial and before is None and a['hp'] * 100 < initial['max_hp'] * 70:
                # 暂停队员的连段，避免同帧多次命中越过换装区间直接击杀。
                inputs[1] = []
        self.fail('没有完成结算')


if __name__ == '__main__':
    unittest.main()
