"""两个独立离屏客户端在本机临时频道施放 98。检查 15h 归属、05h 顺序和重传后的实际对象。"""

from contextlib import closing
import hashlib
import json
from pathlib import Path
import select
import mysql_database
import struct
import time
import unittest
from unittest.mock import patch

from party_loss import PartyLoss, reliable_messages
import test_party_combat as combat
import test_characters as characters

EMP = (22278, 22279, 22280, 22281)
RANKS = (1, 2)


class RegistrationPeer(characters.Peer):
    """并行构建较慢时仍允许本机临时频道完成账号注册。"""

    def exact(self, count):
        """只延长本测试注册、建角时的 Python 等待，不修改客户端或协议计时。"""
        self.sock.settimeout(180)
        return super().exact(count)


def prepare(room):
    """只改临时数据库，两个角色都按女枪建角，让选人和队员资料各自装入实际等级。"""
    register = room.player

    def gunner(name, enter, job):
        """clients_at_gate 默认给第一席建立鬼剑士，在这里也按女神枪手建立。"""
        return register(name, enter, 5)

    with patch.object(room, 'player', gunner):
        clients = room.clients_at_gate(5)
    with closing(mysql_database.Session(room.root / 'characters.json')) as db, db:
        rows = db.execute('SELECT character_id FROM characters WHERE job=5 ORDER BY character_id')
        for (uid,), rank in zip(rows.fetchall(), RANKS, strict=True):
            db.execute('UPDATE characters SET level=60,grow_type=? WHERE character_id=?', (0x14, uid))
            db.execute('DELETE FROM character_skill_slots WHERE character_id=?', (uid,))
            db.executemany('REPLACE INTO character_skills VALUES(?,?,?)',
                           [(uid, 98, rank), (uid, 99, 1), (uid, 57, 5)])
            db.execute('INSERT INTO character_skill_slots VALUES(?,?,?)', (uid, 98, 216))
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                       'VALUES(?,0,74,3037,30,0)', (uid,))
    return clients


class EmpNetwork(PartyLoss):
    """只记录这次隔离会话中发出的可靠消息，不改写任何技能正文。"""

    def __init__(self, drop_object=EMP[0]):
        """用发送席位与可靠序号确定同一聚合包，保留包内所有消息及其顺序。"""
        super().__init__()
        self.events = []
        self.seen = set()
        self.drop_object = drop_object
        self.missing = None
        self.repeated = False

    def forward(self, receiver):
        """队员第一次创建指定物件的整份数据报丢失，重传到达时发两次，检验接收端去重。"""
        raw, source = receiver.recvfrom(65535)
        if source[0] != '127.0.0.1' or source[1] not in self.routes:
            return
        actor, sender = self.routes[source[1]]
        dest = next(port for port, (_, sock) in self.routes.items() if sock is receiver)
        batch = set()
        drop = repeat = False
        for seat, seq, message in reliable_messages(raw):
            key = seat, seq
            if self.missing == (key, message) and not self.repeated:
                repeat = True
            if key in self.seen:
                continue
            batch.add(key)
            kind, op = struct.unpack_from('<BH', message)
            if (kind, op) not in ((2, 5), (2, 0x13), (2, 0x14), (2, 0x15), (2, 0x17), (2, 0x19)):
                continue
            # 与 test_pvp_combat.DuelNetwork 相同的 NUDP 消息正文格式。
            body = bytes((((b << 3) | (b >> 5)) & 255) ^ 4 for b in message[7:])
            self.events.append((actor, seat, seq, op, body))
            if (seat == 1 and op == 0x15 and self.missing is None
                    and struct.unpack_from('<H', body, 11)[0] == self.drop_object):
                self.missing = key, message
                drop = True
        self.seen.update(batch)
        if drop:
            return
        for _ in range(2 if repeat else 1):
            self.deliver(sender, raw, dest)
        self.repeated |= repeat

    def deliver(self, sender, raw, dest):
        """转发完整数据报。专项回放可在这里控制到达时刻，不改写报文。"""
        sender.sendto(raw, ('127.0.0.1', dest))


def snapshot(player):
    """记录玩家归属下实际仍存活的四个 OBJ，其他对象和地图装饰不计。"""
    return [player['state'], [n for n in player['passive_objects'] if n in EMP],
            player.get('received_removals')]


