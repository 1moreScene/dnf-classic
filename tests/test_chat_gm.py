"""在隔离的本机频道验证聊天 GM，不使用玩家数据库。"""
from contextlib import closing
import sqlite3
import struct
import time
import unittest

import test_chat_input as chat
from test_chat_input import ENTER, key, text, wait_echo, lines


class ChatGM(unittest.TestCase):
    """共享聊天回放使用的真实频道与临时数据库。"""
    for method in ('start', 'stop', 'setUp', 'tearDown', 'peer', 'ui', 'create',
                   'player', 'select', 'command', 'read', 'invite', 'update', 'gate', 'loading'):
        locals()[method] = getattr(chat.ChatInput, method)

    def query(self, sql):
        """通过独立连接校验已提交结果。"""
        with closing(sqlite3.connect(self.root / 'characters.sqlite')) as db:
            return db.execute(sql).fetchone()

    def send_gm(self, peer, *messages):
        """故意伪造发言者 UID，命令只能作用于连接本人。"""
        for message in messages:
            peer.send(17, struct.pack('<BHI', 3, 65535, 0) + chat.characters.wire_string(message))

    def sync(self, peer, *messages):
        """以普通发言作为保序屏障，拒绝泄漏命令正文的 CHAT。"""
        self.send_gm(peer, *messages)
        time.sleep(.13)
        marker = '确认' + str(time.monotonic_ns())
        self.send_gm(peer, marker)
        expected = struct.pack('<BH', 3, peer.actor) + chat.characters.wire_string(marker)
        frames = []
        for _ in range(256):
            k, op, body = peer.receive()
            if (k, op) == (0, 12) and body == expected:
                return frames
            if (k, op) == (0, 12):
                if body[:3] != bytes(3):
                    self.assertTrue(body[7:].startswith('确认'.encode('gbk')),body)
            frames.append((k, op, body))
        self.fail('未收到普通发言')

    def test_chat_entry(self):
        """中文输入框提交后立即普通发言，命令本身没有气泡和历史。"""
        self.create()
        events = ENTER + [key(), text('//level 10'), key(), key(), text('//gold 4321'), key(),
                          key(), text('收到'), key(), wait_echo('收到')]
        report, _ = self.ui(events, 'chat-gm')
        self.assertFalse(any('//gold' in s or '//level' in s for s in lines(report)))
        self.assertEqual(self.query('SELECT level FROM characters'), (10,))
        self.assertGreaterEqual(self.query('SELECT gold FROM character_progress')[0], 4321)

    def test_local_dungeon(self):
        """用正式输入在单人地图锁分、清怪和脱困，检查角色与战斗快照。"""
        from test_dungeon_session import gate_events
        self.create()
        events = gate_events() + [
            dict(type='click', control='worldmap-start'), dict(type='wait_server'),
            dict(type='pointer_leave'), dict(type='tick', milliseconds=1000),
            dict(type='wait_server'), dict(type='tick', milliseconds=2400),
            chat.checkpoint('start')]
        for command in ('//style 35','//technic','//kill monster'):
            events.extend([key(),text(command),key()])
        events += [key(),text('同步'),key(),wait_echo('同步')]
        events += chat.town.walk('Right',300) + [dict(type='tick', milliseconds=300),chat.checkpoint('walk')]
        for command in ('//角色卡住','//装备卡住','//itemeffecttest','//itemeffecttest'):
            events.extend([key(),text(command),key()])
        report,_=self.ui(events,'gm-dungeon')
        room=report['dungeon']
        self.assertEqual((room['live_score']['style'],room['live_score']['technic']),(35,70))
        self.assertTrue(all(m['confirmed'] for m in room['battle']['monsters'] if m['hostile']))
        start=report['checkpoints']['start']['dungeon']['position']
        self.assertNotEqual(report['checkpoints']['walk']['dungeon']['position'],start)
        self.assertEqual(room['position'],start)

    def test_client_move_quest(self):
        """异步区域切换和任务交付不能丢失后续输入。"""
        self.create()
        events=ENTER + [key(),text('//move 1 0'),key(),key(),text('传送'),key(),wait_echo('传送'),
                        dict(type='tick',milliseconds=chat.town.STREET_WAIT),key(),text('//quest 101'),key(),
                        key(),text('交付'),key(),wait_echo('交付')]
        report,_=self.ui(events,'gm-move')
        self.assertEqual(report['town']['entry']['area'],0)
        self.assertEqual(self.query('SELECT quest_id FROM character_completed_quests WHERE quest_id=101'),(101,))

    def test_guild_expert_kick(self):
        """角色与公会使用不同主键，踢出只作用于同频道另一名角色。"""
        a,b=self.player('公会甲'),self.player('公会乙')
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db, db:
            db.execute("INSERT INTO guilds VALUES(99,'试验','guildtest')")
            db.execute("INSERT INTO guild_state(guild_id,master) SELECT 99,character_id FROM characters WHERE name='公会甲'")
            db.execute("INSERT INTO guild_members SELECT character_id,99,0 FROM characters WHERE name='公会甲'")
            db.execute("INSERT INTO character_expert_jobs SELECT character_id,3,0 FROM characters WHERE name='公会甲'")
        self.sync(a,'//guild level up','//expert exp 12')
        self.assertEqual(self.query('SELECT level,skill_points FROM guild_state'),(1,1))
        self.assertEqual(self.query('SELECT experience FROM character_expert_jobs'),(12,))
        self.sync(a,'//guild level down','//踢出 公会乙')
        self.assertEqual(self.query('SELECT level,skill_points FROM guild_state'),(0,0))
        with self.assertRaises((EOFError, ConnectionError)):
            for _ in range(8):
                self.assertIn(b.receive()[:2], ((0,2),(0,3)))

    def test_level_and_money(self):
        """反复升降不重复给 SP，非法命令不改余额，其他账号独立。"""
        a, b = self.player('命令甲'), self.player('命令乙')
        progress = ' FROM characters JOIN character_progress USING(character_id) WHERE name="命令甲"'
        money = 'SELECT gold,revival_coins,win_points' + progress
        old = self.query(money)
        cera = 'SELECT cera FROM account_currency JOIN characters USING(account_id) WHERE name="命令甲"'
        before = self.query(cera)[0]
        self.sync(a, '//level 30', '//gold 17', '/gm coin 9', '!gm pvp 3', '//cera 123', '//pvprank 10')
        stats = 'SELECT level,skill_points,sp_awarded_level,experience,pvp_grade' + progress
        raised = self.query(stats)
        self.assertEqual(raised[0::2], (30, 30, 10))
        self.assertGreater(raised[1], 0)
        self.assertEqual(self.query(money), tuple(v+n for v, n in zip(old, (17, 9, 3))))
        self.assertEqual(self.query(cera), (before+123,))
        self.sync(a, '//level down', '//up', '//level 61', '//gold -1', '//gold 1 2', '//unknown')
        self.assertEqual(self.query(stats), raised)
        self.assertEqual(self.query(money)[0], old[0]+17)
        self.assertEqual(self.query('SELECT level FROM characters WHERE name="命令乙"'), (1,))
        self.sync(b, '//up')
        self.assertEqual(self.query('SELECT level FROM characters WHERE name="命令乙"'), (2,))

    def test_inventory_and_career(self):
        """测试角色重建、库存和黑钻上限。"""
        p = self.player('试穿')
        self.sync(p, '//level 60', '//career 1 1', '//avatar 39000 0 7', '//item 3037 5', '//premium blackdiamond 1', '//pl 30')
        self.assertEqual(self.query('SELECT grow_type,max_fatigue,used_fatigue FROM characters'), (17,188,158))
        self.assertEqual(self.query('SELECT space,expires_at>unixepoch() FROM character_items WHERE item_id=39000'), (1,1))
        self.assertEqual(self.query('SELECT additional FROM character_items WHERE item_id=3037'), (5,))
        self.sync(p,'//reset','//skill 5 99','//fatigue')
        self.assertEqual(self.query('SELECT grow_type,used_fatigue FROM characters'), (17,0))
        self.assertGreater(self.query('SELECT level FROM character_skills WHERE skill_id=5')[0],1)
        self.sync(p,'//career 0 1')
        self.assertEqual(self.query('SELECT grow_type FROM characters'), (17,))

    def test_title_pet_and_move(self):
        """全空间去重，已装备宠物升级后仍使用原实例。"""
        p=self.player('宠物')
        with closing(sqlite3.connect(self.root / 'characters.sqlite')) as db, db:
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id) SELECT character_id,3,19,63003 FROM characters')
        frames=self.sync(p,'//hirokun','//hirokun','//creature exp 1','//creature fill 50','//move area 1 0')
        self.assertEqual(self.query('SELECT count(*),min(sealed) FROM character_items WHERE item_id=26058'),(1,0))
        self.assertEqual(self.query('SELECT stomach,experience FROM character_creatures'),(50,1))
        self.assertTrue(any(k==0 and op==24 for k,op,_ in frames))
        self.sync(p,'//creature evo')
        self.assertEqual(self.query('SELECT item_key,level,experience FROM character_creatures'),(63003,50,3294))

    def test_upgrade(self):
        """错误槽不消耗强制失败，真正提交时扣料，效果仅用一次。"""
        p=self.player('强化',False)
        with closing(sqlite3.connect(self.root / 'characters.sqlite')) as db, db:
            db.execute('UPDATE character_progress SET gold=900000')
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) SELECT character_id,0,?,?,?,? FROM characters',[(11,27106,728,35),(73,3171,3,0)])
        peer=self.peer(False)
        body=bytes(2)+chat.characters.wire_string(p)+chat.characters.wire_string(chat.characters.FIXTURE_PASSWORD)
        peer.send(0)
        peer.send(1,body)
        self.assertEqual(peer.receive()[2][0],1)
        peer.roster()
        self.select(peer,0)
        self.send_gm(peer,'//upgrade fail')
        for slot in (10,11,11):
            peer.send(83,struct.pack('<BHIH',0,slot,27106,73))
            result=self.read(peer,83,1)
            self.assertEqual(result[0],int(slot==11))
            if slot==11:
                self.read(peer,14)
        self.assertEqual(self.query('SELECT attribute & 31 FROM character_items WHERE slot=11 AND space=0'),(1,))
        self.assertEqual(self.query('SELECT additional FROM character_items WHERE slot=73 AND space=0'),(1,))

    def test_material_expiration_and_split(self):
        """聊天发放拒绝过期材料，超过堆叠上限的余量进入下一格。"""
        peer = self.player('材料发放')
        self.sync(peer, '//item 7441 1', '//item 7454 99', '//item 7454 3')
        with closing(sqlite3.connect(self.root / 'characters.sqlite')) as db:
            rows = db.execute('SELECT slot,item_id,additional FROM character_items ORDER BY slot')
            self.assertEqual(rows.fetchall(), [(73, 7454, 100), (74, 7454, 2)])

    def test_materials(self):
        """任务 407 补齐 3183，重复准备不能重复发放，普通交付仍然需要消耗。"""
        peer = self.player('收集')
        with closing(sqlite3.connect(self.root / 'characters.sqlite')) as db, db:
            db.execute('INSERT INTO character_quests SELECT character_id,407,1 FROM characters')
        self.sync(peer,'//mscp','//mscp')
        self.assertEqual(self.query('SELECT sum(additional) FROM character_items WHERE item_id=3183'),(10,))
        peer.send(36,struct.pack('<HHH',407,0,1))
        self.assertEqual(self.read(peer,36,1)[0],1)
        self.assertEqual(self.query('SELECT count(*) FROM character_items WHERE item_id=3183'),(0,))

    def test_quest(self):
        """活动任务归零，强制交付未经接取的任务也只发一次奖励。"""
        p = self.player('交付')
        with closing(sqlite3.connect(self.root / 'characters.sqlite')) as db, db:
            db.execute('INSERT INTO character_quests(character_id,quest_id,progress) SELECT character_id,103,9 FROM characters')
        frames = self.sync(p,'//mscp','//quest 101','//questclear 101')
        self.assertEqual(self.query('SELECT progress FROM character_quests WHERE quest_id=103'),(0,))
        self.assertEqual(self.query('SELECT count(*) FROM character_completed_quests WHERE quest_id=101'),(1,))
        self.assertEqual([op for k,op,_ in frames if k==1],[35,33,36])

    def test_dungeon(self):
        """组队加载完成后比较双方实际收到的怪物死亡通知，重复清场不得重复结算。"""
        (a,b),bodies = self.loading(2)
        for peer,body in zip((a,b),bodies):
            peer.send(40,body)
        for peer in (a,b):
            self.assertEqual(self.read(peer,30),b'')
        balance=self.query('SELECT sum(revival_coins) FROM character_progress')
        a.send(43,bytes(4))
        for peer in (a,b):
            self.assertEqual(self.read(peer,32),struct.pack('<HB',a.actor,0))
        self.send_gm(a,'//revive')
        for peer in (a,b):
            self.assertEqual(self.read(peer,32),struct.pack('<HB',a.actor,1))
        self.assertEqual(self.query('SELECT sum(revival_coins) FROM character_progress'),balance)
        self.send_gm(a,'//style 41','//tech')
        self.assertIn(b'style: 41',self.read(a,12))
        self.assertIn(b'tech: 70',self.read(a,12))
        self.send_gm(a,'//killall')
        time.sleep(.3)
        first=self.sync(a)
        second=self.sync(b)
        deaths=lambda frames:[body for k,op,body in frames if (k,op)==(0,38)]
        self.assertTrue(deaths(first),[(k,op) for k,op,_ in first])
        self.assertEqual(deaths(first),deaths(second))
        self.assertFalse(deaths(self.sync(a,'//allkill')))
