"""双客户端、独占临时频道和数据库。轮换两席施放，核对已公布的 15 和 17 对象。"""
from collections import defaultdict
from contextlib import closing
import json
import mmap
import os
import select
import sqlite3
import sys
import time
import unittest
from unittest.mock import patch

import test_characters as characters
import test_party_combat as combat
from viewport import check_frame

sys.path.insert(0, str(characters.ROOT / 'tools'))
from gunner_common_evidence import Archive, decode, registry, sha


def static_columns():
    """从本轮实际档案读取反坦克炮引爆次数、榴弹子弹数量和主炮连按次数。"""
    pvf = Archive.open(characters.ROOT / 'dnf-client/Script.pvf')
    rows = registry(pvf, 'skill/atgunnerskill.lst')
    source = {r['id']: decode(pvf.read(r['path']))[1] for r in rows if r['id'] in (40, 75, 97)}
    return {k: list(map(int, text.split('[static data]', 1)[1].split('[', 1)[0].split()))
            for k, text in source.items()}


def fixture(root, skills):
    """只修改本次创建的女枪手。快捷栏 Q、W、E、R、T、Y 读真实绑定，材料由角色消耗。"""
    database = (root / 'characters.sqlite').resolve(strict=True)
    if not database.is_relative_to((characters.ROOT / 'artifacts/characters').resolve()):
        raise ValueError(database)
    with closing(sqlite3.connect(database)) as db, db:
        [(uid,)] = db.execute('SELECT character_id FROM characters WHERE job=5').fetchall()
        db.execute('UPDATE characters SET level=60, grow_type=18 WHERE character_id=?', (uid,))
        db.execute('DELETE FROM character_skill_slots WHERE character_id=?', (uid,))
        ranks = [(12, 5), (13, 5), (21, 5), (34, 1), (36, 5), (39, 5), (40, 5),
                 (41, 1), (44, 1), (52, 5), (73, 5), (75, 5), (92, 1), (93, 1), (97, 1)]
        db.executemany('INSERT OR REPLACE INTO character_skills VALUES(?,?,?)',
                       [(uid, i, n) for i, n in ranks])
        db.executemany('INSERT INTO character_skill_slots VALUES(?,?,?)',
                       [(uid, s, 216 + i) for i, s in enumerate(skills)])
        db.executemany('INSERT OR REPLACE INTO character_items'
                       '(character_id,space,slot,item_id,additional,durability) VALUES(?,?,?,?,?,?)',
                       [(uid, 0, 74, 3037, 30, 0), (uid, 3, 9, 32232, 0, 28)])


def state(row, local):
    """保持施放者和旁观者使用同一字段，空身份不纳入对象生命周期。"""
    actor = row if local else row['others'][0]
    mobs = [[m['identity'], m['index'], m['master'], m['hp'], m['confirmed']]
            for m in row['battle']['monsters'] if m['hostile']]
    return dict(state=actor['state'], objects=actor['passive_object_states'],
                live=actor['passive_objects'], removals=actor.get('received_removals'),
                weapon=actor['worn']['weapon'], mp=actor['mp'], hits=row['battle']['object_hits'],
                peer_hits=row['battle']['peer_hits'], mobs=mobs, pos=actor['position'],
                skill_mp=actor.get('skill_mp'), pending=actor.get('mp_pending'),
                facing=actor['facing'])


class FixturePeer(characters.Peer):
    """多进程同时进行口令校验时给本次注册连接留足时间，收包验证仍由公共夹具完成。"""

    def exact(self, count):
        """只调整本次测试建角会话的读等待，保留统一的长度、异常及协议检查。"""
        self.sock.settimeout(float(os.environ.get('DNF_TEST_PEER_TIMEOUT', '60')))
        return super().exact(count)


