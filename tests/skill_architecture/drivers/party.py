"""两份正式客户端、独立频道和隔离 MySQL。逐帧保留两席视角，原样转发并记录可靠消息。"""
import json
import select
import struct
import sys
import time
from contextlib import closing
from enum import IntEnum
from pathlib import Path
from unittest.mock import patch

SUITE = Path(__file__).resolve().parents[1]
ROOT = SUITE.parents[1]
sys.path.insert(0, str(ROOT / 'tests'))
import mysql_database
import test_characters as characters
import test_party_combat as combat
from party_loss import PartyLoss, reliable_messages
from test_at_spitfire_party import RegistrationPeer
from viewport import check_frame

STEP_MS = 40
DURATION_MS = 10000


class Domain(IntEnum):
    """沿用对等协议的角色域，排除同席怪物和 APC 消息。"""
    CHARACTER = 0x111


class Peer(IntEnum):
    """Citris 对等消息编号，与 dnf_protocol::peer 交叉检查。"""
    STATE = 0x05
    HIT = 0x13
    DAMAGE = 0x14
    CREATE = 0x15
    SUMMON = 0x16
    REMOVE = 0x17
    USE = 0x19
    EFFECT = 0x1a


class Capture(PartyLoss):
    """以席位和可靠序号标识一份聚合包，不能把包内多个同类消息合并。"""

    def __init__(self):
        """每对客户端独立计数。"""
        super().__init__()
        self.seen = set()
        self.packets = []
        self.now = -1

    def forward(self, receiver):
        """每份可靠消息包括原七字节头、明文正文、转发时刻与重复标志。"""
        raw, source = receiver.recvfrom(65535)
        if source[0] != '127.0.0.1' or source[1] not in self.routes:
            return
        actor, sender = self.routes[source[1]]
        dest = next(port for port, (_, sock) in self.routes.items() if sock is receiver)
        batch = set()
        for seat, seq, data in reliable_messages(raw):
            kind, op = struct.unpack_from('<BH', data)
            key = seat, seq
            batch.add(key)
            if kind == 2:
                body = bytes((((b << 3) | (b >> 5)) & 255) ^ 4 for b in data[7:])
                self.packets.append([self.now, seat, seq, actor, op, body.hex(), data.hex(), key in self.seen])
        self.seen.update(batch)
        sender.sendto(raw, ('127.0.0.1', dest))


def prepare(room, roles):
    """通过频道建角，只向本次临时库写入等级、技能、快捷键和无色小晶块。"""
    register = room.player
    jobs = iter(r['job'] for r in roles)

    def player(name, enter, job):
        """两边按各自职业获取初始装备。"""
        return register(name, enter, next(jobs))

    with patch.object(room, 'player', player):
        scripts = room.clients_at_gate()
    with closing(mysql_database.Session(room.root / 'characters.json')) as db, db:
        rows = db.execute('SELECT character_id,job FROM characters ORDER BY character_id')
        for (uid, job), role in zip(rows.fetchall(), roles, strict=True):
            assert job == role['job']
            db.execute('UPDATE characters SET level=60,grow_type=? WHERE character_id=?', (role['growth'], uid))
            db.execute('DELETE FROM character_skill_slots WHERE character_id=?', (uid,))
            db.executemany('REPLACE INTO character_skills VALUES(?,?,?)',
                           [(uid, skill, rank) for skill, rank in role['skills']])
            db.execute('INSERT INTO character_skill_slots VALUES(?,?,?)', (uid, role['skills'][0][0], 216))
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                       'VALUES(?,0,74,3037,30,0)', (uid,))
    return scripts


def session(folder, roles, duration, movement=None):
    """按 Ready 对齐输入，保留每个逻辑帧及实际报文的原顺序。"""
    folder.mkdir(parents=True)
    room = combat.PartyCombat('test_clients')
    net = Capture()
    frames = []
    inputs = []
    with patch.object(characters, 'Peer', RegistrationPeer):
        room.setUp()
        try:
            scripts = prepare(room, roles)
            with net.connect(room), room.streams(*scripts, isolate_config=True) as clients:
                pids = [room.process.pid, *(p.pid for p in clients)]
                assert len(set(pids)) == 3
                ready = None
                try:
                    for ms in range(0, duration + 32000, STEP_MS):
                        now = ms - ready if ready is not None else -1
                        net.now = now
                        for seat, client in enumerate(clients):
                            press = any(a <= now < b for a, b in roles[seat]['press'])
                            event = dict(ms=STEP_MS, keys={'KeyQ': press})
                            if movement and frames:
                                event['keys'] = movement(now, seat, frames[-1][1][seat])
                            if frames:
                                inputs.append([now, seat, event['keys']])
                            if now in (600, 1600, 2800, 4400):
                                event['screenshot'] = str(folder / f'{seat}-{now}.png')
                            client.stdin.write(json.dumps(event) + '\n')
                            client.stdin.flush()
                        rows = []
                        for client in clients:
                            assert select.select([client.stdout], [], [], 180)[0], (client.pid, ms)
                            line = client.stdout.readline()
                            assert line, (ms, client.pid, client.poll())
                            rows.append(json.loads(line))
                        if ready is None:
                            if not all(row['phase'] == 'Ready' for row in rows):
                                continue
                            ready, now = ms, 0
                            assert [row['local_seat'] for row in rows] == [0, 1]
                        frames.append([now, rows])
                        if now >= duration:
                            break
                        time.sleep(STEP_MS / 1000)
                finally:
                    net.closing_clients.set()
        finally:
            room.tearDown()
    (folder / 'session.json').write_text(json.dumps(dict(pids=pids, frames=frames, packets=net.packets, inputs=inputs)))
    assert frames and frames[-1][0] == duration
    for path in folder.glob('*.png'):
        check_frame(path)
    for seat, role in enumerate(roles):
        actor = frames[0][1][1-seat]['others'][0]['actor']
        events = [(Peer(op).name, body) for t, s, _, src, op, body, _, retry in net.packets
                  if t >= 0 and seat == s and actor == src and op in Peer._value2member_map_ and not retry]
        print(folder.name, seat, actor, events[:25], flush=True)
        skill, level = role['skills'][0]
        source = struct.pack('<HHBB', Domain.CHARACTER, actor, skill, level)
        assert any(name == Peer.USE.name and bytes.fromhex(data).startswith(source)
                   for name, data in events), (folder, seat, actor, skill, level)


if __name__ == '__main__':
    cases = json.loads((SUITE / 'fixtures/party.json').read_text())
    for name in sys.argv[2:] or cases:
        session(Path(sys.argv[1]).resolve() / name, cases[name], DURATION_MS)
