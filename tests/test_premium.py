"""三种账号契约的临时频道、真实领取、角色切换、技能与装备结算。"""
from contextlib import closing
import mysql_database
import struct
import unittest

import test_cash_shop
import test_town_presence
from test_skill_quickslot import ENTER
from test_equipment import right_click


class Contracts(unittest.TestCase):
    """只改本用例的临时账号，借用商城的原始 67 请求和独立应答解析。"""
    for method in ('setUp', 'start', 'stop', 'tearDown', 'peer', 'ui', 'seed', 'prepare', 'buy'):
        locals()[method] = getattr(test_cash_shop.CashShop, method)
    select = test_town_presence.TownPresence.select

    def reset(self, p):
        """收齐初始化前后的技能表和属性，确认应答在最后。"""
        p.send(223, bytes([1])+bytes(15))
        frames = []
        while True:
            kind, code, data = p.receive()
            if kind:
                self.assertEqual((kind, code, data), (1, 223, b'\1'))
                break
            frames.append((code, data))
        self.assertCountEqual([code for code, _ in frames], [19, 2, 37, 2])
        return dict(frames)[19]

    def expire(self, db, p, *kinds):
        """重新选角加载缩短后的 MySQL 期限，等待空闲连接自然收到 66 清除通知。"""
        p.send(7)
        self.assertEqual(p.receive(), (1, 7, b'\1\0'))
        with db:
            db.executemany('UPDATE account_premiums SET expires_at=UNIX_TIMESTAMP()+3 WHERE service_id=?', [(i,) for i in kinds])
        self.select(p, 0)


    def test_booster_and_overlap(self):
        """达人学习后再洗点，两种契约同秒失效时恢复原树并按实际花费退款。"""
        p = self.prepare()
        with closing(mysql_database.Session(self.db)) as db:
            with db:
                db.execute('DELETE FROM character_skills WHERE character_id=1')
                db.execute('UPDATE character_progress SET skill_points=100 WHERE character_id=1')
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id) VALUES(1,0,41,7558)')
            self.select(p, 0)
            p.send(223, b'\1')
            self.assertEqual(p.receive(), (1, 223, b'\0\3'))
            p.send(31, b'\5')
            self.assertEqual(p.receive(), (1, 31, bytes([1, 75, 0, 0, 5, 1])))
            p.send(31, b'\5')
            self.assertEqual(p.receive(), (1, 31, b'\0\x12'))
            self.assertEqual(self.buy(p, 100058)[0], (66, struct.pack('<HBI', 2, 27, 3*86400)))
            p.send(31, b'\5')
            self.assertEqual(p.receive(), (1, 31, bytes([1, 50, 0, 0, 5, 2])))
            self.assertEqual(db.execute('SELECT skill_id,skill_level,required_level,sp_cost FROM character_premium_skills').fetchall(), [(5, 2, 3, 25)])
            p.send(170, b')\0')
            self.assertEqual(p.receive(), (1, 170, struct.pack('<BHIH6I', 1, 41, 0, 3, 741, 1, 742, 1, 744, 1)))
            for kind, days in [(22, 2), (27, 5), (33, 10)]:
                k, op, body = p.receive()
                sub, service, duration = struct.unpack('<HBI', body)
                self.assertEqual((k, op, sub, service), (0, 66, 2, kind))
                self.assertLessEqual(abs(duration-days*86400), 5)
            self.assertEqual(p.receive()[:2], (0, 14))
            self.assertFalse(db.execute('SELECT * FROM character_items').fetchall())
            first = self.reset(p)
            self.assertGreater(first[2], 0)
            self.assertEqual(self.reset(p), first)
            self.assertEqual(db.execute('SELECT skill_id,level,slot_index FROM lethe_skills').fetchall(), [(5, 2, 0)])
            self.expire(db, p, 27, 33)
            self.assertEqual(p.receive(), (0, 19, struct.pack('<H5B', 75, 1, 0, 5, 1, 0)))
            for op in [2, 37, 2]:
                self.assertEqual(p.receive()[:2], (0, op))
            self.assertEqual(p.receive(), (0, 194, b'\1'))
            for kind in (27, 33):
                self.assertEqual(p.receive(), (0, 66, struct.pack('<HBI', 2, kind, 0)))
            self.assertEqual(db.execute('SELECT skill_points FROM character_progress WHERE character_id=1').fetchone(), (75,))
            for table in ['character_lethe', 'lethe_skills', 'lethe_costs', 'character_premium_skills']:
                self.assertEqual(db.execute('SELECT count(*) FROM '+table).fetchone(), (0,))
            p.send(223, b'\1')
            self.assertEqual(p.receive(), (1, 223, b'\0\3'))

    def test_renew_and_confirm(self):
        """换角首次洗点才保存快照，续期叠加，固定券不生成为背包物品，也不能重复扣费。"""
        p = self.prepare()
        self.select(p, 0)
        self.buy(p, 100167, error=1)
        self.assertEqual(self.buy(p, 100166)[:2], [(66, struct.pack('<HBI', 2, 33, 86400)), (194, b'\2')])
        with closing(mysql_database.Session(self.db)) as db:
            old, = db.execute('SELECT expires_at FROM account_premiums WHERE service_id=33').fetchone()
            self.reset(p)
            self.assertEqual([op for op, _ in self.buy(p, 100166)], [66, 53])
            self.assertEqual(db.execute('SELECT expires_at FROM account_premiums WHERE service_id=33').fetchone(), (old+86400,))
            p.send(7)
            self.assertEqual(p.receive(), (1, 7, b'\1\0'))
            self.select(p, 1)
            self.assertEqual(db.execute('SELECT character_id FROM character_lethe').fetchall(), [(1,)])
            self.reset(p)
            self.assertEqual(db.execute('SELECT character_id FROM character_lethe ORDER BY 1').fetchall(), [(1,), (2,)])
            self.assertEqual(self.buy(p, 100167)[0], (66, struct.pack('<HBI', 2, 33, 0)))
            self.buy(p, 100167, error=1)
            self.assertEqual(db.execute('SELECT cera FROM account_currency').fetchone(), (34500,))
            self.assertFalse(db.execute('SELECT * FROM character_lethe').fetchall())
            self.assertFalse(db.execute('SELECT * FROM character_items').fetchall())

    def test_gift(self):
        """赠送时暂存附件，收件人提取时才起算契约。"""
        p = self.prepare()
        self.select(p, 0)
        self.buy(p, 100039, '乙方')
        with closing(mysql_database.Session(self.db)) as db:
            self.assertFalse(db.execute('SELECT * FROM account_premiums').fetchall())
            key = struct.pack('<I', db.execute('SELECT id FROM character_mail WHERE character_id=2').fetchone()[0])
        p.send(7)
        self.assertEqual(p.receive(), (1, 7, b'\1\0'))
        self.select(p, 1)
        p.send(98, key)
        self.assertEqual(p.receive(), (0, 66, struct.pack('<HBI', 2, 22, 259200)))
        self.assertEqual(p.receive(), (1, 98, b'\1'+key))
        p.send(98, key)
        self.assertEqual(p.receive(), (1, 98, b'\0\x11'))

    def test_mixed_package(self):
        """称号无处可放时保留 7390 和原期限，腾出一格后再开只能叠加一次。"""
        import test_chat_gm
        p = self.prepare()
        with closing(mysql_database.Session(self.db)) as db:
            with db:
                db.executemany('INSERT INTO character_items(character_id,space,slot,item_id) VALUES(1,0,?,26152)',
                               [(slot,) for slot in range(9, 41)])
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id) VALUES(1,0,41,7390)')
            self.select(p, 0)
            self.send_gm = test_chat_gm.ChatGM.send_gm.__get__(self)
            test_chat_gm.ChatGM.sync(self, p, '//item 700 1')
            query = 'SELECT service_id,expires_at FROM account_premiums'
            before = dict(db.execute(query))
            self.assertEqual(set(before), {22, 27})
            p.send(170, struct.pack('<H', 41))
            self.assertEqual(p.receive(), (1, 170, b'\0\4'))
            self.assertEqual(dict(db.execute(query)), before)
            self.assertEqual(db.execute('SELECT item_id FROM character_items WHERE slot=41').fetchall(), [(7390,)])
            p.send(7)
            self.assertEqual(p.receive(), (1, 7, b'\1\0'))
            with db:
                db.execute('DELETE FROM character_items WHERE slot=11')
            self.select(p, 0)
            p.send(170, struct.pack('<H', 41))
            self.assertEqual(p.receive(), (1, 170, struct.pack('<BHIH6I', 1, 41, 0, 3, 31, 1, 44, 1, 26152, 1)))
            for op in (66, 66, 14):
                self.assertEqual(p.receive()[:2], (0, op))
            self.assertEqual(dict(db.execute(query)), {kind: end + 3*86400 for kind, end in before.items()})
            self.assertEqual(db.execute('SELECT item_id FROM character_items WHERE slot IN (11,41)').fetchall(), [(26152,)])

    def test_monarch_return(self):
        """满包到期先卸下锁定装备，再把原实例和锁放进第一个空格。"""
        p = self.prepare()
        with closing(mysql_database.Session(self.db)) as db:
            with db:
                db.execute('INSERT INTO account_premiums SELECT account_id,22,UNIX_TIMESTAMP()+3 FROM accounts')
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,attribute,durability) VALUES(1,3,9,27044,123,3,23)')
                db.executemany('INSERT INTO character_items(character_id,space,slot,item_id) VALUES(1,0,?,27000)', [(i,) for i in range(9, 41)])
            self.select(p, 0)
            with db:
                db.execute('INSERT INTO character_item_locks VALUES(1,3,9,0)')
            self.assertEqual(p.receive()[:2], (0, 2))
            self.assertEqual(p.receive()[:2], (0, 2))
            self.assertEqual(p.receive(), (0, 66, struct.pack('<HBI', 2, 22, 0)))
            self.assertEqual(db.execute('SELECT item_id,unlock_at FROM character_pending_returns').fetchall(), [(27044, 0)])
            self.assertFalse(db.execute('SELECT * FROM character_items WHERE space=3').fetchall())
            with db:
                db.execute('DELETE FROM character_items WHERE slot=11')
            # 实际物品变更会触发频道重试暂存退回，独立 SQL 提交不会唤醒在线角色。
            from test_chat_gm import ChatGM
            ChatGM().send_gm(p, '//item 1039 1')
            for _ in range(5):
                kind, op, body = p.receive()
                if (kind, op) == (0, 14) and struct.pack('<I', 27044) in body:
                    break
            self.assertEqual(db.execute('SELECT space,slot,additional,attribute,durability FROM character_items WHERE item_id=27044').fetchall(), [(0, 11, 123, 3, 23)])
            self.assertEqual(db.execute('SELECT * FROM character_item_locks').fetchall(), [(1, 0, 11, 0)])
            self.assertFalse(db.execute('SELECT * FROM character_pending_returns').fetchall())

    def test_ui(self):
        """离屏客户端通过选角期限穿戴五级剑、取消再确认洗点，并转到固定券页面。"""
        p = self.prepare()
        p.close()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) VALUES(1,0,9,27044,123,25)')
            db.executemany('INSERT INTO account_premiums SELECT account_id,?,UNIX_TIMESTAMP()+3600 FROM accounts', [(22,), (33,)])
            db.execute('UPDATE character_progress SET skill_points=77 WHERE character_id=1')
        events = ENTER + [dict(type='key', key='I')] + right_click(348, 220)
        events += [dict(type='key', key='I'), dict(type='key', key='K')]
        events += [dict(type='click', control=name) for name in ['skills:reset', 'dialog-cancel', 'skills:reset', 'dialog-ok']]
        events += [dict(type='wait_server'), dict(type='checkpoint', name='reset'),
                   dict(type='click', control='dialog-ok'), dict(type='click', control='skills:confirm'),
                   dict(type='checkpoint', name='shop')]
        frames = self.ui(events, 'contract')[0]['checkpoints']
        self.assertIn('cash:slots', frames['shop']['control_names'])
        self.assertIn('dialog-ok', frames['reset']['control_names'])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT space,slot FROM character_items WHERE item_id=27044').fetchone(), (3, 9))
            self.assertEqual(db.execute('SELECT sp FROM character_lethe').fetchall(), [(77,)])

    def test_confirm_window(self):
        """从 K 窗口定位 195，取消保留账单，确认后只扣一次固定券费用。"""
        from test_skill_quickslot import pointer
        p = self.prepare()
        self.select(p, 0)
        self.buy(p, 100166)
        self.reset(p)
        p.send(7)
        self.assertEqual(p.receive(), (1, 7, b'\1\0'))
        p.close()
        events = ENTER + [dict(type='key', key='K'), dict(type='click', control='skills:confirm'),
                          pointer(102, 268), dict(type='checkpoint', name='shop')]
        for control, mark in [('cash:buy:2', 'bill'), ('cash:confirm', 'ask'), ('dialog-cancel', 'cancel'),
                              ('cash:confirm', 'again'), ('dialog-ok', 'paid')]:
            events.append(dict(type='click', control=control))
            if mark == 'paid':
                events.append(dict(type='wait_server'))
            events.append(dict(type='checkpoint', name=mark))
        frames = self.ui(events, 'fixed')[0]['checkpoints']
        shop = dict(zip(frames['shop']['control_names'], frames['shop']['ui']['states']))
        self.assertIn('技能风格固定券', shop['cash:name:2']['text'])
        for name in ('ask', 'again'):
            self.assertIn('dialog-ok', frames[name]['control_names'])
            self.assertNotIn('cash:confirm', frames[name]['control_names'])
        self.assertIn('cash:confirm', frames['cancel']['control_names'])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT cera FROM account_currency').fetchone(), (37500,))
            self.assertFalse(db.execute('SELECT * FROM character_lethe').fetchall())
            self.assertEqual(db.execute('SELECT expires_at FROM account_premiums WHERE service_id=33').fetchone(), (0,))

    def test_claims(self):
        """逐条验证账号表，自助领取、商城契约礼包及溢出回滚都不产生契约库存。"""
        import csv
        from test_pvf import ROOT
        p = self.prepare()
        self.select(p, 0)
        with (ROOT/'docs/pvf-script/items/account-consumables.tsv').open(encoding='utf8') as stream:
            rows = list(csv.DictReader(stream, delimiter='\t'))
        expected = {}
        with closing(mysql_database.Session(self.db)) as db:
            for row in rows:
                if row['状态'] != '账号生效':
                    continue
                item, service, days = (int(row[k]) for k in ['编号', '权益编号', '天数'])
                p.send(65533, struct.pack('<I', item))
                if service == 33 and 33 not in expected:
                    self.assertEqual(p.receive(), (0, 194, b'\2'))
                self.assertEqual(p.receive(), (1, 65533, b'\1'), item)
                k, op, data = p.receive()
                self.assertEqual((k, op, data[:3]), (0, 66, struct.pack('<HB', 2, service)))
                end, now = db.execute('SELECT expires_at,UNIX_TIMESTAMP() FROM account_premiums WHERE service_id=?', (service,)).fetchone()
                if service in expected:
                    self.assertEqual(end, expected[service] + days*86400, item)
                else:
                    self.assertLessEqual(abs(end-now-days*86400), 2)
                expected[service] = end
            for key, days in [(141, 7), (700, 3), (793, 5), (7522, 3), (7541, 3), (762, 7)]:
                p.send(65533, struct.pack('<I', key))
                self.assertEqual(p.receive()[2][:3], b'\2\0\x16')
                self.assertEqual(p.receive(), (1, 65533, b'\1'))
                self.assertEqual(p.receive()[2][:3], b'\2\0\x1b')
                for kind in (22, 27):
                    expected[kind] += days*86400
                self.assertEqual(dict(db.execute('SELECT service_id,expires_at FROM account_premiums')), expected)
            self.assertFalse(db.execute('SELECT * FROM character_items').fetchall())
            p.send(65533, struct.pack('<IHI', 793, 65535, 65535))
            self.assertEqual(p.receive(), (1, 65533, b'\0'))
            self.assertEqual(dict(db.execute('SELECT service_id,expires_at FROM account_premiums')), expected)

    def test_contract_boxes(self):
        """自助领取纯契约箱直接开出原表中的全部期限，重复领取按数量累加。"""
        p = self.prepare()
        self.select(p, 0)
        with closing(mysql_database.Session(self.db)) as db:
            for item, rewards in [(100000015, {22: 15}), (100000016, {27: 15}),
                                  (100000009, {22: 7}), (100000010, {33: 15}),
                                  (7558, {22: 2, 27: 2, 33: 10})]:
                before = dict(db.execute('SELECT service_id,expires_at FROM account_premiums'))
                now, = db.execute('SELECT UNIX_TIMESTAMP()').fetchone()
                p.send(65533, struct.pack('<IHI', item, 65535, 2))
                notices = []
                while True:
                    kind, code, data = p.receive()
                    if kind:
                        self.assertEqual((code, data), (65533, b'\1'), item)
                        break
                    if code == 66:
                        notices.append(data[2])
                    else:
                        self.assertEqual((code, data), (194, b'\2'))
                self.assertEqual(p.receive()[:2], (0, 66))
                self.assertEqual(notices, list(rewards)[:-1])
                after = dict(db.execute('SELECT service_id,expires_at FROM account_premiums'))
                for service, days in rewards.items():
                    self.assertLessEqual(abs(after[service]-before.get(service, now)-2*days*86400), 2)
            self.assertFalse(db.execute('SELECT * FROM character_items').fetchall())

    def test_claim_and_learn(self):
        """领取新手礼包后可用技能书余额越级学习，活动契约的赠品和续期同时到账。"""
        p = self.prepare()
        with closing(mysql_database.Session(self.db)) as db:
            with db:
                db.execute('DELETE FROM character_skills WHERE character_id=1')
                db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional) VALUES(1,0,?,?,2)',
                               [(41, 1031), (42, 1038)])
            self.select(p, 0)
            for slot, amount in [(41, 5), (42, 20)] * 2:
                p.send(32, struct.pack('<H', slot))
                self.assertEqual(p.receive(), (1, 32, struct.pack('<BHBIH', 1, slot, 0, amount, 0)))
            p.send(31, b'\5')
            self.assertEqual(p.receive(), (1, 31, bytes([1, 25, 0, 0, 5, 1])))
            p.send(31, b'\5')
            self.assertEqual(p.receive(), (1, 31, b'\0\x12'))
            p.send(65533, struct.pack('<I', 7541))
            for pair in [(0, 66), (1, 65533), (0, 66)]:
                self.assertEqual(p.receive()[:2], pair)
            p.send(31, b'\5')
            self.assertEqual(p.receive(), (1, 31, bytes([1, 0, 0, 0, 5, 2])))
            p.send(65533, struct.pack('<I', 49))
            self.assertEqual(p.receive()[:2], (0, 14))
            self.assertEqual(p.receive(), (1, 65533, b'\1'))
            kind, code, body = p.receive()
            self.assertEqual((kind, code, body[:3]), (0, 66, b'\2\0\x1b'))
            self.assertLessEqual(abs(struct.unpack('<I', body[3:])[0]-18*86400), 5)
            self.assertEqual(db.execute('SELECT item_id,additional FROM character_items').fetchall(), [(3, 1)])

    def test_permanent_sp(self):
        """遗忘之前和期间各读一本，重复初始化与恢复原树都只计一次。"""
        p = self.prepare()
        with closing(mysql_database.Session(self.db)) as db:
            with db:
                db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional) VALUES(1,0,?,?,1)',
                               [(41, 1031), (42, 1038)])
            self.select(p, 0)
            for slot, amount in [(41, 5), (42, 20)]:
                p.send(32, struct.pack('<H', slot))
                self.assertEqual(p.receive(), (1, 32, struct.pack('<BHBIH', 1, slot, 0, amount, 0)))
                if slot == 41:
                    self.buy(p, 100166)
                self.assertEqual(self.reset(p)[:2], struct.pack('<H', 5 if slot == 41 else 25))
            self.expire(db, p, 33)
            self.assertEqual(p.receive()[2][:2], struct.pack('<H', 25))
            for code in (2, 37, 2, 194, 66):
                self.assertEqual(p.receive()[:2], (0, code))
            self.assertEqual(db.execute('SELECT skill_points FROM character_progress WHERE character_id=1').fetchone(), (25,))

    def test_offline_level(self):
        """离线到期后按实际授予的整级 SP 补差，保留原技能、槽位和已达标的达人等级。"""
        import test_chat_gm
        p = self.prepare()
        with closing(mysql_database.Session(self.db)) as db:
            with db:
                db.execute('DELETE FROM character_skills WHERE character_id=1')
                db.execute('UPDATE character_progress SET skill_points=100 WHERE character_id=1')
            self.select(p, 0)
            self.buy(p, 100058)
            for level in (1, 2):
                p.send(31, b'\5')
                self.assertEqual(p.receive(), (1, 31, bytes([1, 100-25*level, 0, 0, 5, level])))
            self.buy(p, 100166)
            self.reset(p)
            self.send_gm = test_chat_gm.ChatGM.send_gm.__get__(self)
            test_chat_gm.ChatGM.sync(self, p, '//level 3')
            self.assertEqual(db.execute('SELECT level FROM characters WHERE character_id=1').fetchone(), (3,))
            p.send(7)
            self.assertEqual(p.receive(), (1, 7, b'\1\0'))
            with db:
                db.execute('UPDATE account_premiums SET expires_at=UNIX_TIMESTAMP()-5')
            p.send(4, bytes(1))
            self.assertEqual(p.receive()[:2], (1, 4))
            self.assertEqual(p.read_player_sync()[-1], (19, struct.pack('<H5B', 111, 1, 0, 5, 2, 0)))
            self.assertEqual(p.receive(), (0, 194, b'\1'))
            self.assertEqual(db.execute('SELECT skill_points,sp_awarded_level FROM character_progress WHERE character_id=1').fetchone(), (111, 3))

    def test_banner(self):
        """带着三份契约选角，核对原帧顺序、透明度变化、退出时间和聊天期限。"""
        from test_chatting import lines
        from test_skill_info import checkpoint
        self.seed([]).close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.executemany('INSERT INTO account_premiums SELECT account_id,?,UNIX_TIMESTAMP()+? FROM accounts',
                           [(22, 200000), (27, 8000), (33, 1500)])
        events = ENTER + [checkpoint('start')]
        for delta, name in [(500, 'half'), (500, 'full'), (2200, 'fade'), (800, 'end')]:
            events += [dict(type='tick', milliseconds=delta),
                       dict(type='checkpoint', name=name, screenshot=str(self.root/(name+'.png')))]
        report = self.ui(events, 'select-contract')[0]
        expected = ['premium:22:0', 'premium:22:14', 'premium:22:13', 'premium:27:0',
                    'premium:27:16', 'premium:27:15', 'premium:33:0', 'premium:33:22', 'premium:33:21']
        for name, alpha in [('start', 0), ('half', 127), ('full', 255), ('fade', 51), ('end', None)]:
            frame = report['checkpoints'][name]
            rows = [(key, state['alpha']) for key, state in zip(frame['control_names'], frame['ui']['states'])
                    if key.startswith('premium:')]
            self.assertEqual(rows, [] if alpha is None else [(key, alpha) for key in expected], name)
            if name == 'full':
                positions = [state['position'] for key, state in zip(frame['control_names'], frame['ui']['states'])
                             if key.startswith('premium:')]
                self.assertEqual(positions, [[75, 34], [75, 34], [153, 34], [75, 138], [75, 138],
                                             [99, 138], [75, 242], [78, 242], [78, 242]])
        for text in ['[霸王之契约]的有效时间还剩2天', '[达人之契约]的有效时间还剩2小时']:
            self.assertEqual(lines(report).count(text), 1)
        self.assertTrue(any('[遗忘之契约]的有效时间还剩' in s and '分钟' in s for s in lines(report)))
        self.assertNotEqual((self.root/'full.png').read_bytes(), (self.root/'end.png').read_bytes())

    def test_banner_first_exit(self):
        """契约横幅淡入时出赛丽亚房间，过场不绘制横幅，进街后沿用选角计时。"""
        from test_skill_info import checkpoint
        self.seed([]).close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.executemany('INSERT INTO account_premiums SELECT account_id,?,UNIX_TIMESTAMP()+3600 FROM accounts',
                           [(22,), (27,), (33,)])
        walk_ms = 630
        events = ENTER + [checkpoint('room')] + test_town_presence.walk('Down', walk_ms)
        previous = 0
        # 过场从出门开始，横幅的淡出中点和结束时刻从选角开始。
        for ms, name in [(16, 'picture'), (2099, 'last'), (2100, 'street'),
                         (3500 - walk_ms, 'fade'), (4000 - walk_ms, 'end')]:
            events += [dict(type='tick', milliseconds=ms - previous), checkpoint(name)]
            previous = ms
        frames = self.ui(events, 'contract-first-exit')[0]['checkpoints']
        self.assertIn('town-loading', frames['picture']['control_names'])
        self.assertIn('town-loading', frames['last']['control_names'])
        self.assertNotIn('town-loading', frames['street']['control_names'])
        # A49149 以横幅总时长插值，3500 毫秒时剩余 500 毫秒。
        for name, alpha in [('room', 0), ('picture', None), ('last', None),
                            ('street', 255), ('fade', 255 * 500 // 4000), ('end', None)]:
            frame = frames[name]
            values = [s['alpha'] for key, s in zip(frame['control_names'], frame['ui']['states'])
                      if key.startswith('premium:')]
            self.assertEqual(values, [] if alpha is None else [alpha] * 9, name)

    def test_activate_from_window(self):
        """在领取窗口领取回归礼包，直接越级穿戴，横幅退场后再领一份触发续期。"""
        from test_item_hover import click
        from test_skill_info import checkpoint
        self.seed([(0, 9, 27044, 123, 25, b'', 0)]).close()
        take = [click('claim:take:7522'), click('stack-number:ok'), dict(type='wait_server')]
        events = ENTER + [click('claim:open'), click('claim:tab:1'), click('claim:search'),
                          dict(type='commit', text='回归人员契约礼包')] + take
        events += [dict(type='tick', milliseconds=1100), checkpoint('first'),
                   dict(type='tick', milliseconds=3000), checkpoint('gone')] + take
        events += [click('game-window:claim:close'), dict(type='key', key='I')] + right_click(348, 220)
        events += [dict(type='tick', milliseconds=1100), checkpoint('again')]
        report = self.ui(events, 'renewal')[0]
        for mark, days in [('first', 3), ('gone', 3), ('again', 6)]:
            frame = report['checkpoints'][mark]
            for code in ('22', '27'):
                self.assertEqual('premium:'+code+':0' in frame['control_names'], mark != 'gone')
                self.assertLessEqual(abs(frame['game_ui']['data']['premiums'][code]-days*86400), 10)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT space,slot FROM character_items WHERE item_id=27044').fetchone(), (3, 9))
            self.assertFalse(db.execute('SELECT * FROM character_items WHERE item_id=7522').fetchall())

    def test_named_boxes(self):
        """物品领取窗口按原中文名命中两只英文礼盒，领取后再叠加三契约礼包。"""
        from test_item_hover import click
        from test_skill_info import checkpoint
        self.seed([]).close()
        events = ENTER + [click('claim:open'), click('claim:tab:1')]
        for title, item in [('霸王之契约礼盒', 100000015), ('达人之契约礼盒', 100000016), ('契约礼包（测试用）', 7558)]:
            events += [click('claim:search'), dict(type='key', key='SelectAll'), dict(type='commit', text=title),
                       click(f'claim:take:{item}'), click('stack-number:ok'), dict(type='wait_server'), checkpoint(str(item))]
        events += [click('dialog-ok'), click('game-window:claim:close'), dict(type='tick', milliseconds=1000)]
        report = self.ui(events, 'three-contracts')[0]
        for service, days in [(22, 17), (27, 17), (33, 10)]:
            self.assertLessEqual(abs(report['game_ui']['data']['premiums'][str(service)] - days*86400), 10)
            self.assertIn(f'premium:{service}:0', report['control_names'])
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertFalse(db.execute('SELECT * FROM character_items').fetchall())

    def test_claim_window(self):
        """通过项目自助领取窗口实领 793，不等待不存在的礼包入包通知。"""
        from test_item_hover import click
        self.seed([]).close()
        events = ENTER + [click('claim:open'), click('claim:tab:1'), click('claim:search'),
                          dict(type='commit', text='793'), click('claim:take:793'), click('stack-number:ok'),
                          dict(type='wait_server')]
        data = self.ui(events, 'claim-contract')[0]['game_ui']['data']
        self.assertEqual(data['premiums'], {'22': 432000, '27': 432000})
        self.assertNotIn('41', data['inventory']['spaces']['0'])

    def test_avatar_expiry(self):
        """25 级穿戴 30 级帽子，到期后按原装扮栏和原孔位返还。"""
        p = self.prepare()
        holes = struct.pack('<HIHI', 1, 0, 1, 0).ljust(30, b'\0')
        with closing(mysql_database.Session(self.db)) as db:
            with db:
                db.execute('UPDATE characters SET level=25 WHERE character_id=1')
                db.execute('INSERT INTO account_premiums SELECT account_id,22,UNIX_TIMESTAMP()+3600 FROM accounts')
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id,avatar_sockets) VALUES(1,3,0,39028,?)', (holes,))
            self.select(p, 0)
            kind, code, body = p.receive()
            self.assertEqual((kind, code, body[:9]), (0, 14, struct.pack('<BHHI', 1, 1, 0, 39028)))
            self.assertEqual(db.execute('SELECT space,slot,avatar_sockets FROM character_items').fetchall(), [(1, 0, holes)])
            for op in [2, 2, 66]:
                self.assertEqual(p.receive()[:2], (0, op))


class NativeContracts(unittest.TestCase):
    """运行固定版本的发包和穿戴分支，外部字段读取只提供当前权益。"""

    def test_banner_frames(self):
        """从原始映像的权益分派表和两列帧表核对横幅资源。"""
        from reference_dungeon_exe import DungeonMachine
        m = DungeonMachine()
        for service, glow, text in [(22, 14, 13), (27, 16, 15), (33, 22, 21)]:
            branch = m.cpu.mem_read(0xa4987f + service, 1)[0]
            self.assertEqual(m.read_i(0xa49874 + branch*4), 0xa4977e)
            address = 0xeb9e80 + service*8
            self.assertEqual((m.read_i(address), m.read_i(address+4)), (glow, text))
        # 个人商店、拍卖行有名称提示，但横幅帧表为 -1，走 A4980D 跳过绘制。
        for service, key in [(8, 1951), (29, 13025)]:
            branch = m.cpu.mem_read(0xa4987f + service, 1)[0]
            self.assertEqual(m.read_i(0xa49874 + branch*4), 0xa4980d)
            address = 0xeb9e80 + service*8
            self.assertEqual((m.read_i(address), m.read_i(address+4)), (-1, -1))
            name = m.cpu.mem_read(0x43fda8 + service - 1, 1)[0]
            self.assertEqual(m.read_i(m.read_i(0x43fd5c + name*4)+1), key)

    def test_request_and_parts(self):
        """9A2920 发送当前树，4841F0 保留原跳表、减法和最低一级钳制。"""
        from reference_dungeon_exe import DungeonMachine
        m = DungeonMachine()
        m.parts = []
        m.run(0x9a2920, 0x9a2949)
        self.assertEqual(struct.unpack_from('<H', m.parts[0], 1), (223,))
        self.assertEqual(b''.join(m.parts[1:]), bytes([1]))
        m.write_i(0x108bdd8, m.owner)
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.cpu.mem_write(0x410090, bytes.fromhex('8b8108030000 c20400'))
        for active in (0, 1):
            m.write_i(m.owner+0x308, active)
            for part in range(23):
                for required in (1, 5, 6, 30):
                    expected = max(1, required-5) if active and part < 19 else required
                    self.assertEqual(m.integer(0x4841f0, required, part), expected)
