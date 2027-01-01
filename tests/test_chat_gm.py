"""在隔离的本机频道验证聊天 GM，不使用玩家数据库。"""
from contextlib import closing
import mysql_database
import struct
import time
import unittest

import test_chat_input as chat
from test_chat_input import ENTER, key, text, wait_echo, lines

CLEARED = 'Current room monsters cleared.'
RECEIPT = (0, 12, bytes(3) + chat.characters.wire_string(CLEARED))


class ChatGM(unittest.TestCase):
    """共享聊天回放使用的真实频道与临时数据库。"""
    for method in ('start', 'stop', 'setUp', 'tearDown', 'peer', 'ui', 'create',
                   'player', 'select', 'command', 'read', 'invite', 'update', 'gate', 'loading'):
        locals()[method] = getattr(chat.ChatInput, method)

    def query(self, sql):
        """通过独立连接校验已提交结果。"""
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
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

    def test_all_jobs(self):
        """同一账号逐槽选取六个职业，用实际聊天框升级、发金币，再到洛兰清房。"""
        from test_dungeon_session import gate_events
        peer = self.peer()
        peer.roster()
        names = ['清房' + suffix for suffix in '甲乙丙丁戊己']
        for job, name in enumerate(names):
            self.assertEqual(peer.create(name, job)[0], b'\1')
        peer.close()
        for job, name in enumerate(names):
            with self.subTest(job=job):
                if job == 3:
                    # 与选角回归相同，分批登录以避开测试账号短时登录配额。
                    self.stop()
                    self.start()
                events = gate_events()
                events[1:2] = [dict(type='click', control=f'character-{job}'),
                               dict(type='click', control='enter-game')]
                events[4:4] = [key(), text('//level 10'), key(), key(), text('//gold 4321'), key(),
                               key(), text('出发'), key(), dict(type='wait_status', chat_last=name+' : 出发', chat_ready=True)]
                events += [dict(type='click', control='worldmap-start'), dict(type='wait_server'),
                           dict(type='pointer_leave'), dict(type='tick', milliseconds=1000),
                           dict(type='wait_server'), dict(type='tick', milliseconds=2400),
                           key(), text('//killall'), key(), key(), text('完成'), key(),
                           dict(type='wait_status', chat_last=name+' : 完成', chat_ready=True)]
                report, _ = self.ui(events, f'gm-job-{job}')
                self.assertEqual(report['flow']['selected'], job)
                self.assertEqual(self.query('SELECT job,level,gold FROM characters JOIN character_progress '
                                            f'USING(character_id) WHERE slot_index={job}'), (job, 10, 4321))
                battle = report['dungeon']['battle']
                enemies = [m for m in battle['monsters'] if m['hostile']]
                self.assertTrue(enemies and all(m['confirmed'] for m in enemies))
                self.assertTrue(battle['open'])
                self.assertFalse(any(CLEARED in line for line in lines(report)))

    def test_boss_waiting_for_check(self):
        """逐房清理洛兰。领主已发 38 但尚未检查时，GM 只补 127，不二次发掉落。"""
        from test_dungeon_session import DungeonSession
        peer, values = DungeonSession.loading_peer(self)
        peer.actor = self.dungeon_actor
        _, rows, pos, boss = self.first_room
        steps = ([(0, 0)] if pos[0] else []) + [(0, 1), (0, 2)] + ([boss] if boss[0] else [])
        for dest in [*steps, None]:
            peer.send(40, values)
            self.assertEqual(peer.receive(), (0, 30, b''))
            if dest is None:
                uid, = [m[2] for m in rows if m[5] == 3]
                peer.send(42, struct.pack('<HH25x', uid, peer.actor))
                self.assertEqual(struct.unpack_from('<H', self.read(peer, 38))[0], uid)
                rows = [m for m in rows if m[2] != uid]
            frames = self.sync(peer, '//killall')
            deaths = [struct.unpack_from('<H', b)[0] for k, op, b in frames if (k, op) == (0, 38)]
            self.assertCountEqual(deaths, [m[2] for m in rows if not m[6]])
            self.assertEqual(frames.count(RECEIPT), 1)
            if dest is None:
                self.assertEqual([op for k, op, _ in frames if op in (127, 31)], [127, 31])
                break
            # 洛兰 4 的左门、3 和 8 的下门，以及 11 的右门。
            xy = (48, 233) if dest[0] < pos[0] else (1300, 216) if dest[0] > pos[0] else (560, 348)
            peer.send(48, struct.pack('<BBII28x', *dest, *xy))
            body = self.read(peer, 29)
            self.assertEqual(tuple(body[:2]), dest)
            rows = list(struct.iter_unpack('<HBHHBBBB', body[11:11+11*body[10]]))
            pos = dest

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
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute("INSERT INTO guilds(guild_id,name) VALUES(99,'试验')")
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
        self.assertEqual(self.query('SELECT space,expires_at>UNIX_TIMESTAMP() FROM character_items WHERE item_id=39000'), (1,1))
        self.assertEqual(self.query('SELECT additional FROM character_items WHERE item_id=3037'), (5,))
        self.sync(p,'//reset','//skill 5 99','//fatigue')
        self.assertEqual(self.query('SELECT grow_type,used_fatigue FROM characters'), (17,0))
        self.assertGreater(self.query('SELECT level FROM character_skills WHERE skill_id=5')[0],1)
        self.sync(p,'//career 0 1')
        self.assertEqual(self.query('SELECT grow_type FROM characters'), (17,))

    def test_title_pet_and_move(self):
        """全空间去重，已装备宠物升级后仍使用原实例。"""
        p=self.player('宠物')
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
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
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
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
        """聊天发放拒绝过期材料，超出携带上限时整笔拒绝，仍可补到上限。"""
        peer = self.player('材料发放')
        self.sync(peer, '//item 7441 1', '//item 7454 99', '//item 7454 3', '//item 7454 1')
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            rows = db.execute('SELECT slot,item_id,additional FROM character_items ORDER BY slot')
            self.assertEqual(rows.fetchall(), [(73, 7454, 100)])

    def test_materials(self):
        """任务 407 补齐 3183，重复准备不能重复发放，普通交付仍然需要消耗。"""
        peer = self.player('收集')
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('INSERT INTO character_quests SELECT character_id,407,1 FROM characters')
        self.sync(peer,'//mscp','//mscp')
        self.assertEqual(self.query('SELECT sum(additional) FROM character_items WHERE item_id=3183'),(10,))
        peer.send(36,struct.pack('<HHH',407,0,1))
        self.assertEqual(self.read(peer,36,1)[0],1)
        self.assertEqual(self.query('SELECT count(*) FROM character_items WHERE item_id=3183'),(0,))

    def test_quest(self):
        """活动任务归零，强制交付未经接取的任务也只发一次奖励。"""
        p = self.player('交付')
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('INSERT INTO character_quests(character_id,quest_id,progress) SELECT character_id,103,9 FROM characters')
        frames = self.sync(p,'//mscp','//quest 101','//questclear 101')
        self.assertEqual(self.query('SELECT progress FROM character_quests WHERE quest_id=103'),(0,))
        self.assertEqual(self.query('SELECT count(*) FROM character_completed_quests WHERE quest_id=101'),(1,))
        self.assertEqual([op for k,op,_ in frames if k==1],[35,33,36])

    def test_quest_all(self):
        """逐项核对原表开放范围、选择奖励、深渊资格、全难度通知及重复发奖。"""
        from tools.quest_audit import Archive, ROOT, catalog, fields, scripts
        archive = Archive.open(ROOT/'dnf-client/Script.pvf')
        quests = {i: q for i, q in catalog(archive).items()
                  if [0, 0] in q.get('profiles', []) and not q['change']}
        repeat = {i for i, q in quests.items() if q['grade'] == 'normaly repeat'}
        maps = set()
        hell = set()
        for _, source in scripts(archive, 'worldmap'):
            world = dict(fields(source))
            maps.update(map(int, world['dungeon'][::2]))
            hell.update(map(int, world.get('hell quest', [])))
        self.assertEqual((len(quests), len(repeat), len(maps)), (982, 59, 57))
        peer = self.player('全任务甲')
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            with db:
                db.execute('INSERT INTO character_completed_quests SELECT character_id,102 FROM characters')
                db.executemany('INSERT INTO character_quests SELECT character_id,?,1 FROM characters',
                               [(103,), (407,), (3700,)])
                db.execute('INSERT INTO dungeon_permissions SELECT character_id,1,1 FROM characters')
            self.sync(peer, '//quest all 0')
            self.assertEqual(db.execute('SELECT level FROM characters').fetchone(), (1,))
            frames = self.sync(peer, '//quest all')
            delivered = {i for i, in db.execute('SELECT quest_id FROM character_completed_quests')}
            self.assertEqual(delivered, quests.keys() - repeat)
            self.assertEqual({i for i, in db.execute('SELECT quest_id FROM gm_repeat_rewards')}, repeat)
            self.assertTrue(hell <= delivered)
            self.assertFalse(db.execute('SELECT * FROM character_quests').fetchall())
            self.assertEqual(dict(db.execute('SELECT dungeon_id,difficulty FROM dungeon_permissions')),
                             dict.fromkeys(maps, 3))
            packet, = [b for k, op, b in frames if (k, op) == (0, 5)]
            self.assertEqual(dict(struct.iter_unpack('<HB', packet[2:])), dict.fromkeys(maps, 3))
            self.assertEqual(db.execute('SELECT level,grow_type FROM characters').fetchone(), (60, 0))
            self.assertFalse(db.execute('SELECT * FROM character_expert_jobs').fetchall())
            self.assertEqual(db.execute('SELECT experience,skill_points,sp_awarded_level FROM character_progress')
                             .fetchone(), (211790101, 3481, 60))
            self.assertGreater(db.execute('SELECT gold FROM character_progress').fetchone()[0], 0)
            self.assertTrue(db.execute('SELECT 1 FROM quest_letters WHERE quest_id=3917').fetchone())
            # 102 已领取，103 选第一项，宠物装备走独立空间。满栏后的物品仍能逐封领取。
            items = [k for k, in db.execute('SELECT item_id FROM character_items UNION ALL SELECT item_id FROM character_mail')]
            self.assertNotIn(16400, items)
            self.assertIn(27001, items)
            self.assertNotIn(29901, items)
            self.assertIn(7038, items)
            self.assertEqual(db.execute('SELECT space FROM character_items WHERE item_id=63519').fetchone(), (7,))

            def snapshot():
                """完整比对物品数量、品质、邮件、成长和任务记录。"""
                tables = ('character_progress','character_items','character_mail','character_completed_quests',
                          'gm_repeat_rewards','dungeon_permissions','character_skills')
                return [sorted(db.execute('SELECT * FROM '+table).fetchall()) for table in tables]

            initial = snapshot()
            self.sync(peer, '/gm questclear all')
            self.assertEqual(snapshot(), initial)
            # 通过真实选图直接进入洛兰王者级。
            self.gate(peer)
            self.command(peer, 15)
            self.read(peer, 27)
            self.command(peer, 16, struct.pack('<HBB', 1, 3, 0))
            self.assertEqual(self.read(peer, 28)[:3], bytes([1, 0, 3]))

    def test_quest_all_career_rollback(self):
        """最后写入副本权限失败时整批回滚。重试只补所选分支并实际觉醒，保留已有技能。"""
        peer = self.player('全任务乙')
        self.sync(peer, '//career 2 0')
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            skills = dict(db.execute('SELECT skill_id,slot_index FROM character_skill_slots'))
            with db:
                db.execute('INSERT INTO character_quests SELECT character_id,802,1 FROM characters')
                mysql_database.ddl(self.root/'characters.json',
                                   "CREATE TRIGGER block_permissions BEFORE INSERT ON dungeon_permissions "
                                   "FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='rollback'")
            before = db.execute('SELECT * FROM character_progress').fetchone()
            frames = self.sync(peer, '//quest all')
            self.assertFalse(any((k, op) in ((0, 5), (1, 4), (0, 14), (0, 37)) for k, op, _ in frames))
            self.assertEqual(db.execute('SELECT * FROM character_progress').fetchone(), before)
            self.assertEqual(db.execute('SELECT level,grow_type FROM characters').fetchone(), (1, 2))
            self.assertEqual(db.execute('SELECT quest_id FROM character_quests').fetchall(), [(802,)])
            for table in ('character_mail','character_completed_quests','gm_repeat_rewards','character_items'):
                self.assertFalse(db.execute('SELECT * FROM '+table).fetchall())
            with db:
                mysql_database.ddl(self.root/'characters.json', 'DROP TRIGGER block_permissions')
            self.sync(peer, '!gm quest all')
            self.assertEqual(db.execute('SELECT level,grow_type FROM characters').fetchone(), (60, 18))
            delivered = {i for i, in db.execute('SELECT quest_id FROM character_completed_quests')}
            self.assertTrue({801,802,803,984,5210} <= delivered)
            self.assertFalse({804,806,977,5206,2701,2702} & delivered)
            updated = dict(db.execute('SELECT skill_id,slot_index FROM character_skill_slots'))
            self.assertGreaterEqual(updated.pop(89), 6)
            self.assertEqual(updated, skills)

    def test_quest_all_existing_character(self):
        """已觉醒角色保留转职、副职业和技能，出战宠物实际进化，已互斥的旧任务不补发。"""
        peer = self.player('全任务丙')
        self.sync(peer, '//level 60', '//career 1 1', '//quest 2702', '//expert exp 12', '//quest 50')
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            with db:
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id) '
                           'SELECT character_id,3,19,63003 FROM characters')
            self.sync(peer, '//creature evo')
            before = db.execute('SELECT * FROM character_skills ORDER BY skill_id').fetchall()
            self.sync(peer, '//quest all')
            self.assertEqual(db.execute('SELECT grow_type FROM characters').fetchone(), (17,))
            self.assertEqual(db.execute('SELECT job,experience FROM character_expert_jobs').fetchone(), (1, 12))
            self.assertEqual(db.execute('SELECT * FROM character_skills ORDER BY skill_id').fetchall(), before)
            self.assertEqual(db.execute('SELECT item_key FROM character_creatures').fetchone(), (63004,))
            done = {i for i, in db.execute('SELECT quest_id FROM character_completed_quests')}
            self.assertTrue({50,804,805,864,806,977,2701,2702} <= done)
            self.assertFalse({25,26,801,802,803,2707,2708} & done)
            # 日常刷新只重发日常，已领取的普通、重复任务保持原记录。
            with db:
                db.execute('UPDATE character_daily_refresh SET quest_day=quest_day-1')
            self.sync(peer, '//quest all')
            self.assertEqual({i for i, in db.execute('SELECT quest_id FROM character_completed_quests')}, done)
            self.assertEqual(db.execute('SELECT skill_points FROM character_progress').fetchone(), (3481,))

    def test_quest_all_client(self):
        """实际输入后即刻刷新选角任务位、难度和等级，重登核对同一份记录。"""
        self.create()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('INSERT INTO character_quests SELECT character_id,103,9 FROM characters')
        events = ENTER + [key(), text('//quest all'), key(), key(), text('全部完成'), key(), wait_echo('全部完成')]
        live, _ = self.ui(events, 'gm-quest-all')
        login, _ = self.ui(ENTER, 'gm-quest-login')
        for report in (live, login):
            self.assertEqual(report['flow']['characters'][0]['level'], 60)
            self.assertEqual(len(report['game_ui']['data']['permissions']), 57)
            self.assertEqual(bytes(report['flow']['character_session'][22:82]), (b'\xff'*4 + bytes(2))*10)
        self.assertEqual(live['flow']['character_session'][82:], login['flow']['character_session'][82:])
        # 临时库腾出一个装备槽，重新选角后从实际邮件中取回装备，品质和耐久都不能丢。
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            mail_id, item, seed, durability = db.execute(
                'SELECT id,item_id,additional,durability FROM character_mail WHERE durability>0 AND body="" LIMIT 1'
            ).fetchone()
            self.assertEqual(db.execute('DELETE FROM character_items WHERE space=0 AND slot=9').rowcount, 1)
        peer = self.peer()
        peer.roster()
        peer.send(4, bytes(1))
        self.assertEqual(peer.receive()[:2], (1, 4))
        peer.read_player_sync()
        self.assertEqual(peer.receive()[:2], (0, 5))
        peer.send(37, chat.town.position(474, 234, speed=0))
        while peer.receive()[:2] != (0, 24):
            pass
        attachment = struct.pack('<I', mail_id)
        peer.send(98, attachment)
        self.assertEqual(peer.receive()[:2], (0, 14))
        self.assertEqual(peer.receive(), (1, 98, b'\1'+attachment))
        self.assertEqual(self.query('SELECT item_id,additional,durability FROM character_items WHERE space=0 AND slot=9'),
                         (item, seed, durability))
        peer.send(98, attachment)
        self.assertEqual(peer.receive(), (1, 98, bytes([0, 17])))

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
        for frames in (first, second):
            self.assertEqual(frames.count(RECEIPT), 1)
            self.assertFalse(deaths(frames[frames.index(RECEIPT):]))
        # 频道常驻行已空时，仍须让每席处理其控制的机关召唤物。
        for frames in (self.sync(b, '//allkill'), self.sync(a)):
            self.assertFalse(deaths(frames))
            self.assertEqual(frames.count(RECEIPT), 1)
