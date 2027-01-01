"""双账号临时 MySQL 和实际 TLS 频道。用 PYTHONPATH=tests 执行本文件。"""
from contextlib import closing
import socket
import struct
import time
import unittest

import mysql_database
import test_characters as characters
import test_party as party
import test_town_presence as town
from reference_dungeon_exe import DungeonMachine, loading_data
from reference_pvf import Archive


class WarRoomSession(unittest.TestCase):
    """共享临时频道、独立玩家连接和持久化核对。"""

    setUp = characters.CharacterTests.setUp
    tearDown = characters.CharacterTests.tearDown
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    peer = characters.CharacterTests.peer
    player = party.PartyTests.player
    select = town.TownPresence.select

    def login(self, name, experience, *, coins=1):
        """建立正式角色，复用项目选角夹具，材料背包值用原版函数计算。"""
        account = self.player(name, enter=False)
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=20 WHERE name=?', (name,))
            db.execute('UPDATE character_progress SET gold=5000,experience=?,revival_coins=? '
                       'WHERE character_id=(SELECT character_id FROM characters WHERE name=?)',
                       (experience, coins, name))
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                       'SELECT character_id,0,73,3033,2 FROM characters WHERE name=?', (name,))
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,durability) '
                       'SELECT character_id,3,9,27000,17 FROM characters WHERE name=?', (name,))
        peer = self.peer(False)
        peer.send(0)
        peer.send(1, bytes(2) + characters.wire_string(account)
                  + characters.wire_string(characters.FIXTURE_PASSWORD))
        self.assertEqual(peer.receive()[2][0], 1)
        peer.roster()
        udp = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.addCleanup(udp.close)
        udp.bind(('127.0.0.1', 0))
        peer.port = udp.getsockname()[1]
        peer.send(2, b'\1' + socket.inet_aton('127.0.0.1') * 2
                  + struct.pack('>H', peer.port) + struct.pack('<II', 740, 0))
        self.assertEqual(peer.receive(), (1, 2, b'\1'))
        self.select(peer, 0)
        peer.sock.settimeout(55)
        peer.pending = []
        self.assertEqual(struct.unpack_from('<H', peer.war_rooms), (3,))
        for i in range(3):
            self.assertEqual(struct.unpack_from('<HBBBBH', peer.war_rooms, 2 + i * 32),
                             (1 + i, 0, 2 + i, 1, 0, 45000 + i))
        return peer

    def packet(self, peer, opcode, kind=0):
        """仅略过对本条命令无关的异步通知，保留先后顺序和重复通知用于最终断言。"""
        for _ in range(128):
            k, op, body = peer.receive_frame()
            if (k, op) == (kind, opcode):
                return body
            self.assertEqual(k, 0, (k, op, opcode, body))
            peer.pending.append((op, body))
        self.fail(f'未收到 {kind}/{opcode}')

    def command(self, peer, opcode, body, expected=b'\1'):
        """从独立 TLS 连接写入命令，并严格检查同号应答。"""
        peer.send(opcode, body)
        self.assertEqual(self.packet(peer, opcode, 1), expected)

    def details(self, body):
        """频道快照从 SKILL_INFO 按槽重建已学技能，按技能号比较全部等级，其他字段逐字节比较。"""
        pos = 13 + struct.unpack_from('<I', body, 9)[0]
        count = body[pos]
        pos += 1
        for _ in range(count):
            avatar = body[pos] < 9
            pos += 23
            if avatar:
                pos += 4 + struct.unpack_from('<I', body, pos)[0]
        end = pos + 1 + 2 * body[pos]
        self.assertEqual(len(body), end + 4)
        return body[:pos + 1], sorted(struct.iter_unpack('BB', body[pos + 1:end])), body[end:]

    def status(self, name):
        """在独立数据库连接上检查持久化，防止只验证内存快照。"""
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            return db.execute('SELECT gold,used_fatigue,level,experience,skill_points,revival_coins '
                              'FROM characters JOIN character_progress USING(character_id) WHERE name=?',
                              (name,)).fetchone()


