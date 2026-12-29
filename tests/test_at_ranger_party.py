"""本地临时频道、独立队长和队员进程。验证 94、100 的触发、实际状态和物件身份。"""
from contextlib import closing
import json
import select
import mysql_database
import time
import unittest
from unittest.mock import patch

import test_characters as characters
import test_party_combat as party


class LocalPeer(characters.Peer):
    """为并行编译期间运行的建角协议预留时间。"""

    def exact(self, count):
        """只修改本回放的建角等待，不改客户端计时。"""
        self.sock.settimeout(300)
        return super().exact(count)


def prepare(room):
    """女枪两席均由建角协议产生，进图前在本回放的临时库装入两套等级。"""
    register = room.player

    def gunner(name, enter, job):
        """让公共组队入口同时按职业 5 申请队长和队员。"""
        return register(name, enter, 5)

    with patch.object(room, 'player', gunner):
        scripts = room.clients_at_gate(5)
    database = (room.root / 'characters.json').resolve(strict=True)
    if not database.is_relative_to((characters.ROOT / 'artifacts/characters').resolve()):
        raise ValueError(database)
    with closing(mysql_database.Session(database)) as db, db:
        ids = db.execute('SELECT character_id FROM characters WHERE job=5 ORDER BY character_id').fetchall()
        for (uid,), rank in zip(ids, (1, 5), strict=True):
            db.execute('UPDATE characters SET level=60,grow_type=? WHERE character_id=?', (0x11, uid))
            db.execute('DELETE FROM character_skill_slots WHERE character_id=?', (uid,))
            learned = [(3, 5), (6, 5), (7, 5), (18, 1), (32, 1), (35, 5), (94, rank), (100, rank)]
            db.executemany('REPLACE INTO character_skills VALUES(?,?,?)',
                           [(uid, i, level) for i, level in learned])
            db.executemany('INSERT INTO character_skill_slots VALUES(?,?,?)',
                           [(uid, i, 216 + n) for n, i in enumerate((100, 7, 6, 3))])
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                       'VALUES(?,0,74,3037,30,0)', (uid,))
    return scripts


def snapshot(actor):
    """保留每个有网络号的物件，避免只靠画面出现就算作另一席已经成功接收。"""
    objects = [(n, tuple(key), phase) for n, key, phase, _ in actor['passive_object_states']
               if 22263 <= n <= 22268 or 22273 <= n <= 22277]
    return actor['state'], actor['facing'], actor['motion'], tuple(actor['position']), objects


class AtRangerParty(unittest.TestCase):
    """两个独立客户端错开输入，并对比本人和远端画面内的角色动作和网络号。"""

    def test_host_and_member(self):
        """X 接强制刺踢触发隐匿切割，变身中连射三次并接刺踢、钉刺射和觉醒键。"""
        room = party.PartyCombat('test_clients')
        with patch.object(characters, 'Peer', LocalPeer):
            room.setUp()
            self.addCleanup(room.tearDown)
            setup = prepare(room)
        folder = characters.ROOT / 'artifacts/at_ranger'
        folder.mkdir(parents=True, exist_ok=True)
        samples, ready = [], None
        received = [set(), set()]
        with room.streams(*setup, isolate_config=True) as clients, (folder / 'party.jsonl').open('w') as log:
            pids = [room.process.pid] + [c.pid for c in clients]
            self.assertEqual(len(set(pids)), 3)
            print(json.dumps(dict(pids=pids, client=str(characters.CLIENT), server=str(characters.SERVER))),
                  file=log, flush=True)
            for elapsed in range(0, 30000, 40):
                rel = elapsed - ready if ready is not None else -1
                for i, c in enumerate(clients):
                    t = rel - i * 800
                    keys = dict(KeyW=t in (400, 6560), KeyQ=t in (1720, 8760),
                                KeyX=t in (320, 3320, 3600, 3880, 7720), KeyE=t == 7320)
                    c.stdin.write(json.dumps(dict(ms=40, keys=keys)) + '\n')
                    c.stdin.flush()
                rows = []
                for i, c in enumerate(clients):
                    self.assertTrue(select.select([c.stdout], [], [], 300)[0], (elapsed, c.pid))
                    line = c.stdout.readline()
                    if not line:
                        self.fail((elapsed, c.poll(), (room.root / f'party-{i}.log').read_text()[-1200:]))
                    rows.append(json.loads(line))
                if ready is None:
                    if not all(row['phase'] == 'Ready' for row in rows):
                        continue
                    ready = elapsed
                    self.assertEqual([row['local_seat'] for row in rows], [0, 1])
                view = [[snapshot(rows[i]), snapshot(rows[1-i]['others'][0])] for i in (0, 1)]
                for i in (0, 1):
                    receipts = {(n, tuple(identity)) for n, identity in
                                rows[1-i]['others'][0]['received_twin_objects']}
                    self.assertTrue(received[i] <= receipts, (i, rel, received[i], receipts))
                    received[i] = receipts
                if not samples or samples[-1] != view:
                    samples.append(view)
                    print(json.dumps([rel, view]), file=log, flush=True)
                if rel >= 14400:
                    break
                # 每个逻辑步留一个等长的传输窗口，同时核对活动物件和已登记的接收记录。
                time.sleep(.040)
            (folder / 'received.json').write_text(json.dumps([sorted(ids) for ids in received]))
        self.assertIsNotNone(ready)
        self.assertGreaterEqual(rel, 14400)
        for i in (0, 1):
            sets = []
            for view in (0, 1):
                frames = [s[i][view] for s in samples]
                states = {state for state, *_ in frames}
                for code in (23, 45, 49, 53, 54, 55):
                    self.assertIn(f'JobSpecific({code})', states, (i, view, states))
                ids = {(n, key) for *_, objects in frames for n, key, _ in objects}
                self.assertEqual({n for n, _ in ids}, {22265, 22273, 22274, 22275}, (i, view, ids))
                self.assertEqual(sum(n == 22274 for n, _ in ids), 1)
                self.assertTrue(any(n == 22274 and phase == 3 for *_, objs in frames for n, _, phase in objs))
                self.assertFalse(frames[-1][-1])
                self.assertEqual(frames[-1][0], 'Standing')
                sets.append(ids)
            # 15 和 17 若在同一轮读取，场上列表不再包含已结束的弹。比较同房接收记录与本人实际发出的身份。
            local, remote = sets
            self.assertEqual(sum(n == 22275 for n, _ in local), 3)
            self.assertEqual({v for v in local if v[0] >= 22273}, received[i], (i, local, received[i]))
            self.assertEqual(remote, local, (i, local, remote))
            for code in (45, 49, 53, 54, 55):
                actual = [{(facing, motion, pos) for sample in samples
                           for state, facing, motion, pos, _ in [sample[i][view]] if state == f'JobSpecific({code})'}
                          for view in (0, 1)]
                self.assertTrue(actual[0] & actual[1], (i, code, actual))


if __name__ == '__main__':
    unittest.main()
