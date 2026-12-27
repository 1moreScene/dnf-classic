"""在独立数据库中启动两个带协议和输入的客户端，核对气功师施放与接收端。"""
from collections import Counter
from contextlib import closing
import json
from pathlib import Path
import sqlite3
import time
import unittest

import test_party_combat


def prepare_fighter(root, skills):
    """只给临时频道中的格斗家设置技能、快捷键和无色小晶块。"""
    with closing(sqlite3.connect(root / 'characters.sqlite')) as db, db:
        uid, = db.execute('SELECT character_id FROM characters WHERE job=1').fetchone()
        db.execute('UPDATE characters SET level=60,grow_type=17 WHERE character_id=?', (uid,))
        db.execute('DELETE FROM character_skill_slots WHERE character_id=?', (uid,))
        levels = [(8, 4), (12, 5), (42, 5), (40, 1), (69, 1), (67, 1), (16, 16 if 67 in skills else 1),
                  (90, 1), (78, 1), (79, 1), (30, 1)]
        if 67 in skills:
            db.execute('INSERT OR REPLACE INTO character_items(character_id,space,slot,item_id,additional,durability) '
                       'VALUES(?,3,9,29115,0,1)', (uid,))
        db.executemany('INSERT OR REPLACE INTO character_skills VALUES(?,?,?)',
                       [(uid, i, n) for i, n in levels])
        db.executemany('INSERT INTO character_skill_slots VALUES(?,?,?)',
                       [(uid, skill, 216 + i) for i, skill in enumerate(skills)])
        db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                   'VALUES(?,0,74,3037,30,0)', (uid,))


def frame(row, own):
    """分别读取施放者和另一端对应的角色，召唤物从所在地图的实际怪物表取。"""
    player = row if own else row['others'][0]
    records = [m for m in row['battle']['monsters'] if m['index'] in (60040, 60012)]
    summons = [m['index'] for m in records if m['visible'] and m['hp'] > 0]
    return dict(state=player['state'], objects=player['passive_objects'], summons=summons,
                registered=[m['identity'] for m in records],
                removals=player.get('received_removals'))


class NenParty(unittest.TestCase):
    """双方都走键盘、公共状态、对象创建与移除链路。"""

    def replay(self, skills, keys_at, duration, name):
        """以双方均 Ready 为零点。每帧记录双方实际对象，按变化写入便于追查。"""
        room = test_party_combat.PartyCombat('test_clients')
        room.setUp()
        self.addCleanup(room.tearDown)
        accounts, host, guest = room.clients_at_gate(1)
        prepare_fighter(room.root, skills)
        out = Path(__file__).resolve().parents[1] / 'artifacts/nen-master/duo'
        out.mkdir(parents=True, exist_ok=True)
        samples = []
        ready = None
        with room.streams(accounts, host, guest) as clients, (out / (name + '.jsonl')).open('w') as log:
            for ms in range(0, duration + 14000, 40):
                rel = ms - ready if ready is not None else -1
                keys = {'Key' + key: rel in times for key, times in keys_at.items()}
                for i, client in enumerate(clients):
                    event = dict(ms=40, keys=keys if i else dict.fromkeys(keys, False))
                    client.stdin.write(json.dumps(event) + '\n')
                    client.stdin.flush()
                rows = []
                for client in clients:
                    line = client.stdout.readline()
                    self.assertTrue(line, (ms, client.pid, client.poll()))
                    rows.append(json.loads(line))
                if ready is None:
                    if not all(row['phase'] == 'Ready' for row in rows):
                        continue
                    ready, rel = ms, 0
                    if 67 in skills:
                        worn = rows[1]['worn']['appearance']
                        self.assertIn(29115, [item['item'] for item in worn if item['slot'] == 9])
                pair = [frame(rows[1], True), frame(rows[0], False)]
                if not samples or samples[-1][1] != pair:
                    log.write(json.dumps([rel, pair]) + '\n')
                samples.append((rel, pair))
                if rel == duration:
                    break
                time.sleep(.005)
        self.assertTrue(samples)
        self.assertEqual(samples[-1][0], duration)
        return samples

    def test_dragon_after_buffs(self):
        """先施放念气环绕、念气罩。晚于进房 5 秒的雷龙也必须出现并完整收回。"""
        keys = dict(zip('QWERTY', [[400], [2800], [5400], [14000], [16600], [19920]]))
        samples = self.replay([40, 42, 90, 69, 12, 16], keys, 34000, 'skills')
        for i, side in enumerate(('施放端', '接收端')):
            with self.subTest(side=side):
                peak = Counter()
                times = []
                for at, pair in samples:
                    player = pair[i]
                    peak |= Counter(player['objects'] + player['summons'])
                    if player['state'] == 'JobSpecific(60)':
                        times.append(at)
                self.assertTrue(times, side)
                self.assertGreater(times[-1] - times[0], 1000)
                parts = (21041, 21042, 21043)
                self.assertEqual([peak[k] for k in parts], [1, 14, 1])
                self.assertTrue(any([p[i]['objects'].count(k) for k in parts] == [1, 14, 1]
                                    for _, p in samples))
                for obj in (21007, 21010, 60040, 21002, 21006):
                    self.assertGreater(peak[obj], 0, (side, obj, peak))
                self.assertEqual(samples[-1][1][i]['state'], 'Standing')
                last = samples[-1][1][i]
                self.assertFalse(last['objects'] or last['registered'], last)
                if i:
                    self.assertGreaterEqual(last['removals'], 16)

    def test_flower_charge(self):
        """手套下用螺旋念气场给千莲怒放充能，二次按键后两端观察引爆和回收。"""
        samples = self.replay([67, 16], {'Q': [400, 6600], 'W': [3600]}, 12000, 'flowers')
        for i, side in enumerate(('施放端', '接收端')):
            with self.subTest(side=side):
                seen = {}
                for at, pair in samples:
                    for obj in pair[i]['objects'] + pair[i]['summons']:
                        seen.setdefault(obj, at)
                for obj in (60012, 21006, 21021):
                    self.assertIn(obj, seen)
                self.assertLess(seen[60012], seen[21006])
                self.assertLess(seen[21006], seen[21021])
                self.assertGreaterEqual(seen[21021], 6600)
                last = samples[-1][1][i]
                self.assertFalse(last['objects'] or last['registered'], last)

    def test_flower_timeout(self):
        """零档花拒绝二次按键。到期走死亡和注销，不能凭空出现 21021。"""
        samples = self.replay([67], {'Q': [400, 3600]}, 26000, 'timeout')
        for i, side in enumerate(('施放端', '接收端')):
            with self.subTest(side=side):
                live = [at for at, pair in samples if 60012 in pair[i]['summons']]
                self.assertTrue(live)
                self.assertLess(live[0], 3600)
                self.assertGreater(live[-1], 10000)
                self.assertFalse(any(21021 in pair[i]['objects'] for _, pair in samples))
                last = samples[-1][1][i]
                self.assertFalse(last['registered'] or last['objects'], last)


if __name__ == '__main__':
    unittest.main()
