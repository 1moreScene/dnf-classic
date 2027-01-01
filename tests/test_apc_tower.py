"""在隔离 MySQL 上通过临时频道完成西海岸选图、两塔换层和结算。"""
from contextlib import closing
from pathlib import Path
import struct
import unittest

import mysql_database
import test_characters as characters
import test_party as party
import test_hellparty_server as channel
from reference_dungeon_exe import DungeonMachine, loading_data
from test_skill_quickslot import ENTER
from test_town_presence import enter_street, position, walk


class TowerChannel(unittest.TestCase):
    """只使用本次建的角色。按频道存活表提交死亡，战斗渲染由另一个回放检查。"""
    setUp, start = party.PartyTests.setUp, party.PartyTests.start
    stop, tearDown = party.PartyTests.stop, party.PartyTests.tearDown
    player = party.PartyTests.player
    invite, update = party.PartyTests.invite, party.PartyTests.update
    command = party.PartyTests.command
    login, notice = channel.HellPartyServer.login, channel.HellPartyServer.notice

    def peer(self,login=True):
        """整塔与回放同时运行时，登录读取 PVF 也沿用本测试的收包超时。"""
        p = party.PartyTests.peer(self,login)
        p.sock.settimeout(45)
        return p

    def read(self,p,opcode,kind=0):
        """击杀后的成长与胜点通知可以早于下一条命令应答。"""
        while True:
            k,op,body=p.receive()
            if (k,op)==(kind,opcode):
                return body
            self.assertEqual(k,0)
            self.assertIn(op,(2,3,6,22,23,24,25,37,14))

    def member(self, name, tickets):
        """西海岸赛丽亚房间开始，塔门票按 STK 入主背包。"""
        account = self.player(name, False)
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60 WHERE name=?', (name,))
            db.execute('INSERT INTO character_area SELECT character_id,3,2,474,234,5 FROM characters WHERE name=?',(name,))
            if tickets:
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                           'SELECT character_id,0,105,4183,? FROM characters WHERE name=?',(tickets,name))
        return self.login(account)

    def gate(self, users):
        """依次穿过西海岸、魔法公会前和亡者峡谷入口，使用 WDM 100。"""
        if len(users)>1:
            self.invite(*users)
            self.update(users,0,bytes([0,4])+party.seats(0,*users))
        for p in users:
            for x,y,area,dx,dy in [(474,330,0,667,186),(330,170,1,383,358),(25,257,7,1094,281)]:
                p.send(37,position(x,y))
                self.command(p,38,struct.pack('<BBHHB',3,area,dx,dy,5),bytes(2))
                self.read(p,24)
            p.send(37,channel.dungeon_gate('map/hendonmyre/west2death.map'))
        self.command(users[0],15)
        for p in users:
            if len(users)>1:
                self.read(p,26)
            self.read(p,27)

    def enter(self, users, dungeon):
        """正常选图与升级后重试共用相同的选图请求。"""
        self.gate(users)
        self.select_tower(users, dungeon)

    def select_tower(self, users, dungeon):
        """确认每个席位收到对应塔号和总层数。"""
        self.command(users[0],16,struct.pack('<HBB',dungeon,0,0))
        for p in users:
            self.assertEqual(struct.unpack('<IH',self.notice(p,154,(14,37))), (dungeon,45 if dungeon==11000 else 25))

    def settlement(self,dungeon,members,fail=False,retry=False):
        """同一关卡两端收到同一批 UID。通过首次领奖、重复阶段与退回城镇验证一次性交付。"""
        names=['高塔甲','高塔乙'][:members]
        users=[self.member(name,i+1+int(retry)) for i,name in enumerate(names)]
        host=users[0]
        self.enter(users,dungeon)
        machine=DungeonMachine()
        floors=45 if dungeon==11000 else 25
        for floor in range(1,floors+1):
            rooms=[self.notice(p,155,(37,14)) for p in users]
            self.assertEqual(len(set(rooms)),1)
            msg=rooms[0]
            self.assertEqual(struct.unpack_from('<H',msg)[0],floor)
            for p,name in zip(users,names,strict=True):
                body=machine.loading(*loading_data(self.root,name),mask=0x5566)
                # 队员初始两张，扣除一张后保留第 105 槽。92AEB0 按低高字折叠累计。
                if (name==names[-1] and members>1) or retry:
                    n=105*(4183+1)
                    items,skills=struct.unpack('<II',body)
                    body=struct.pack('<II',((items^0x5566)+(n>>16)+(n&65535))^0x5566,skills)
                p.send(40,body)
            for p in users:
                self.notice(p,30,(37,14))
            self.command(host,169,b'\1')
            if fail and floor==3:
                for p in users:
                    p.send(43,bytes(4))
                break
            count=msg[8]
            if count and floor==1:
                self.command(host,169,b'\2'+bytes(8),b'\0\x13')
            for row in struct.iter_unpack('<BHHBBBB',msg[9:9+9*count]):
                host.send(42,struct.pack('<HH25x',row[1],host.actor))
                for p in users:
                    b=self.notice(p,38,(37,14))
                    self.assertEqual(struct.unpack_from('<H',b)[0],row[1])
            self.command(host,169,b'\2'+bytes(8))
            if floor!=floors:
                host.send(48,struct.pack('<BBII28x',floor&1,0,300,300))
        for p in users:
            rank=self.notice(p,156,(37,14,32))
            self.assertEqual(struct.unpack_from('<I',rank,4)[0],2 if fail else floors)
        cards=[self.notice(p,157) for p in users]
        self.assertEqual(len(set(c[4:] for c in cards)),1)
        for i,p in enumerate(users):
            self.assertEqual(self.notice(p,158),bytes([i+int(retry)]))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT count(*) FROM tower_reward_runs WHERE awarded=1').fetchone()[0],members)
            self.assertEqual(db.execute('SELECT count(*) FROM tower_records').fetchone()[0],members)
        action = 0 if retry else 2
        host.send(75,bytes([2,action]))
        for p in users:
            self.assertEqual(self.read(p,75,1),bytes([1,2,action]))
        host.send(75,bytes([1,action]))
        for p in users:
            while True:
                kind,op,body=p.receive()
                self.assertNotIn(op,(156,157,158))
                if (kind,op)==(1,75):
                    self.assertEqual(body,bytes([1,1,action]))
                    break
                self.assertEqual(kind,0)
            self.notice(p,24,(2,3,6,14,23,37))

        if retry:
            # 75 先恢复城镇。客户端再发送 START_GAME 和原 SELECT_DUNGEON。
            self.read(host,36)
            self.command(host,15)
            self.read(host,27)
            self.command(host,16,struct.pack('<HBB',dungeon,0,0))
            self.assertEqual(self.notice(host,154,(14,37)),struct.pack('<IH',dungeon,floors))
            self.assertEqual(struct.unpack_from('<H',self.notice(host,155,(14,37)))[0],1)
            with closing(mysql_database.Session(self.root/'characters.json')) as db:
                self.assertEqual(db.execute('SELECT count(*) FROM character_items WHERE item_id=4183').fetchone()[0],0)
                self.assertEqual(db.execute('SELECT count(*) FROM tower_reward_runs WHERE awarded=1').fetchone()[0],1)

    def test_retry(self):
        """保留一张票收到 158 后再进场，确认重新从第一层开始且旧奖励不会重发。"""
        self.settlement(11001,1,fail=True,retry=True)

    def test_upgrade(self):
        """缺少奖励表时拒绝入场且保留门票，幂等升级后原角色可进塔。"""
        p = self.member('塔门', 1)
        self.gate([p])
        path = self.root / 'characters.json'
        mysql_database.ddl(path, 'RENAME TABLE tower_reward_runs TO fixture_old_tower_runs')
        self.command(p, 16, struct.pack('<HBB', 11001, 0, 0), bytes([0, 0x15]))
        with closing(mysql_database.Session(path)) as db:
            self.assertEqual(db.execute('SELECT additional FROM character_items WHERE item_id=4183').fetchone()[0], 1)
        sql = Path(__file__).resolve().parents[1] / 'crates/server/tower_upgrade.sql'
        for _ in range(2):
            for statement in sql.read_text().split(';'):
                if statement.strip():
                    mysql_database.ddl(path, statement)
        self.select_tower([p], 11001)

    def test_upgrade_both_towers(self):
        """旧库两表均缺时两塔均拒绝且不扣票，启动检查补表后原连接能加载首层。"""
        import migrate_mysql
        import mysql_local

        p = self.member('旧库塔门', 1000)
        self.gate([p])
        path = self.root / 'characters.json'
        mysql_database.ddl(path, 'DROP TABLE tower_records, tower_reward_runs')
        for dungeon in (11000, 11001):
            self.command(p, 16, struct.pack('<HBB', dungeon, 0, 0), bytes([0, 0x15]))
        with closing(mysql_database.Session(path)) as db:
            tickets = 'SELECT additional FROM character_items WHERE item_id=4183'
            self.assertEqual(db.execute(tickets).fetchall(), [(1000,)])
            migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, path)
            db.execute('INSERT INTO tower_records SELECT character_id,11000,3,9000 FROM characters')
            migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, path)
            self.assertEqual(db.execute('SELECT floor,milliseconds FROM tower_records').fetchall(), [(3, 9000)])
            self.select_tower([p], 11000)
            self.assertEqual(struct.unpack_from('<H', self.notice(p, 155, (37, 14)))[0], 1)
            self.assertEqual(db.execute(tickets).fetchall(), [(999,)])
        currency, skills = loading_data(self.root, '旧库塔门')
        # 两个原函数用到的虚表桩和对象池重叠，分别在独立映像中执行。
        body = DungeonMachine().loading(currency, skills, mask=0x5566)
        inventory = DungeonMachine().inventory(currency, [], [(105, 4183, 999, None, 0)], mask=0x5566)
        p.send(40, struct.pack('<I', inventory) + body[4:])
        self.notice(p, 30, (37, 14))

    def test_pick_up_and_use(self):
        """按真实 MAP 和 AIC 击杀，使用实际拾取槽，扣件后继续下一层的加载校验。"""
        name = '塔药'
        p = self.member(name, 1)
        self.enter([p], 11000)
        # 10402、20402、605、606 的 [death tower item] 各自有一项必掉药剂。
        expected = {5: 6518, 9: 6519, 10: 6521, 12: 6524}
        loading = DungeonMachine()
        inventory = DungeonMachine()
        for floor in range(1, 13):
            msg = self.notice(p, 155, (37, 14))
            self.assertEqual(struct.unpack_from('<H', msg)[0], floor)
            # 每次击杀 APC 都可能更新胜点。加载和使用前分别取最新值。
            p.send(40, loading.loading(*loading_data(self.root, name), mask=0x5566))
            self.notice(p, 30, (37, 14))
            self.command(p, 169, b'\1')
            used = []
            for row in struct.iter_unpack('<BHHBBBB', msg[9:9 + 9 * msg[8]]):
                p.send(42, struct.pack('<HH25x', row[1], p.actor))
                died = self.notice(p, 38, (37, 14))
                for i in range(died[2]):
                    uid, item, count = struct.unpack_from('<HII', died, 3 + 17 * i)
                    if item != expected.get(floor) or used:
                        continue
                    self.assertEqual(count, 1)
                    self.command(p, 46, struct.pack('<H14x', uid))
                    picked = self.read(p, 39)
                    slot = struct.unpack_from('<H', picked, 10)[0]
                    self.assertEqual(struct.unpack_from('<HII', self.read(p, 14), 3), (slot, item, 1))
                    currency, _ = loading_data(self.root, name)
                    check = inventory.inventory(currency, [], [(slot, item, 1, None, 0)], 0x5566)
                    p.send(47, struct.pack('<HBI', slot, 0, check))
                    self.assertEqual(self.read(p, 47, 1), struct.pack('<BHB', 1, slot, 0))
                    self.assertEqual(struct.unpack_from('<HI', self.read(p, 14), 3), (slot, 0xffffffff))
                    used.append(item)
            self.assertEqual(used, [expected[floor]] if floor in expected else [])
            self.command(p, 169, b'\2' + bytes(8))
            if floor < 12:
                p.send(48, struct.pack('<BBII28x', floor & 1, 0, 300, 300))
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            self.assertEqual(db.execute('SELECT COUNT(*) FROM character_items JOIN characters USING(character_id) '
                                        'WHERE name=? AND space=0 AND item_id BETWEEN 6500 AND 6999',
                                        (name,)).fetchone()[0], 0)

    def test_illusion(self):
        """迷妄之塔单人全程。"""
        self.settlement(11001,1)

    def test_death(self):
        """死亡之塔双人全程。"""
        self.settlement(11000,2)

    def test_failure(self):
        """第三层死亡按第二层结算。"""
        self.settlement(11000,1,True)


