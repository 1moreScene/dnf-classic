"""临时频道按真实选角顺序核对每日物品、通知和独立角色存档。"""
from contextlib import closing
import struct
import time
import unittest

import mysql_database
import test_characters as characters
import test_town_presence as town


class DailyItems(unittest.TestCase):
    """使用空白每日领取记录，保留角色自带的等级与物品。"""
    daily_items_claimed = False
    start, stop = characters.CharacterTests.start, characters.CharacterTests.stop
    peer = characters.CharacterTests.peer

    def setUp(self):
        """每例独占 MySQL、频道、账号和登录连接，只在退出选角后调整测试存档。"""
        characters.CharacterTests.setUp(self)
        self.addCleanup(characters.CharacterTests.tearDown, self)
        self.db = self.enterContext(closing(mysql_database.Session(self.root / 'characters.json')))
        self.player = self.peer()
        self.player.roster()
        self.assertEqual(self.player.create('每日甲')[0], b'\1')
        self.today = (int(time.time()) + 7200) // 86400

    def items(self, body):
        """按主背包每行 21 字节读取格号、物品和数量，去掉三格货币。"""
        rows = list(struct.iter_unpack('<HII11x', body[3:]))
        self.assertEqual(struct.unpack_from('<BH', body), (0, len(rows)))
        return [(slot, key, amount) for slot, key, amount in rows if slot >= 3]

    def select(self, index=0, *, before=(), updates=()):
        """核对初始 13 与后续 14 的区别，以返回选角应答确认没有重复通知。"""
        p = self.player
        p.send(4, bytes([index]))
        kind, op, body = p.receive()
        self.assertEqual((kind, op, body[0]), (1, 4, 1))
        self.assertEqual(self.items(p.read_player_sync()[0][1]), list(before))
        p.send(7)
        reply = p.receive()
        if reply[:2] == (0, 21):
            reply = p.receive()
        if updates:
            self.assertEqual(reply[:2], (0, 14))
            self.assertEqual(self.items(reply[2]), list(updates))
            reply = p.receive()
        self.assertEqual(reply, (1, 7, b'\1\0'))
        expected = {row[0]: row for row in (*before, *updates)}
        rows = self.db.execute(
            'SELECT slot,item_id,additional FROM character_items JOIN characters USING(character_id) '
            'WHERE slot_index=? AND space=0 ORDER BY slot', (index,)).fetchall()
        self.assertEqual(rows, sorted(expected.values()))

    def days(self):
        """按同一账号中的角色槽返回各自邀请函的登记日。"""
        return self.db.execute(
            'SELECT slot_index,refresh_day FROM character_daily_items JOIN characters USING(character_id) '
            'WHERE item_id=4183 ORDER BY slot_index').fetchall()

    def test_reselect_and_switch(self):
        """新角色按角色领五张，当天用完再选或切换同账号其他角色都不重发。"""
        self.assertEqual(self.player.create('每日乙')[0], b'\1')
        self.assertEqual(self.days(), [])
        self.select(updates=[(105, 4183, 5)])
        self.assertEqual(self.days(), [(0, self.today)])
        self.db.execute('DELETE FROM character_items WHERE item_id=4183')
        self.select()
        self.select(1, updates=[(105, 4183, 5)])
        self.assertEqual(self.days(), [(0, self.today), (1, self.today)])
        self.select()

    def test_refill(self):
        """隔日补原有堆栈的差额。错过多个游戏日不累加，已有的超额票不删减。"""
        self.db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                        'SELECT character_id,0,110,4183,1000 FROM characters')
        self.select(before=[(110, 4183, 1000)])
        self.assertEqual(self.days(), [(0, self.today)])
        self.db.execute('UPDATE character_items SET additional=2 WHERE item_id=4183')
        self.select(before=[(110, 4183, 2)])
        for elapsed in (1, 7):
            with self.subTest(elapsed=elapsed):
                self.db.execute('UPDATE character_daily_items SET refresh_day=refresh_day-?', (elapsed,))
                self.db.execute('UPDATE character_items SET additional=2 WHERE item_id=4183')
                self.select(before=[(110, 4183, 2)], updates=[(110, 4183, 5)])
                self.assertEqual(self.days(), [(0, self.today)])

    def test_expired_stack(self):
        """先回收昨日过期的邀请函，已过期的数量不能抵扣今日配额。"""
        self.db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,expires_at) '
                        'SELECT character_id,0,105,4183,7,UNIX_TIMESTAMP()-1 FROM characters')
        self.select(updates=[(105, 4183, 5)])
        self.assertEqual(self.days(), [(0, self.today)])

    def test_already_full(self):
        """昨日恰好留五张时仅登记今日份，当天再消耗一张也不能重新补足。"""
        self.db.execute('INSERT INTO character_daily_items(character_id,item_id,refresh_day) '
                        'SELECT character_id,4183,? FROM characters', (self.today - 1,))
        self.db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                        'SELECT character_id,0,105,4183,5 FROM characters')
        self.select(before=[(105, 4183, 5)])
        self.assertEqual(self.days(), [(0, self.today)])
        self.db.execute('UPDATE character_items SET additional=additional-1 WHERE item_id=4183')
        self.select(before=[(105, 4183, 4)])

    def test_split_stacks(self):
        """合计任务栏的所有邀请函，只给第一叠补差，仓库原件保持不变。"""
        self.db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                            'SELECT character_id,?,?,4183,? FROM characters',
                            [(0, 105, 2), (0, 107, 1), (2, 0, 9)])
        self.select(before=[(105, 4183, 2), (107, 4183, 1)], updates=[(105, 4183, 4)])
        self.assertEqual(self.db.execute('SELECT item_id,additional FROM character_items WHERE space=2').fetchall(),
                         [(4183, 9)])
        self.assertEqual(self.days(), [(0, self.today)])

    def test_upgrade_and_restart(self):
        """已有两塔成绩表的旧库单独补齐领取记录，再次升级和重启均保留当日进度。"""
        import migrate_mysql
        import mysql_local

        config = self.root / 'characters.json'
        mysql_database.ddl(config, 'DROP TABLE character_daily_items')
        migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, config)
        self.select(updates=[(105, 4183, 5)])
        self.player.close()
        self.stop()
        self.db.execute('UPDATE character_items SET additional=4 WHERE item_id=4183')
        migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, config)
        self.start()
        self.player = self.peer()
        self.player.roster()
        self.select(before=[(105, 4183, 4)])
        self.assertEqual(self.days(), [(0, self.today)])

    def test_full_page(self):
        """任务栏满时不标记领取，在线等其他门票到期后先收删除、再收补票通知。"""
        full = [(slot, 4151, 1) for slot in range(105, 137)]
        self.db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                            'SELECT character_id,0,?,?,? FROM characters', full)
        self.select(before=full)
        self.assertEqual(self.days(), [])
        self.db.execute('UPDATE character_items SET expires_at=UNIX_TIMESTAMP()+3 WHERE space=0 AND slot=136')
        p = self.player
        p.sock.settimeout(15)
        town.TownPresence.select(self, p, 0)
        self.assertEqual(self.days(), [])
        for row in [(136, 0xffffffff, 0), (136, 4183, 5)]:
            kind, op, body = p.receive()
            self.assertEqual((kind, op), (0, 14))
            self.assertEqual(self.items(body), [row])
        self.assertEqual(self.days(), [(0, self.today)])
        p.send(7)
        self.assertEqual(p.receive(), (1, 7, b'\1\0'))
        self.select(before=[*full[:-1], (136, 4183, 5)])
