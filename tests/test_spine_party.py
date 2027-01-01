"""两条独立频道连接复核脊椎首图、委派和击杀结算，数据库仅使用临时角色。"""
from contextlib import closing
import mysql_database
import struct
import unittest
from unittest.mock import patch

import test_party as party
import test_party_combat as combat
from test_career_dungeons import check_death


class SpinePeer(party.characters.Peer):
    """与同项目的频道回放一致，为并行编译时的临时账号注册和登录保留时间。"""

    def receive(self):
        """只改本用例的读取超时，保留 TLS 握手、封包及所有断言。"""
        self.sock.settimeout(30)
        return super().receive()


class SpineParty(unittest.TestCase):
    """复用真实 TLS 会话和原 06h 报文。每张图启动一个临时服务器。"""

    start = party.PartyTests.start
    stop = party.PartyTests.stop
    tearDown = party.PartyTests.tearDown
    peer = party.PartyTests.peer
    player = party.PartyTests.player
    read = party.PartyTests.read
    command = party.PartyTests.command
    invite = party.PartyTests.invite
    update = party.PartyTests.update
    assign = combat.PartyCombat.assign
    barrier = combat.PartyCombat.barrier
    ready = combat.PartyCombat.ready
    progress = combat.PartyCombat.progress

    def setUp(self):
        """退出本次用例即恢复公共连接类。"""
        self.enterContext(patch.object(party.characters, 'Peer', SpinePeer))
        party.PartyTests.setUp(self)

    def select(self, p, slot):
        """只为两名夹具角色设置等级和西海岸存档，实际选图和加载仍由频道处理。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=37')
            db.execute('INSERT IGNORE INTO character_area SELECT character_id,3,2,474,234,5 FROM characters')
        p.send(4, bytes([slot]))
        kind, opcode, body = p.receive()
        self.assertEqual((kind, opcode, body[0]), (1, 4, 1))
        p.actor = struct.unpack_from('<H', body, 9)[0]
        p.read_player_sync()
        p.send(37, party.position(474, 234, speed=0))
        while True:
            kind, op, data = p.receive()
            self.assertEqual(kind, 0)
            if op == 24:
                self.assertEqual(data[:2], bytes([3, 2]))
                break
            self.assertIn(op, (3, 5, 12, 21, 23, 99))

    def gate(self, p):
        """依次走过西海岸、魔法师公会、天帷巨兽入口，使用原地图互通矩形。"""
        for x, y, area, dx, dy in [(474, 330, 0, 667, 186), (330, 172, 1, 383, 358),
                                   (1770, 270, 4, 17, 285)]:
            p.send(37, party.position(x, y))
            self.command(p, 38, struct.pack('<BBHHB', 3, area, dx, dy, 5), bytes(2))
            self.assertEqual(self.read(p, 24)[:2], bytes([3, area]))
        p.send(37, party.position(1098, 300, 6))

    def check_party(self, dungeon, maps):
        """核对两端身份，拒绝非房主越权、旧席和重复上报，保留角色归属与两人的经验。"""
        names = ('脊椎甲', '脊椎乙')
        users = [self.player(name) for name in names]
        host, member = users
        self.invite(host, member)
        self.update(users, 0, bytes([0, 4]) + party.seats(0, *users))
        for p in users:
            self.gate(p)
        self.command(host, 15)
        for p in users:
            self.read(p, 26)
            self.assertEqual(self.read(p, 27), struct.pack('<IBB', 1, 0, 0))
        self.command(host, 16, struct.pack('<HBB', dungeon, 0, 0))
        frames = [(self.read(p, 28), self.read(p, 29)) for p in users]
        self.assertEqual(frames[0], frames[1])
        info, room = frames[0]
        self.assertEqual(struct.unpack_from('<H', info)[0], dungeon)
        self.assertIn(struct.unpack_from('<H', room, 8)[0], maps)
        machine = party.DungeonMachine()
        masks = [machine.loading(*party.loading_data(self.root, name), mask=0x5566) for name in names]
        self.ready(users, masks)
        first = struct.unpack_from('<HBHHBBBB', room, 11)
        uid = first[2]
        command = struct.pack('<HH25x', uid, host.actor)
        self.assign(member, uid, member.actor, accepted=False)
        self.assign(host, uid, member.actor)
        before = self.progress()
        host.send(42, command)
        self.barrier(host)
        self.assertEqual(self.progress(), before)
        member.send(42, command)
        notices = []
        for p in users:
            notices.append(self.read(p, 38))
            check_death(self, p, first, notices[-1])
            self.assertGreater(struct.unpack_from('<I', self.read(p, 37), 1)[0], 0)
        self.assertEqual(notices[0], notices[1])
        after = self.progress()
        self.assertTrue(all(new[0] > old[0] for old, new in zip(before, after, strict=True)))
        self.assign(host, uid, host.actor, accepted=False)
        member.send(42, command)
        self.barrier(member)
        self.assertEqual(self.progress(), after)
        self.transition(users, masks, room, command)

    def transition(self, users, masks, room, stale):
        """按首图唯一出口清房后过门，再清下一房回访，前一房的控制与击杀不可带入。"""
        host, member = users
        index = struct.unpack_from('<H', room, 8)[0]
        # s3801 仅左门，s4001、s4002 仅下门。坐标来自 MAP 的 [pathgate pos]。
        dx, dy, x, y = {3801: (-1, 0, 10, 278), 4001: (0, 1, 809, 318),
                        4002: (0, 1, 784, 318)}[index]
        dest = (room[0] + dx, room[1] + dy)

        def clear(data, skip):
            """两席必须逐行确认同一个 38，经验另由频道按角色计算。"""
            rows = list(struct.iter_unpack('<HBHHBBBB', data[11:11 + 11 * data[10]]))
            for row in rows[skip:]:
                host.send(42, struct.pack('<HH25x', row[2], host.actor))
                hits = [self.read(p, 38) for p in users]
                self.assertEqual(hits[0], hits[1])
                for p, body in zip(users, hits, strict=True):
                    check_death(self, p, row, body)
                    self.read(p, 37)
            return {r[2] for r in rows}

        def move(to, gate, create):
            """检查 29 的地图种子、创建与复用，再分别提交两席的 40。"""
            host.send(48, struct.pack('<BBII28x', *to, *gate))
            frames = [self.read(p, 29) for p in users]
            self.assertEqual(frames[0], frames[1])
            self.assertEqual((tuple(frames[0][:2]), frames[0][7]), (to, create))
            self.ready(users, masks)
            return frames[0]

        self.command(host, 48, struct.pack('<BBII28x', *dest, x, y), bytes([0, 0x14]))
        previous = clear(room, 1)
        current = move(dest, (x, y), 1)
        before = self.progress()
        member.send(42, stale)
        self.barrier(member)
        self.assertEqual(self.progress(), before)
        self.assertTrue(previous.isdisjoint(clear(current, 0)))
        from test_dungeon import Archive, PVF, numbers
        from audit_skycastle_expellers import registry
        archive = Archive.open(PVF)
        source = registry(archive, 'map')[struct.unpack_from('<H', current, 8)[0]]
        gates = numbers(archive.read(source).decode('cp949', 'replace'), 'pathgate pos', 8)
        back = gates[2:4] if dx else gates[4:6]
        again = move(tuple(room[:2]), back, 0)
        self.assertEqual(again[:6], room[:6])
        self.assertEqual(len(again), 8)

    def test_first(self):
        """第一脊椎常规首图。"""
        self.check_party(25, (3801,))

    def test_second(self):
        """第二脊椎两张首图由原布局选择。"""
        self.check_party(26, (4001, 4002))


if __name__ == '__main__':
    unittest.main()