class TowerSelection(unittest.TestCase):
    """宽屏正式客户端使用每日补票和城镇自助领取，点击选图按钮进入两座塔。"""
    daily_items_claimed = False
    setUp, start = TowerChannel.setUp, TowerChannel.start
    stop, tearDown = TowerChannel.stop, TowerChannel.tearDown
    peer, ui = TowerChannel.peer, characters.CharacterTests.ui

    def test_claim_and_enter(self):
        """两塔分别用每日票与自助领取的票入场，核对首层、清场确认、换层和同日余票。"""
        from test_chat_input import key, text
        from test_skill_quickslot import drag, key as physical_key

        with closing(self.peer()) as p:
            p.roster()
            self.assertEqual(p.create('试炼')[0], b'\1')
        path = self.root / 'characters.json'
        with closing(mysql_database.Session(path)) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.execute('INSERT INTO character_area SELECT character_id,3,2,474,234,5 FROM characters')

        def click(control):
            """点击正式客户端控件。"""
            return dict(type='click', control=control)

        def tick(ms):
            """推进当前场景时钟。"""
            return dict(type='tick', milliseconds=ms)

        sync = dict(type='wait_server')
        for index, (dungeon, first_map, claim) in enumerate(((11000, 30001, 0), (11001, 31001, 1000))):
            # 进塔前放入普通药与可交易材料。按 DGN 判断使用资格，独立验证材料仍可拖到地面。
            with closing(mysql_database.Session(path)) as db, db:
                db.executemany('REPLACE INTO character_items(character_id,space,slot,item_id,additional) '
                               'SELECT character_id,0,?,?,? FROM characters', [(3, 1004, 2), (73, 3037, 1)])
            events = ENTER + enter_street() + [dict(type='checkpoint', name='town')]
            if claim:
                events += [click('claim:open'), click('claim:tab:2'), click('claim:search'),
                           dict(type='commit', text='死神的邀请函'), click('claim:take:4183'),
                           dict(type='text', text=str(claim)), click('stack-number:ok'), sync,
                           click('game-window:claim:close')]
            for direction, ms in [('Down', 590), ('Left', 1480), ('Up', 950),
                                  ('Up', 500), ('Left', 2200), ('Left', 5400)]:
                events += walk(direction, ms) + [tick(1800)]
            if index:
                events += [click('worldmap-dungeon-1'), tick(1100)]
            events += [dict(type='checkpoint', name='gate'), click('worldmap-start'), sync,
                       tick(1000), sync, tick(2400), tick(16), sync, tick(16),
                       dict(type='wait_status', tower_floor=1), dict(type='checkpoint', name='first')]
            # 等本层对话结束和真实 169 应答。只在隔离开发频道用已有清场命令代替战斗。
            events += [tick(10200), tick(32), dict(type='wait_status', tower_floor=1, tower_stage=1),
                       physical_key('Digit1', True), physical_key('Digit1', False), sync, tick(200),
                       dict(type='key', key='I'), click('inventory:page:2')]
            events += drag((348, 220), (214, 180)) + [
                       tick(100), dict(type='checkpoint', name='drop'), dict(type='key', key='I'), tick(300),
                       key(), text('//killall'), key(), key(), text('完成'), key(),
                       dict(type='wait_status', chat_last='试炼 : 完成', chat_ready=True),
                       tick(120), tick(240), dict(type='wait_status', tower_floor=1, tower_stage=2),
                       tick(5200), dict(type='wait_status', room_ready=False),
                       tick(1000), sync, dict(type='wait_status', tower_floor=2), tick(1000), tick(16)]
            data, _ = self.ui(events, f'tower-{dungeon}')
            dropped = data['checkpoints']['drop']
            bag = dropped['game_ui']['data']['inventory']['spaces']['0']
            self.assertEqual(bag['3']['additional'], 2 if dungeon == 11000 else 1)
            self.assertNotIn('73', bag)
            self.assertIn(3037, [item['index'] for item, _ in dropped['dungeon']['battle']['ground']])
            self.assertNotIn(3037, [item['index'] for item, _ in data['dungeon']['battle']['ground']])
            ticket = data['checkpoints']['town']['game_ui']['data']['inventory']['spaces']['0']['105']
            self.assertEqual((ticket['id'], ticket['additional']), (4183, 5 - index))
            gate = data['checkpoints']['gate']['game_ui']['data']['inventory']['spaces']['0']['105']
            self.assertEqual((gate['id'], gate['additional']), (4183, 5 - index + claim))
            selection = data['checkpoints']['gate']['worldmap']
            self.assertEqual(selection['dungeons'][selection['selected']]['id'], dungeon)
            for floor, frame in enumerate((data['checkpoints']['first'], data), 1):
                self.assertIsNone(frame['flow']['modal'])
                self.assertEqual(frame['dungeon']['phase'], 'Ready')
                self.assertEqual(frame['dungeon']['map_index'], first_map + floor - 1)
                self.assertIn('dungeon-title', frame['control_names'])
                self.assertNotIn('dungeon-map-toggle', frame['control_names'])
                banner, = [obj for obj in frame['dungeon']['objects'] if obj['id'] == 5108]
                self.assertEqual(len(banner['animations']), 2)
                self.assertTrue(banner['animations'][1]['path'].lower().endswith(f'dtdeco_banner_{floor}.ani'))
            with closing(mysql_database.Session(path)) as db:
                self.assertEqual(db.execute('SELECT additional FROM character_items WHERE item_id=4183').fetchall(),
                                 [(5 - index + claim - 1,)])
