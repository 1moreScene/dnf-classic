"""队长与队员分别为对方装填，受援者用普通射击检验弹种。只在临时频道运行。"""
import json
import select
import mysql_database
import struct
import threading
import time
import unittest
from contextlib import closing
from unittest.mock import patch

import test_at_spitfire_party as emp


class SplitDestroy(emp.EmpNetwork):
    """保留首次丢失和重复重传，延后单独发出的子爆炸注销包直到观察席出现它。"""

    def __init__(self):
        """与正常丢包回放使用同一创建物件号。"""
        super().__init__(22213)
        self.release = threading.Event()
        self.held = []
        self.lock = threading.Lock()

    def deliver(self, sender, raw, dest):
        """只延后队员在丢失序号之后发出的 17h，前面的重传仍可立刻补齐空缺。"""
        if self.missing is not None:
            (seat, seq), _ = self.missing
            parts = list(emp.reliable_messages(raw))
            if parts and all(s == seat and q > seq for s, q, _ in parts) and any(
                    struct.unpack_from('<BH', msg) == (2, 0x17) for _, _, msg in parts):
                with self.lock:
                    if not self.release.is_set():
                        self.held.append((sender, raw, dest))
                        return
        super().deliver(sender, raw, dest)

    def observed(self):
        """只放行一次。原样投递所有暂存数据报，包括已在途的重复包。"""
        with self.lock:
            self.release.set()
            for args in self.held:
                super().deliver(*args)
            self.held.clear()


def prepare(room):
    """两个女枪角色使用不同等级的爆炎弹。只给临时角色设置 82 与实际快捷键。"""
    scripts = emp.prepare(room)
    with closing(mysql_database.Session(room.root / 'characters.json')) as db, db:
        rows = db.execute('SELECT character_id FROM characters WHERE job=5 ORDER BY character_id')
        for (uid,), rank in zip(rows.fetchall(), emp.RANKS, strict=True):
            db.executemany('REPLACE INTO character_skills VALUES(?,?,?)',
                           [(uid, 1, rank), (uid, 82, 1), (uid, 49, 1)])
            db.execute('DELETE FROM character_skill_slots WHERE character_id=?', (uid,))
            db.execute('INSERT INTO character_skill_slots VALUES(?,?,?)', (uid, 1, 216))
    return scripts


def state(player):
    """操作端与另一客户端分别按网络号记录同一发枪弹和子爆炸。"""
    return [player['state'], player['passive_object_states'], player['loaded_bullets'], player['elemental_bullets']]