class AtLauncherParty(unittest.TestCase):
    """两个独立进程使用相同脚本档案，各自登录、进图和装入手炮。"""

    @classmethod
    def setUpClass(cls):
        """拒绝将无法导出实际物件网络号的旧客户端记为通过。"""
        for binary in (characters.CLIENT, characters.SERVER):
            if not binary.is_file():
                raise unittest.SkipTest(f'缺少正式二进制 {binary}')
        with characters.CLIENT.open('rb') as stream, mmap.mmap(stream.fileno(), 0, access=mmap.ACCESS_READ) as data:
            if data.find(b'passive_object_states') < 0:
                raise unittest.SkipTest(f'请构建带被动物件身份检查的客户端 {characters.CLIENT}')
        cls.static = static_columns()

    def step(self, clients, keys, capture, timeout=120):
        """同时发入键盘状态，按流逐端读取，任一进程异常均有超时和清理。"""
        for i, client in enumerate(clients):
            if self.touch:
                event = dict(ms=20, touches=self.touch.sample(keys) if i else [], inspect_touch_pad=True)
            else:
                event = dict(ms=20, keys=keys if i else dict.fromkeys(keys, False))
            if capture:
                event['screenshot'] = str(capture[i])
            client.stdin.write(json.dumps(event) + '\n')
            client.stdin.flush()
        rows = []
        for i, client in enumerate(clients):
            self.assertTrue(select.select([client.stdout], [], [], timeout)[0], (client.pid, '超时'))
            line = client.stdout.readline()
            self.assertTrue(line, (client.pid, client.poll()))
            rows.append(json.loads(line))
            if capture:
                check_frame(capture[i])
        if self.touch:
            self.touch.observe(rows, event['ms'])
        return rows

    def check_pair(self, sid, pair, seen, phases, active, before):
        """核对每个对象的身份集合、阶段、控制席扣费和接收席注销。"""
        expected = {
            97: {22270: 1}, 75: {22260: 1, 22261: self.static[75][4]}, 39: {22017: 1},
            36: {22204: 1}, 40: {22203: 1}, 73: {22238: 1, 22239: 1},
        }[sid]
        if sid == 40 and any(22262 in side for side in seen):
            expected[22262] = self.static[sid][6]
        for i, side in enumerate(pair):
            self.assertEqual(side['state'], 'Standing', (sid, i, side))
            self.assertFalse(side['live'], (sid, i, side))
            self.assertEqual({k: len(seen[i][k]) for k in expected}, expected, (sid, i, seen))
            if sid == 97:
                self.assertTrue({3, 4, 5, 6}.issubset(phases[i][22270]), (i, phases))
                self.assertIn((22270, 5), active[i])
            if sid == 75:
                self.assertNotIn(22240, seen[i])
                self.assertNotIn(22241, seen[i])
                self.assertIn(3, phases[i][22261])
            if sid == 40:
                self.assertNotIn(22218, seen[i])
        self.assertEqual(seen[0], seen[1], sid)
        self.assertLess(pair[0]['mp'], before[0]['mp'], sid)
        self.assertEqual(pair[1]['removals'] - before[1]['removals'], sum(expected.values()), sid)

    def run_pair(self, skills, caster=1, *, touch_pad=False):
        """站立后逐项发动，每次等待双方收招、对象消失、注销到达。"""
        self.touch = None
        if touch_pad:
            from at_launcher_touch_replay import TouchReplay
            self.touch = TouchReplay(skills)
        room = combat.PartyCombat('test_clients')
        start = room.start
        output_root = characters.ROOT / 'artifacts/at_launcher_roster/party'

        def isolated_start():
            """本次服务端连接日志只写临时频道的证据目录，不轮换工作区公共日志。"""
            log_dir = output_root / room.root.name
            log_dir.mkdir(parents=True)
            with patch.dict(os.environ, DNF_SERVER_LOG_DIR=str(log_dir)):
                start()

        with patch.object(characters, 'Peer', FixturePeer), patch.object(room, 'start', isolated_start):
            room.setUp()
            self.addCleanup(room.tearDown)
            register = room.player
            jobs = iter((0, 5) if caster else (5, 0))

            def player(name, enter, job):
                """只在建角请求时选择本次施放职业，房主、座位及物件控制域仍由频道分配。"""
                return register(name, enter, next(jobs))

            with patch.object(room, 'player', player):
                accounts, host, guest = room.clients_at_gate()
        fixture(room.root, skills)
        output = output_root / room.root.name
        print(output, flush=True)
        blank = dict.fromkeys(('Key' + k for k in 'QWERTY'[:len(skills)]), False)
        with room.streams(accounts, host, guest, isolate_config=True, touch_pad=touch_pad) as clients, (output / 'events.jsonl').open('w') as log:
            pids = [room.process.pid, *(c.pid for c in clients)]
            self.assertEqual(len(set(pids)), 3)
            # 日志头的进程按服务器、队长、队员记录。后续输入按观察者、施放者排序。
            if not caster:
                clients = list(reversed(clients))
            log.write(json.dumps(dict(skills=skills, caster=caster, pids=pids, binaries={
                str(p): sha(p.read_bytes()) for p in (characters.CLIENT, characters.SERVER)
            })) + '\n')
            log.flush()
            for frame in range(700):
                # 初次等待还包括两个调试客户端打开档案、入场组队及首次加载地图的时间。
                rows = self.step(clients, blank, None, timeout=600 if frame == 0 else 120)
                if all(row and row['phase'] == 'Ready' and row['others'] for row in rows):
                    break
            else:
                self.fail('双方未同时进房')
            self.assertEqual([row['controller'] for row in rows], [caster == 1, caster == 0])
            self.assertEqual([row['local_seat'] for row in rows], [1 - caster, caster])
            pair = [state(rows[1], True), state(rows[0], False)]
            self.assertEqual([s['weapon'] for s in pair], [3, 3])
            actors = [r['others'][0]['actor'] for r in (reversed(rows) if caster else rows)]
            self.assertNotEqual(*actors)
            log.write(json.dumps(dict(actors=actors, initial=pair)) + '\n')
            for sid, key in zip(skills, blank, strict=True):
                before = pair
                seen = [defaultdict(set), defaultdict(set)]
                phases = [defaultdict(set), defaultdict(set)]
                active = [set(), set()]
                quiet = presses = 0
                captured = False
                phases_saved = set()
                committed = None
                for t in range(0, 14000, 20):
                    held = {39: 1800, 75: 1800, 97: 20, 73: 1800, 36: 1200, 40: 20}[sid]
                    keys = blank.copy()
                    if key == 'KeyQ' and t <= 260:
                        # 洛兰首房可从任一侧进图，先用方向键面向最近的存活怪物，避免贴着入口向墙发射。
                        x, y, _ = rows[1]['position']
                        targets = [m['position'] for m in rows[1]['battle']['monsters']
                                   if m['hostile'] and m['hp'] > 0]
                        tx, ty, _ = min(targets, key=lambda v: (v[0]-x)**2 + (v[1]-y)**2)
                        keys.update(ArrowLeft=180 <= t < 260 and tx < x,
                                    ArrowRight=180 <= t < 260 and tx > x,
                                    ArrowUp=t < 160 and ty < y-6, ArrowDown=t < 160 and ty > y+6)
                    keys[key] = 400 <= t < 400 + held
                    if sid == 97 and t % 40 == 0 and presses < self.static[97][2] and any(
                            obj == 22270 and phase == 5 for obj, _, phase, _ in pair[0]['objects']):
                        keys[key] = True
                        presses += 1
                    capture = None
                    if not captured and all(s['objects'] for s in pair):
                        capture = [output / f'{sid}-{name}.png' for name in ('observer', 'caster')]
                        captured = True
                    elif sid == 40 and 22262 not in phases_saved and all(22262 in s['live'] for s in pair):
                        phases_saved.add(22262)
                        capture = [output / f'40-22262-{name}.png' for name in ('observer', 'caster')]
                    elif sid == 97:
                        # 从真实对象的双端共同阶段挑选画面，连按沿用同一输入流。
                        for phase in (3, 4, 5, 6):
                            if phase not in phases_saved and all(
                                    any(obj == 22270 and stage == phase and (phase != 5 or enabled)
                                        for obj, _, stage, enabled in s['objects']) for s in pair):
                                phases_saved.add(phase)
                                capture = [output / f'97-phase{phase}-{name}.png'
                                           for name in ('observer', 'caster')]
                                break
                    rows = self.step(clients, keys, capture)
                    new = [state(rows[1], True), state(rows[0], False)]
                    if new != pair:
                        log.write(json.dumps([sid, t, new]) + '\n')
                        log.flush()
                    pair = new
                    if committed is None and pair[0]['skill_mp'] != before[0]['skill_mp']:
                        committed = pair[0]
                    for i, side in enumerate(pair):
                        for obj, identity, phase, enabled in side['objects']:
                            seen[i][obj].add(tuple(identity))
                            phases[i][obj].add(phase)
                            if enabled:
                                active[i].add((obj, phase))
                    settled = all(seen) and all(not s['live'] and s['state'] == 'Standing' for s in pair)
                    quiet = quiet + 1 if settled and not keys[key] else 0
                    if quiet >= 15:
                        break
                    time.sleep(.003)
                log.flush()
                with self.subTest(skill=sid):
                    if sid == 97:
                        self.assertEqual(presses, self.static[97][2])
                    self.assertIsNotNone(committed, sid)
                    self.assertEqual(committed['skill_mp'], committed['mp'], (sid, committed))
                    self.assertTrue(captured, (sid, pair, seen))
                    self.check_pair(sid, pair, seen, phases, active, before)

        if self.touch:
            self.touch.finish(output, self.static[97][2])

    def test_touch_gunnery(self):
        """队员用技能环施放觉醒、蓄电激光炮和榴弹，队长端逐阶段收包和完整注销。"""
        self.run_pair((97, 39, 75), touch_pad=True)

    def test_awakening_and_gunnery(self):
        """六格依次触发，保留同一房的前次注销记录和余下 MP，每项单独断言。"""
        self.run_pair((97, 75, 39, 36, 40, 73))

    def test_host_gunnery(self):
        """由队长先发射反坦克炮，切换角色控制席后复验同一组技能及物件。"""
        self.run_pair((40, 97, 75, 39, 36, 73), caster=0)


if __name__ == '__main__':
    unittest.main()
