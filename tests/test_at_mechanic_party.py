"""在隔离的本地频道上用两个玩家进程分别施放 G-1 和 G-0。"""
from collections import Counter
from contextlib import closing
import json
from pathlib import Path
import select
import mysql_database
import time
import unittest
from unittest.mock import patch

import test_characters as characters
import test_party_combat as combat


class MechanicPeer(characters.Peer):
    """并行构建期间仅延长测试建角等待，不干预客户端时钟。"""

    def exact(self, count):
        """沿用建角协议和读取实现。"""
        self.sock.settimeout(60)
        return super().exact(count)


def prepare(room):
    """两人都通过原建角协议注册女枪，只在独立临时数据库内准备等级与背包。"""
    register = room.player

    def female(name, enter, job):
        """覆盖入场通用回放中队长的默认职业。"""
        return register(name, enter, 5)

    with patch.object(room, 'player', female):
        scripts = room.clients_at_gate(5)
    with closing(mysql_database.Session(room.root / 'characters.json')) as db, db:
        rows = db.execute('SELECT character_id FROM characters WHERE job=5 ORDER BY character_id').fetchall()
        for (uid,), rank in zip(rows, (1, 7), strict=True):
            db.execute('UPDATE characters SET level=60,grow_type=19 WHERE character_id=?', (uid,))
            db.execute('DELETE FROM character_skill_slots WHERE character_id=?', (uid,))
            db.executemany('REPLACE INTO character_skills VALUES(?,?,?)',
                           [(uid, skill, level) for skill, level in
                            [(27, 5), (28, 1), (50, 1), (79, 7), (80, 7), (81, 7), (95, 1), (96, rank)]])
            db.executemany('INSERT INTO character_skill_slots VALUES(?,?,?)',
                           [(uid, skill, 216 + i) for i, skill in enumerate((79, 96, 28, 50))])
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                       'VALUES(?,0,74,3037,30,0)', (uid,))
    return scripts


def observe(row):
    """从各角色自己的实际世界检查发射体、状态与回收，保留同一帧的数量。"""
    return [row['state'], sorted(n for n in row['passive_objects'] if n in (22247, 22269, 22271, 22272)),
            row.get('received_removals'),
            sorted(o for o in row['passive_object_states'] if o[0] in (22269, 22271, 22272))]


