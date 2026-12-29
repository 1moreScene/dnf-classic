"""通过原版阿法利亚街道、异界门和正式频道验证选图收费。"""
from contextlib import closing
import os
import sqlite3
import struct
import time
import unittest

import test_party as party
import test_hellparty_server as hell
from test_town_presence import position
from reference_dungeon_exe import DungeonMachine, loading_data


class DimensionDungeon(unittest.TestCase):
    """每个用例独立的账号、频道、数据库与入场配置。"""
    for method in ('setUp', 'start', 'stop', 'tearDown', 'peer', 'player', 'invite', 'command',
                   'read', 'update', 'login'):
        locals()[method] = getattr(hell.HellPartyServer, method)

    def database(self):
        """只连接本用例的临时数据库。"""
        return sqlite3.connect(self.root/'characters.sqlite')

    def join(self, name, *, unlocked=False, gm=False, level=60):
        """角色经正式注册建角，仅预置本测试所需的进度和阿法利亚归属。"""
        account = self.player(name, False)
        with closing(self.database()) as db, db:
            db.execute('UPDATE characters SET level=? WHERE name=?', (level, name))
            db.execute('INSERT INTO character_area SELECT character_id,4,0,474,234,5 FROM characters WHERE name=?',
                       (name,))
            db.execute('INSERT INTO dungeon_permissions SELECT character_id,26,1 FROM characters WHERE name=?', (name,))
            if unlocked:
                db.execute('INSERT INTO character_completed_quests SELECT character_id,5155 FROM characters WHERE name=?',
                           (name,))
            if gm:
                db.execute('UPDATE accounts SET gm_enabled=1 WHERE account_name=?', (account,))
        return self.login(account)

    def gate(self, *users):
        """Gate_Alfh → Alfhlyra → D_Alfhlyra3，先还原反向通路整数中心再触发 WDM 13。"""
        for p in users:
            for x, y, area, dx, dy in [(474, 330, 0, 539, 142), (361, 456, 4, 965, 142)]:
                p.send(37, position(x, y))
                self.command(p, 38, struct.pack('<BBHHB', 4, area, dx, dy, 5), bytes(2))
                self.read(p, 24)
            p.send(37, hell.dungeon_gate('map/alfhlyra/d_alfhlyra3.map'))
        self.command(users[0], 15)
        for p in users:
            if len(users) > 1:
                self.read(p, 26)
            self.read(p, 27)

    def enter(self, dungeon, *players):
        """按原 16、28、29、40、30 验证每个席位确实能开始首房。"""
        self.command(players[0][0], 16, struct.pack('<HBB', dungeon, 0, 0))
        frames = []
        for p, name in players:
            frames.append((self.read(p, 28), self.read(p, 29)))
            self.assertEqual(struct.unpack_from('<H', frames[-1][0])[0], dungeon)
            p.send(40, DungeonMachine().loading(*loading_data(self.root, name), mask=0x5566))
        self.assertEqual(len(set(frames)), 1)
        for p, _ in players:
            self.assertEqual(self.read(p, 30), b'')

    def test_solo(self):
        """原服默认放行单人，62 消耗分组一的首次机会。"""
        name = '异界单人'
        p = self.join(name)
        self.gate(p)
        self.enter(62, (p, name))
        with closing(self.database()) as db:
            self.assertEqual(db.execute('SELECT entry_group,used_count FROM character_entry_usage').fetchall(),
                             [(1, 1)])
            self.assertEqual(db.execute('SELECT used_fatigue FROM characters').fetchall(), [(1,)])

    def notice(self, peer, opcode, extra=()):
        """阿法利亚需要已通关 26，通知 5 在首次角色资料之后到达。"""
        return hell.HellPartyServer.notice(self, peer, opcode, (*extra, 5))

    def test_party(self):
        """队长、队员依次耗尽，64 缺任务，63 跨日重置。拒绝不能预扣先通过的队员。"""
        a = self.join('异界队长', unlocked=True)
        b = self.join('异界队员')
        self.invite(a, b)
        self.update([a, b], 0, bytes([0, 4]) + party.seats(0, a, b))
        self.gate(a, b)
        today = (int(time.time()) + 7200) // 86400
        with closing(self.database()) as db:
            with db:
                db.execute('INSERT INTO character_entry_usage SELECT character_id,1,?,3 FROM characters', (today,))
                db.execute('INSERT INTO character_entry_usage SELECT character_id,2,?,3 FROM characters', (today-1,))
            self.command(a, 16, struct.pack('<HBB', 62, 0, 0), bytes([0, 0xac, 0]))
            with db:
                db.execute('DELETE FROM character_entry_usage WHERE entry_group=1 AND character_id='
                           '(SELECT character_id FROM characters WHERE name=?)', ('异界队长',))
            self.command(a, 16, struct.pack('<HBB', 62, 0, 0), bytes([0, 0xac, 1]))
            self.command(a, 16, struct.pack('<HBB', 64, 0, 0), bytes([0, 8]))
            self.assertEqual(db.execute('SELECT COUNT(*) FROM character_entry_usage').fetchone(), (3,))
            self.assertEqual(db.execute('SELECT SUM(used_fatigue) FROM characters').fetchone(), (0,))
            self.enter(63, (a, '异界队长'), (b, '异界队员'))
            self.assertEqual(db.execute('SELECT game_day,used_count FROM character_entry_usage '
                                        'WHERE entry_group=2').fetchall(), [(today, 1)] * 2)
            self.assertEqual(db.execute('SELECT used_fatigue FROM characters').fetchall(), [(1,)] * 2)

    def test_gm_exemption(self):
        """账号原服标记豁免任务和日次数，仍收疲劳。"""
        p = self.join('异界权限', gm=True)
        self.gate(p)
        self.enter(64, (p, '异界权限'))
        with closing(self.database()) as db:
            self.assertEqual(db.execute('SELECT * FROM character_entry_usage').fetchall(), [])
            self.assertEqual(db.execute('SELECT used_fatigue FROM characters').fetchall(), [(1,)])

    def test_require_party_size(self):
        """使用原配置启用人数门槛，单人回复没有席号，次数不足优先。"""
        self.stop()
        (self.root/'dungeon_tickets.ini').write_text('[DungeonTickets]\nRequirePartySize=1\n', encoding='ascii')
        self.start()
        p = self.join('异界人数')
        self.gate(p)
        today = (int(time.time()) + 7200) // 86400
        with closing(self.database()) as db:
            with db:
                db.execute('INSERT INTO character_entry_usage SELECT character_id,1,?,3 FROM characters', (today,))
            self.command(p, 16, struct.pack('<HBB', 62, 0, 0), bytes([0, 0xac, 0]))
            self.command(p, 16, struct.pack('<HBB', 63, 0, 0), bytes([0, 0xaa]))
            self.assertEqual(db.execute('SELECT entry_group,used_count FROM character_entry_usage').fetchall(),
                             [(1, 3)])
            self.assertEqual(db.execute('SELECT used_fatigue FROM characters').fetchall(), [(0,)])

    @unittest.skipUnless(os.environ.get('DNF_TEST_UBUNTU_MYSQL') == '1',
                         '独立 MySQL 8 实测需设置 DNF_TEST_UBUNTU_MYSQL=1')
    def test_mysql(self):
        """独占临时 MySQL 验证旧 SQLite 迁入、同版本补表、正式进图和重启保留标记。"""
        import json
        import subprocess
        from unittest.mock import patch
        from test_ubuntu_install import isolated_mysql, mysql_local
        import migrate_mysql
        from test_characters import ROOT, SERVER
        account = self.player('异界迁移', False)
        self.stop()
        with closing(self.database()) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.execute('INSERT INTO character_area SELECT character_id,4,0,474,234,5 FROM characters')
            db.execute('INSERT INTO dungeon_permissions SELECT character_id,26,1 FROM characters')
            db.execute('DROP TABLE character_entry_usage')
            db.execute('ALTER TABLE accounts DROP COLUMN gm_enabled')
        with isolated_mysql(self.root) as admin, patch.object(migrate_mysql, 'ROOT', self.root):
            name = 'dimension'
            config = self.root/'server.json'
            config.write_text(json.dumps(json.loads(admin.read_text()) | {'database': name}))
            migrate_mysql.migrate(admin, name, self.root/'characters.sqlite')
            with mysql_local.connect(config) as db, db.cursor() as cur:
                cur.execute('SELECT DISTINCT gm_enabled FROM accounts')
                self.assertEqual(cur.fetchall(), ((0,),))
                cur.execute('DROP TABLE character_entry_usage')
                cur.execute('ALTER TABLE accounts DROP COLUMN gm_enabled')
            migrate_mysql.ensure_dimension_schema(admin, config)
            with mysql_local.connect(config) as db, db.cursor() as cur:
                cur.execute('SELECT DISTINCT gm_enabled FROM accounts')
                self.assertEqual(cur.fetchall(), ((0,),))
                cur.execute('INSERT INTO character_entry_usage SELECT character_id,1,'
                            '(UNIX_TIMESTAMP()+7200) DIV 86400,2 FROM characters')
                db.commit()
            try:
                self.process = subprocess.Popen([str(SERVER), '--listen', '127.0.0.1:0', '--database', str(config)],
                                                cwd=ROOT, stdout=subprocess.PIPE, text=True, encoding='utf8')
                host, port = json.loads(self.process.stdout.readline())['listening'].rsplit(':', 1)
                self.address = host, int(port)
                p = self.login(account)
                self.gate(p)
                self.command(p, 16, struct.pack('<HBB', 62, 0, 0))
                self.read(p, 28)
                self.read(p, 29)
            finally:
                self.stop()
            with mysql_local.connect(config) as db, db.cursor() as cur:
                cur.execute('SELECT used_count FROM character_entry_usage')
                self.assertEqual(cur.fetchall(), ((3,),))
                cur.execute('UPDATE accounts SET gm_enabled=1 WHERE account_name=%s', (account,))
                db.commit()
            migrate_mysql.ensure_dimension_schema(admin, config)
            with mysql_local.connect(config) as db, db.cursor() as cur:
                cur.execute('SELECT gm_enabled FROM accounts WHERE account_name=%s', (account,))
                self.assertEqual(cur.fetchall(), ((1,),))


if __name__ == '__main__':
    unittest.main()