class EmpParty(unittest.TestCase):
    """用临时服务器、两份独立客户端和真实网络回放队长与队员的施放。"""

    def replay(self, room, net, scripts):
        """只在两端都进入 Ready 后开始输入，用观察席实际 ActorId 与本机席位交叉核对。"""
        samples = []
        actors = None
        pids = []
        ready = None
        out = Path(characters.ROOT) / 'artifacts/at_spitfire/party'
        out.mkdir(parents=True, exist_ok=True)
        # 这两个临时账户使用独立键位配置，不读用户已有的键位文件。
        binaries = {}
        for program in (characters.SERVER, characters.CLIENT):
            with program.open('rb') as src:
                binaries[program.name] = hashlib.file_digest(src, 'sha256').hexdigest()
        try:
            with net.connect(room), room.streams(*scripts, isolate_config=True) as clients:
                pids = [room.process.pid, *(p.pid for p in clients)]
                self.assertEqual(len(set(pids)), 3)
                try:
                    for ms in range(0, 32000, 40):
                        rel = ms - ready if ready is not None else -1
                        for i, client in enumerate(clients):
                            event = dict(ms=40, keys={'KeyQ': rel == (400, 1000)[i]})
                            client.stdin.write(json.dumps(event) + '\n')
                            client.stdin.flush()
                        rows = []
                        for client in clients:
                            self.assertTrue(select.select([client.stdout], [], [], 180)[0],
                                            ('等待离屏客户端超时', ms, client.pid))
                            line = client.stdout.readline()
                            self.assertTrue(line, (ms, client.pid, client.poll()))
                            rows.append(json.loads(line))
                        if ready is None:
                            if not all(row['phase'] == 'Ready' for row in rows):
                                continue
                            ready, rel = ms, 0
                            self.assertEqual([r['local_seat'] for r in rows], [0, 1])
                            actors = [r['others'][0]['actor'] for r in reversed(rows)]
                            self.assertNotEqual(*actors)
                        pair = [[snapshot(rows[i]), snapshot(rows[1-i]['others'][0])] for i in (0, 1)]
                        if not samples or samples[-1][1] != pair:
                            samples.append([rel, pair])
                        if rel >= 16000:
                            break
                        time.sleep(.005)
                    self.assertIsNotNone(ready)
                    self.assertGreaterEqual(rel, 16000)
                finally:
                    net.closing_clients.set()
        finally:
            trace = dict(binaries=binaries, pids=pids, actors=actors, ranks=RANKS,
                         samples=samples, repeated=net.repeated,
                         dropped=net.missing[0] if net.missing else None,
                         events=[[*e, body.hex()] for *e, body in net.events])
            (out / 'emp.json').write_text(json.dumps(trace, indent=2), encoding='utf8')
        return actors, samples

    def check_wire(self, events, actor, seat):
        """与两个控制端的 15h 对比 05h/17h，检查子物件参数的来源以及附加数据宽度。"""
        born, timeline, ends, uses = {}, [], [], []
        domain = 0xf000 + seat
        for sender, slot, seq, op, body in events:
            if op == 0x19 and body[4] == 98 and slot == seat:
                self.assertEqual(sender, actor)
                uses.append(struct.unpack_from('<HHBB', body))
            elif op == 0x15:
                index = struct.unpack_from('<H', body, 11)[0]
                if index not in EMP or slot != seat:
                    continue
                self.assertEqual(sender, actor)
                self.assertNotIn(index, born)
                owner = struct.unpack_from('<HH', body, 1)
                param, net, uid, moving, facing = struct.unpack_from('<iHHBB', body, 13)
                self.assertEqual((net, moving), (domain, 0))
                self.assertEqual(owner, (0x111, actor) if index == EMP[0] else born[EMP[0]])
                self.assertNotIn((net, uid), born.values())
                born[index] = net, uid
                timeline.append(index)
                length = struct.unpack_from('<I', body, 29)[0]
                self.assertEqual(length, (23, 0, 0, 12)[EMP.index(index)])
                self.assertEqual(len(body), 36 + length)
                if index == EMP[0]:
                    damage = struct.unpack_from('<4f', body, 33)
                    direction = facing
                    self.assertIn(direction, (0, 1))
                else:
                    self.assertEqual(facing, direction)
                    self.assertEqual(param, int(damage[{22279: 1, 22280: 3, 22281: 2}[index]]))
                    if index == 22281:
                        x, y, z = struct.unpack_from('<3h', body, 23)
                        self.assertEqual(z, 0)
                        self.assertEqual(struct.unpack_from('<3f', body, 33), (x, y, 104))
            elif op in (5, 0x17):
                identity = struct.unpack_from('<HH', body)
                if op == 5 and identity == (0x111, actor) and body[4] == 10:
                    self.assertEqual((sender, slot), (actor, seat))
                    self.assertEqual(struct.unpack_from('<H', body, 5)[0], len(body) - 7)
                    # 05h 的 0、1、98 均落在单字节状态参数范围内。
                    if body[7:10] == bytes((0, 0, 98)):
                        timeline.append('准备')
                    elif body[7:] == bytes((1,)):
                        timeline.append('出手')
                    continue
                if identity not in born.values():
                    continue
                self.assertEqual((sender, slot), (actor, seat))
                if op == 5:
                    self.assertEqual(identity, born[EMP[0]])
                    timeline.append(body[4])
                else:
                    ends.append(identity)
        self.assertEqual(uses, [(0x111, actor, 98, RANKS[seat])])
        self.assertEqual(timeline, ['准备', '出手', 22278, 22279, 3, 22280, 4, 22281, 5])
        self.assertCountEqual(ends, [born[n] for n in (22278, 22280, 22281)])
        return damage

    def test_host_and_member(self):
        """双方均走真实 Q 键，同场两个等级，子对象不能串到另一席或因重发多生成。"""
        room = combat.PartyCombat('test_clients')
        with patch.object(characters, 'Peer', RegistrationPeer):
            room.setUp()
            self.addCleanup(room.tearDown)
            scripts = prepare(room)
        net = EmpNetwork()
        actors, samples = self.replay(room, net, scripts)
        self.assertIsNotNone(net.missing)
        self.assertTrue(net.repeated)
        damages = []
        for seat, actor in enumerate(actors):
            damages.append(self.check_wire(net.events, actor, seat))
            for view in (0, 1):
                with self.subTest(seat=seat, view=view):
                    frames = [pair[seat][view] for _, pair in samples]
                    self.assertIn('Casting', [f[0] for f in frames])
                    for index in EMP:
                        self.assertEqual(max(f[1].count(index) for f in frames), 1, index)
                    self.assertEqual(frames[-1][1], [22279])
        self.assertNotEqual(*damages)


if __name__ == '__main__':
    unittest.main()