class AtMechanicParty(unittest.TestCase):
    """两席的输入错开，交叉观察本机与对方的改装、机枪和子弹。"""

    def test_host_and_member(self):
        """同房同时存在两个 G-0，双方各自独立创建与销毁，接收方实际显示所有种类。"""
        room = combat.PartyCombat('test_clients')
        with patch.object(characters, 'Peer', MechanicPeer):
            room.setUp()
            self.addCleanup(room.tearDown)
            scripts = prepare(room)
        out = Path(characters.ROOT) / 'artifacts/at_mechanic'
        out.mkdir(parents=True, exist_ok=True)
        samples, ready = [], None
        robots = []
        with room.streams(*scripts, isolate_config=True) as clients, (out / 'party.jsonl').open('w') as log:
            pids = [room.process.pid, *[client.pid for client in clients]]
            self.assertEqual(len(set(pids)), 3)
            print(json.dumps({'pids': pids, 'client': str(characters.CLIENT),
                              'server': str(characters.SERVER)}), file=log)
            for ms in range(0, 42000, 40):
                rel = ms - ready if ready is not None else -1
                for i, client in enumerate(clients):
                    t = rel - 960 * i
                    # G-0 工作期间两席先后满蓄放置 60003，队长先引爆，不应带走队员的机器人。
                    keys = dict(KeyQ=t == 400, KeyW=t == 2400, KeyX=3500 <= t < 6400,
                                KeyE=13520 <= rel - i * 320 < 15040, KeyR=rel == (16560, 18160)[i])
                    client.stdin.write(json.dumps(dict(ms=40, keys=keys)) + '\n')
                    client.stdin.flush()
                rows = []
                for client in clients:
                    self.assertTrue(select.select([client.stdout], [], [], 240)[0], (ms, client.pid))
                    line = client.stdout.readline()
                    self.assertTrue(line, (ms, client.pid, client.poll()))
                    rows.append(json.loads(line))
                if ready is None:
                    if not all(row['phase'] == 'Ready' for row in rows):
                        continue
                    ready, rel = ms, 0
                    self.assertEqual([r['local_seat'] for r in rows], [0, 1])
                    owners = [r['others'][0]['actor'] for r in reversed(rows)]
                    self.assertNotEqual(*owners)
                active = [sorted((m['source'], m['identity'], m['master'])
                                 for m in r['battle']['monsters']
                                 if m['index'] == 60003 and m['hp'] and not m['confirmed']) for r in rows]
                if not robots or active != robots[-1][1]:
                    print(json.dumps({'ms': rel, 'robots': active}), file=log, flush=True)
                    robots.append((rel, active))
                frame = [[observe(rows[i]), observe(rows[1-i]['others'][0])] for i in (0, 1)]
                if not samples or samples[-1][1] != frame:
                    print(json.dumps([rel, frame]), file=log, flush=True)
                    samples.append((rel, frame))
                if rel >= 26000:
                    break
                time.sleep(.005)
        self.assertIsNotNone(ready)
        self.assertGreaterEqual(rel, 26000)
        for screen in (0, 1):
            seen, controlled = {}, set()
            for at, members in robots:
                for source, identity, master in members[screen]:
                    self.assertIn(source, [[0x111, owner] for owner in owners])
                    self.assertEqual(seen.setdefault(source[1], identity), identity)
                    self.assertEqual(identity[0], 0xf000 + owners.index(source[1]))
                    if master is not None:
                        self.assertEqual(master, source[1])
                        controlled.add(master)
            self.assertEqual(set(seen), set(owners))
            self.assertEqual(controlled, set(owners))
            self.assertNotEqual(*seen.values())
            self.assertTrue(any(len(group[screen]) == 2 for _, group in robots))
            self.assertTrue(any(16560 < at < 18160 and [row[0][1] for row in group[screen]] == [owners[1]]
                                for at, group in robots), robots)
            self.assertFalse(robots[-1][1][screen])
        for view in (0, 1):
            self.assertTrue(any(all(22269 in seat[view][1] for seat in f) for _, f in samples), view)
            for seat in (0, 1):
                seen = [f[seat][view][1] for _, f in samples]
                totals = Counter(n for group in seen for n in group)
                self.assertEqual(set(totals), {22247, 22269, 22271, 22272}, (seat, view, totals))
                self.assertEqual(max(group.count(22269) for group in seen), 1)
                self.assertFalse(seen[-1], (seat, view))
                self.assertFalse(any(22247 in group and 22269 in group for group in seen))
        for seat in (0, 1):
            identities = []
            for view in (0, 1):
                objects = {}
                for at, frame in samples:
                    for index, identity, state, attacking in frame[seat][view][3]:
                        self.assertEqual(identity[0], 0xf000 + seat)
                        key = (index, *identity)
                        phases = objects.setdefault(key, [])
                        if not phases or phases[-1] != state:
                            phases.append(state)
                identities.append(set(objects))
                self.assertEqual(Counter(key[0] for key in objects), {22269: 1, 22271: 24, 22272: 12})
                for key, phases in objects.items():
                    # 05h 的地爆位只用于 22271。两类子件都必须在回收前进入状态 3。
                    self.assertEqual(phases, [2, 3, 4] if key[0] == 22269 else [2, 3],
                                     (seat, view, key, phases))
            self.assertEqual(*identities)
            self.assertGreaterEqual(samples[-1][1][seat][1][2], len(identities[0]))


if __name__ == '__main__':
    unittest.main()
