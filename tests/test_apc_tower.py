"""在隔离 MySQL 上通过临时频道完成西海岸选图、两塔换层和结算。"""
from contextlib import closing
from pathlib import Path
import struct
import unittest

import mysql_database
import test_party as party
import test_hellparty_server as channel
from reference_dungeon_exe import DungeonMachine, loading_data
from test_town_presence import position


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

    def enter(self, users, dungeon, *, upgrade=False):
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
        request = struct.pack('<HBB',dungeon,0,0)
        if upgrade:
            path = self.root / 'characters.json'
            # 仅用夹具注册的临时库。模拟已装 3 号结构且未创建塔表的存档。
            mysql_database.ddl(path, 'RENAME TABLE tower_reward_runs TO fixture_old_tower_runs')
            self.command(users[0], 16, request, bytes([0, 0x15]))
            with closing(mysql_database.Session(path)) as db:
                self.assertEqual(db.execute('SELECT additional FROM character_items WHERE item_id=4183').fetchone()[0], 1)
            sql = Path(__file__).resolve().parents[1] / 'crates/server/tower_upgrade.sql'
            for _ in range(2):
                for statement in sql.read_text().split(';'):
                    if statement.strip():
                        mysql_database.ddl(path, statement)
        self.command(users[0],16,request)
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
        self.enter([self.member('塔门', 1)], 11001, upgrade=True)

    def test_illusion(self):
        """迷妄之塔单人全程。"""
        self.settlement(11001,1)

    def test_death(self):
        """死亡之塔双人全程。"""
        self.settlement(11000,2)

    def test_failure(self):
        """第三层死亡按第二层结算。"""
        self.settlement(11000,1,True)