class PartySupport(unittest.TestCase):
    """检查真实频道里技能使用、选人、发射与创建的席位和顺序。"""

    def test_members(self):
        """第一席选右、第二席选上。每次只让受援者向下开一枪，追到 22213 的接收与注销。"""
        self.replay(False)

    def test_lost_explosion(self):
        """丢弃队员的第一份地形 15h，重传到达时投递两遍，验证母弹登记与余量。"""
        self.replay(True)

    def test_lost_explosion_split(self):
        """将子体注销分到另一轮收件，强制在双方采样到同一实际爆炸及其消失。"""
        self.replay(True, split=True)

    def replay(self, lost, split=False):
        """每场独立注册角色，按实际收到的选人阶段给输入，两席保留原始包和可见的弹匣。"""
        room = emp.combat.PartyCombat('test_clients')
        with patch.object(emp.characters, 'Peer', emp.RegistrationPeer):
            room.setUp()
            self.addCleanup(room.tearDown)
            scripts = prepare(room)
        net = SplitDestroy() if split else emp.EmpNetwork(22213 if lost else None)
        ready = actors = None
        selected = [None, None]
        samples = []
        removals = []
        path = emp.characters.ROOT / 'artifacts/at_spitfire/party'
        path.mkdir(exist_ok=True, parents=True)
        try:
            with net.connect(room), room.streams(*scripts, isolate_config=True) as clients:
                try:
                    step = 40
                    for ms in range(0, 32000, step):
                        started = time.monotonic()
                        rel = ms - ready if ready is not None else -1
                        for i, client in enumerate(clients):
                            keys = {'KeyQ': rel == (400, 3600)[i]}
                            if selected[i] is None and any(
                                seat == i and op == 5 and body[4] == 10 and body[7:] == bytes([2])
                                for _, seat, _, op, body in net.events
                            ):
                                selected[i] = rel
                            keys[('ArrowRight', 'ArrowUp')[i]] = selected[i] == rel
                            fire = (5600, 2400)[i]
                            keys.update(KeyX=rel == fire, ArrowDown=fire <= rel < fire + 360)
                            client.stdin.write(json.dumps(dict(ms=step, keys=keys)) + '\n')
                            client.stdin.flush()
                        rows = []
                        for client in clients:
                            self.assertTrue(select.select([client.stdout], [], [], 180)[0])
                            line = client.stdout.readline()
                            self.assertTrue(line, (client.pid, ms, client.poll()))
                            rows.append(json.loads(line))
                        if ready is None:
                            if not all(r['phase'] == 'Ready' for r in rows):
                                continue
                            ready, rel = ms, 0
                            actors = [r['others'][0]['actor'] for r in reversed(rows)]
                        pair = [[state(rows[i]), state(rows[1-i]['others'][0])] for i in (0, 1)]
                        counts = [rows[1-i]['others'][0]['received_removals'] for i in (0, 1)]
                        if not removals or counts != removals[-1][1]:
                            removals.append([rel, counts])
                        if split and any(obj[0] == 22213 for obj in pair[1][1][1]):
                            net.observed()
                        if not samples or samples[-1][1] != pair:
                            samples.append([rel, pair])
                        if rel >= 8000:
                            break
                        # NUDP 聚合与重传用实际经过时间。虚拟输入跑得过快时，母弹创建和
                        # 注销会早于首次发包，观察席无法在两者之间采集到属性弹。
                        time.sleep(max(0, step / 1000 - (time.monotonic() - started)))
                finally:
                    net.closing_clients.set()
        finally:
            trace = dict(actors=actors, selected=selected, samples=samples, removals=removals, repeated=net.repeated,
                         dropped=net.missing[0] if net.missing else None,
                         events=[[*e, body.hex()] for *e, body in net.events])
            name = 'support-split.json' if split else 'support-lost.json' if lost else 'support.json'
            (path/name).write_text(json.dumps(trace, indent=2), encoding='utf8')
        self.assertIsNotNone(actors)
        self.assertEqual(net.repeated, lost)
        self.assertEqual(net.missing is not None, lost)
        for i, actor in enumerate(actors):
            events = [(op, body) for sender, seat, _, op, body in net.events
                      if seat == i and sender == actor]
            uses = [struct.unpack_from('<HHBB', b) for op, b in events if op == 0x19]
            self.assertEqual(uses, [(0x111, actor, 1, emp.RANKS[i])])
            casts = [b[7:] for op, b in events if op == 5 and b[4] == 10]
            self.assertEqual(len(casts), 3)
            self.assertEqual(casts[1:], [bytes([2]), bytes([1, actors[1-i]])])
            shots = [b for op, b in events if op == 0x15 and struct.unpack_from('<H', b, 11)[0] == 22213]
            self.assertEqual(len(shots), 1)
            identity = list(struct.unpack_from('<HH', shots[0], 17))
            # 677102 经 +2B4 取得射手身份，弹体和爆炸各用射手控制域中的独立编号。
            creator = struct.unpack_from('<HH', shots[0], 1)
            self.assertEqual(creator, (0x111, actor))
            packets = [b for op, b in events if op == 0x15]
            self.assertEqual([b[21] for b in packets], [1, 0])
            self.assertEqual(struct.unpack_from('<HH', packets[0], 1), creator)
            created = [struct.unpack_from('<HH', b, 17) for b in packets]
            parent = created[0]
            self.assertEqual(parent[0], 0xf000 + i)
            self.assertEqual(identity[0], parent[0])
            self.assertNotEqual(list(parent), identity)
            destroyed = [struct.unpack('<HH', b) for op, b in events if op == 0x17]
            self.assertEqual(created[1], tuple(identity))
            self.assertEqual(destroyed, created)
            counts = [row[i] for _, row in removals]
            self.assertEqual((counts[0], counts[-1]), (0, 2))
            for side in (0, 1):
                frames = [row[i][side] for _, row in samples]
                stock = [qty for _, _, loaded, _ in frames if loaded for skill, qty in [loaded] if skill == 1]
                self.assertTrue(stock)
                self.assertEqual(set(stock), {stock[0], stock[0] - 1})
                self.assertEqual(stock[-1], stock[0] - 1)
                self.assertEqual({tuple(source) for _, _, _, bullets in frames
                                  for source, _ in bullets}, {parent})
                self.assertTrue(all(len(objects) <= 1 for _, objects, _, _ in frames))
                seen = [obj[1] for _, objects, _, _ in frames for obj in objects if obj[0] == 22213]
                if not seen and lost and not split and i == 1 and side == 1:
                    # NUDP 连续序号可整批解阻。只有先命中存活实例的 17h 才计数。
                    # 同一采样间隔内须恰好注销这两个号。分开送达时仍要求画面里有子体。
                    self.assertEqual(set(counts), {0, 2})
                    self.assertTrue(any(obj[1] == list(parent)
                                        for _, objects, _, _ in frames for obj in objects))
                else:
                    self.assertEqual({tuple(uid) for uid in seen}, {tuple(identity)})
                self.assertFalse(frames[-1][1])


if __name__ == '__main__':
    unittest.main()