class WarRoom(WarRoomSession):
    """两个独立账号从建角到战场结算，再验证空房可重新加入。"""

    def test_entrance_battle_result(self):
        """两个独立客户端经历实际 30 秒准备、3 秒锁房、击杀、拾取、死亡、复活和全灭结算。"""
        from test_revival_items import Countdown, countdown_product, command
        goods, price = countdown_product()
        request = command(goods)
        thresholds = Archive.open(characters.ROOT / 'dnf-client/Script.pvf').read('character/exptable.tbl')
        before = int(thresholds.split()[19]) - 1
        names = ('战场甲', '战场乙')
        a, b = players = (self.login(names[0], before), self.login(names[1], before, coins=0))
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            db.execute('UPDATE account_currency SET cera=? WHERE account_id='
                       '(SELECT account_id FROM characters WHERE name=?)', (price * 2, names[1]))
        self.command(a, 93, struct.pack('<H', 2000), bytes([0, 19]))
        room = struct.pack('<H', 1)
        self.command(a, 93, room)
        for p in players:
            self.assertEqual(self.packet(p, 89), room + struct.pack('<BBBH', 1, 0, 1, a.actor))
        self.command(a, 94, bytes([1, 0]), bytes([0, 19]))
        self.command(a, 0x33, bytes([9]), bytes([0, 0x15]))
        start = time.monotonic()
        self.command(b, 101, b'\1')
        for p, other in ((a, b), (b, a)):
            self.assertEqual(self.packet(p, 2), other.identity)
            self.assertEqual(self.details(self.packet(p, 2)), self.details(other.details))
            addresses = self.packet(p, 11)
            self.assertEqual((addresses[0], len(addresses)), (2, 45))
            for i, peer in enumerate(players):
                self.assertEqual(struct.unpack_from('<H', addresses, 1 + i * 22), (peer.actor,))
                self.assertEqual(struct.unpack_from('>H', addresses, 11 + i * 22), (peer.port,))
            self.assertEqual(self.packet(p, 89), room + struct.pack('<BBBH', 1, 1, 2, b.actor))
            self.assertEqual(self.packet(p, 88), struct.pack('<HHB', 1, 1, 1))
            self.assertEqual(self.status(names[0])[:2], (5000, 0))
        for state in (2, 3):
            for p in players:
                self.assertEqual(self.packet(p, 88), struct.pack('<HHB', 1, 1, state))
            self.assertGreaterEqual(time.monotonic() - start, 30 if state == 2 else 33)
        plans = []
        for p, name in zip(players, names):
            self.assertEqual(self.status(name)[:2], (2500, 3))
            self.assertEqual(self.packet(p, 90), b'')
            plans.append(self.packet(p, 91))
        self.assertEqual(*plans)
        limit, count = struct.unpack_from('<BH', plans[0])
        self.assertEqual((limit, len(plans[0])), (9, 3 + 8 * count))
        uid, kind, level, seq, pos, interval = struct.unpack_from('<HBBBBH', plans[0], 3)
        self.assertTrue(kind < 4 and level == 30 and seq < 5 and pos < 40 and interval > 0)
        currency, _ = loading_data(self.root, names[0])
        check = DungeonMachine().inventory(currency, [(9, 27000, 1, 0, 17)], [(73, 3033, 2, None, 0)], 0x5566)
        material = bytes([0, 1]) + struct.pack('<HHIII', 2, 73, 3033, 1, check)
        a.send(41, struct.pack('<BHH', 0, 0xffff, 0x7fff))
        self.command(a, 18, material, bytes([1, 0, 1]) + struct.pack('<HI', 73, 1))
        self.command(a, 18, material, bytes([0, 23, 0]))
        self.command(a, 0x33, bytes([9]), bytes([1, 9]))
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            self.assertEqual(db.execute(
                'SELECT durability FROM character_items JOIN characters USING(character_id) '
                'WHERE name=? AND space=3 AND slot=9', (names[0],)).fetchone(), (16,))
        death = struct.pack('<HH4IBHHHH', uid, a.actor, 0, 0, 0, 0, 0, 100, 100, 0, 0)
        a.send(42, death)
        a.send(42, death)
        drop = self.packet(a, 38)
        self.assertEqual(self.packet(b, 38), drop)
        self.assertEqual(struct.unpack_from('<H', drop), (uid,))
        self.assertGreater(drop[2], 0)
        item, index, gold = struct.unpack_from('<HII', drop, 3)
        self.assertEqual(index, 0)
        for p in players:
            self.assertEqual(self.packet(p, 94), struct.pack('<BH', 0, 1))
        get = struct.pack('<HBB6H', item, 0, 0, 100, 100, 0, 100, 100, 0)
        self.command(a, 46, get)
        self.assertEqual(self.packet(a, 93), struct.pack('<HHI', item, a.actor, gold))
        self.assertEqual(self.packet(b, 93), struct.pack('<HH', item, a.actor))
        self.command(b, 46, get, bytes([0, 21]))
        Countdown.denied(self, b, request)
        self.command(b, 95, b'\0')
        for p in players:
            self.assertEqual(self.packet(p, 95), struct.pack('<BBBHH', 1, 0, 0, 20, a.actor))
        self.command(b, 0x33, bytes([9]), bytes([0, 0x15]))
        # 倒计时买币只允许已阵亡、零余额且整场仍有复活额度的角色使用。购买不直接复活。
        Countdown.buy(self, b, goods, price)
        self.assertEqual(self.status(names[1])[5], 1)
        Countdown.denied(self, b, request)
        target = struct.pack('<H', b.actor)
        self.command(b, 44, target, b'\1' + target)
        for p in players:
            self.assertEqual(self.packet(p, 95), struct.pack('<BBBHH', 1, 1, 1, 0, 65535))
        for i, p in enumerate(players):
            self.command(p, 95, b'\xff')
            for peer in players:
                self.assertEqual(self.packet(peer, 95), struct.pack('<BBBHH', i, 0, 0, 0, 65535))
        for i, (peer, name) in enumerate(zip(players, names)):
            self.assertEqual(self.packet(peer, 88), struct.pack('<HHB', 1, 1, 5))
            self.assertEqual(self.packet(peer, 96), struct.pack('<BBIBI', 2, 0, 21, 1, 0))
            fp, sp, *exp = struct.unpack('<B6I', self.packet(peer, 92))
            actual = self.status(name)
            self.assertEqual(fp, (21, 0)[i])
            self.assertEqual(actual[:4], ((2500 + gold, 2500)[i], 3, (21, 20)[i], before + sum(exp)))
            self.assertEqual(actual[5], (1, 0)[i])
            self.assertEqual(sp > 0, i == 0)
            self.assertFalse([op for op, _ in peer.pending if op in (38, 90, 91, 92, 93, 94, 95, 96)])
        for p in players:
            self.assertEqual(self.packet(p, 89), room + bytes([2, 0, 255, 255, 255, 1, 255, 255, 255]))
            self.assertEqual(self.packet(p, 88), struct.pack('<HHB', 1, 1, 0))
        self.command(a, 93, room)
        self.command(a, 94, bytes([0, 255]))
        self.assertEqual(self.status(names[0])[0], 2500 + gold)


if __name__ == '__main__':
    unittest.main()
