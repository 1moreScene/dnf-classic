"""在隔离频道验证友方保护对象和正常领主通关，覆盖 29、42、38、127 和 31。"""
from contextlib import closing
import mysql_database
import struct
import unittest

from reference_dungeon_exe import DungeonMachine, loading_data
from test_career_dungeons import script
import test_hellparty_server as channel
import test_party as party
from test_town_presence import position


class ColdBoyChannel(unittest.TestCase):
    """正式登录和选图，每次分配独立数据库和随机端口。"""

    setUp, start = party.PartyTests.setUp, party.PartyTests.start
    stop, tearDown = party.PartyTests.stop, party.PartyTests.tearDown
    peer, player = party.PartyTests.peer, party.PartyTests.player
    command, read = party.PartyTests.command, party.PartyTests.read
    login, notice = channel.HellPartyServer.login, channel.HellPartyServer.notice

    def boss_room(self):
        """从斯顿雪域城镇入口移动至 WDM 6，沿原 DGN 向左清掉第一图再进入领主房。"""
        name = '冰心回归'
        account = self.player(name, False)
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.execute('INSERT INTO character_area SELECT character_id,5,1,474,234,5 FROM characters')
        p = self.login(account)
        for x, y, area, dx, dy in [(474, 330, 0, 1271, 481), (42, 405, 2, 861, 417)]:
            p.send(37, position(x, y))
            self.command(p, 38, struct.pack('<BBHHB', 5, area, dx, dy, 5), bytes(2))
            self.read(p, 24)
        p.send(37, position(26, 410))
        self.command(p, 15)
        self.read(p, 27)
        self.command(p, 16, struct.pack('<HBB', 41, 0, 0))
        self.notice(p, 28, (14,))
        room = self.read(p, 29)
        loading = DungeonMachine().loading(*loading_data(self.root, name), mask=0x5566)
        for col in (1, 0):
            self.assertEqual(tuple(room[:2]), (col, 0))
            map_id, count = struct.unpack_from('<HB', room, 8)
            p.send(40, loading)
            self.notice(p, 30)
            rows = list(struct.iter_unpack('<HBHHBBBB', room[11:11 + 11 * count]))
            if col == 0:
                self.assertIn(map_id, (5802, 5803))
                self.assertEqual(sum(m[3] == 1034 for m in rows), 1)
                return p, loading, rows
            self.assertEqual(map_id, 5801)
            for row in rows:
                p.send(42, struct.pack('<HH25x', row[2], p.actor))
                self.assertEqual(struct.unpack_from('<H', self.notice(p, 38, (37,)))[0], row[2])
            x, y = map(int, script('map', 5801)['pathgate pos'][:2])
            p.send(48, struct.pack('<BBII28x', 0, 0, x + 60, y))
            room = self.notice(p, 29, (37,))

    def test_heart_death(self):
        """同一颗心脏的三条报告只结算一次，不发经验、勋章、掉落和通关。"""
        p, _, rows = self.boss_room()
        heart = next(m[2] for m in rows if m[3] == 1034)
        toy = next(m[2] for m in rows if m[3] == 50080)
        report = struct.pack('<HH16xBHHIHHH4x', heart, 0xffff, 1, 0x211, toy, 100, 1, 1159, 837)
        p.send(42, report)
        self.assertEqual(self.notice(p, 38, (37,)), struct.pack('<H4B', heart, 0, 0, 255, 0))
        for _ in range(2):
            p.send(42, report)
        p.send(42, struct.pack('<HH25x', toy, p.actor))
        self.assertEqual(struct.unpack_from('<H', self.notice(p, 38))[0], toy)

    def test_victory(self):
        """保留友方对象，清空敌对队伍，领主校验成功后不需要心脏死亡通知。"""
        p, loading, rows = self.boss_room()
        for m in sorted(rows, key=lambda r: r[5] == 3):
            if m[3] == 1034:
                continue
            p.send(42, struct.pack('<HH25x', m[2], p.actor))
            self.assertEqual(struct.unpack_from('<H', self.notice(p, 38, (37,)))[0], m[2])
        boss = next(m[2] for m in rows if m[3] == 1030)
        p.send(127, struct.pack('<HH', p.actor, boss) + loading[4:])
        self.assertEqual(self.notice(p, 127, (37,)), struct.pack('<BBH', 1, 1, boss))
        self.notice(p, 31)
