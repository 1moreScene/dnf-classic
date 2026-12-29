"""以临时频道及 MySQL 核对购物券扣减、账号点券和通知顺序。"""
from contextlib import closing
import csv
import mysql_database
import struct
import unittest

import test_booster
import test_dungeon_session
from reference_dungeon_exe import DungeonMachine, loading_data
from test_equipment import right_click
from test_item_hover import OPEN, click
from test_skill_info import press


class CeraVoucher(unittest.TestCase):
    """账户余额来自频道，使用请求只给出库存槽。"""
    for method in ('setUp', 'tearDown', 'start', 'stop', 'peer', 'ui', 'seed', 'enter'):
        locals()[method] = getattr(test_booster.BoosterSession, method)

    def notice(self, peer, slot, balance, item=0xffffffff):
        """通知 14 先刷新来源槽，通知 53 子类 1 再刷新总额。"""
        kind, op, body = peer.receive()
        self.assertEqual((kind, op, struct.unpack_from('<HI', body, 3)), (0, 14, (slot, item)))
        self.assertEqual(peer.receive(), (0, 53, struct.pack('<BI', 1, balance)))

    def test_all(self):
        """逐件使用八种券，拒绝已空的来源格，不改角色金币。"""
        vouchers = [(133, 5000), (134, 10000), (135, 30000), (136, 50000),
                    (190, 2000), (191, 2000), (192, 2000), (740, 2000)]
        with (test_booster.ROOT/'docs/pvf-script/items/account-consumables.tsv').open(encoding='utf8') as stream:
            rows = list(csv.DictReader(stream, delimiter='\t'))
        self.assertEqual([(int(r['编号']), int(r['点券'])) for r in rows if r['状态'] == '开放'], vouchers)
        self.assertEqual(sum(r['状态'] == '待支持' and bool(r['权益编号']) for r in rows), 2)
        self.assertEqual(sum(r['状态']=='账号生效' for r in rows),21)
        peer = self.enter([(41+i, key, 1) for i, (key, _) in enumerate(vouchers)])
        with closing(mysql_database.Session(self.path)) as db:
            balance, = db.execute('SELECT cera FROM account_currency').fetchone()
            gold = db.execute('SELECT gold FROM character_progress').fetchall()
            for slot, (_, amount) in enumerate(vouchers, 41):
                peer.send(32, struct.pack('<H', slot))
                self.assertEqual(peer.receive(), (1, 32, struct.pack('<BHBIH', 1, slot, 255, 0, 0)))
                balance += amount
                self.notice(peer, slot, balance)
                peer.send(32, struct.pack('<H', slot))
                self.assertEqual(peer.receive()[2][0], 0)
            self.assertEqual(db.execute('SELECT cera FROM account_currency').fetchone(), (balance,))
            self.assertEqual(db.execute('SELECT gold FROM character_progress').fetchall(), gold)
            self.assertEqual(db.execute('SELECT count(*) FROM character_items').fetchone(), (0,))

    def test_rollback_and_cap(self):
        """验证上锁、陈旧快照、过期、余额行缺失回滚及参考服二十亿封顶。"""
        peer = self.enter([(3, 740, 2)])
        with closing(mysql_database.Session(self.path)) as db:
            for sql in ('INSERT INTO character_item_locks SELECT character_id,0,3,0 FROM characters',
                        'DELETE FROM character_item_locks; UPDATE character_items SET additional=3',
                        'UPDATE character_items SET additional=2,expires_at=1',
                        'UPDATE character_items SET expires_at=0; DELETE FROM account_currency'):
                with db:
                    for statement in sql.split(';'):
                        db.execute(statement)
                peer.send(32, b'\3\0')
                self.assertEqual(peer.receive(), (1, 32, b'\0\x13'))
            self.assertEqual(db.execute('SELECT additional FROM character_items').fetchone(), (2,))
            db.execute('INSERT INTO account_currency SELECT account_id,1999999999 FROM characters')
            peer.send(32, b'\3\0')
            self.assertEqual(peer.receive()[2][0], 1)
            self.notice(peer, 3, 2000000000, 740)
            self.assertEqual(db.execute('SELECT additional FROM character_items').fetchone(), (1,))

    def test_account(self):
        """城镇 47 校验成功后换同账号的第二名角色，直接从选角应答确认共享余额。"""
        peer = self.enter([(3, 134, 1)])
        currency, _ = loading_data(self.root, '装扮甲')
        check = DungeonMachine().inventory(currency, [], [(3, 134, 1, None, 0)], 0x5566)
        peer.send(47, struct.pack('<HBI', 3, 0, check ^ (1 << 31)))
        self.assertEqual(peer.receive(), (1, 47, b'\0\x13\0'))
        peer.send(47, struct.pack('<HBI', 3, 0, check))
        self.assertEqual(peer.receive(), (1, 47, b'\1\3\0\0'))
        self.notice(peer, 3, 10000)
        peer.send(7)
        self.assertEqual(peer.receive(), (1, 7, b'\1\0'))
        peer.roster()
        self.assertEqual(peer.create('装扮乙')[0], b'\1')
        peer.send(4, b'\1')
        kind, op, body = peer.receive()
        self.assertEqual((kind, op, body[0], struct.unpack_from('<I', body, 5)[0]), (1, 4, 1, 10000))
        peer.read_player_sync()

    def test_dungeon(self):
        """副本加载中与库存校验错误都拒绝，进入首房后仅使用一次。"""
        peer, loading = test_dungeon_session.DungeonSession.loading_peer(self, materials=[(3, 133, 1)])
        currency, _ = loading_data(self.root, '加载校验')
        check = DungeonMachine().inventory(currency, [], [(3, 133, 1, None, 0)], 0x5566)
        body = struct.pack('<HBI', 3, 0, check)
        peer.send(47, body)
        self.assertEqual(peer.receive(), (1, 47, b'\0\x13\0'))
        peer.send(40, loading)
        self.assertEqual(peer.receive(), (0, 30, b''))
        peer.send(47, struct.pack('<HBI', 3, 0, check ^ 1))
        self.assertEqual(peer.receive(), (1, 47, b'\0\x13\0'))
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            db.execute('DELETE FROM account_currency')
            peer.send(47, body)
            self.assertEqual(peer.receive(), (1, 47, b'\0\x13\0'))
            self.assertEqual(db.execute('SELECT additional FROM character_items WHERE item_id=133').fetchone(), (1,))
            db.execute('INSERT INTO account_currency SELECT account_id,0 FROM characters')
        peer.send(47, body)
        self.assertEqual(peer.receive(), (1, 47, b'\1\3\0\0'))
        self.notice(peer, 3, 5000)
        peer.send(47, body)
        self.assertEqual(peer.receive(), (1, 47, b'\0\x13\0'))

    def test_inputs(self):
        """城镇右键与快捷键都同步余额，不能错误触发经验书的提示和进度等待。"""
        self.seed([(0, 41, 133, 1, 0, b'', 0), (0, 3, 740, 1, 0, b'', 0)]).close()
        events = OPEN + [click('inventory:page:1')] + right_click(348, 220)
        events += press('Digit1') + [dict(type='wait_server')]
        report, _ = self.ui(events, 'voucher')
        data = report['game_ui']['data']
        self.assertEqual(data['cera'], 7000)
        self.assertEqual(data['progress']['experience'], 0)
        self.assertFalse({'3', '41'}.intersection(data['inventory']['spaces']['0']))
