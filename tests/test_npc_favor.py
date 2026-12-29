"""隔离频道验证赠送、回礼、次数与心情。"""
from contextlib import closing
import mysql_database
import struct
import unittest

from test_npc import ENTER, enter_street, click
import test_npc, test_town_presence

class Gifts(unittest.TestCase):
    """在独立角色上发送原命令，逐字节核对结果与落库状态。"""
    setUp,tearDown=test_npc.NpcSession.setUp,test_npc.NpcSession.tearDown
    start,stop=test_npc.NpcSession.start,test_npc.NpcSession.stop
    peer,seed,ui=test_npc.NpcSession.peer,test_npc.NpcSession.seed,test_npc.NpcSession.ui

    def prepare(self,level=20,count=150):
        """以林纳斯喜爱的矿物材料作为来源。"""
        self.db=self.root/'characters.json'
        p=self.seed([(0,73,3171,count,0,b'',0)])
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE characters SET level=?',(level,))
            db.execute('UPDATE character_progress SET sp_awarded_level=?',(level,))
        return p

    def test_daily(self):
        """礼物过少仍会消耗。满次、假槽、伪造模板、超量均不能多扣。"""
        p=self.prepare()
        test_town_presence.TownPresence.select(self,p,0)
        self.assertEqual((p.npc_favor[1],p.npc_mood[1]),(1600,2))
        def send(n, key=3171,slot=73,npc=1):
            """赠送命令 236。"""
            p.send(236,struct.pack('<HBHII',npc,0,slot,key,n))
            k,c,b=p.receive()
            self.assertEqual((k,c),(1,236))
            if b[0] and b[20]!=2:
                self.assertEqual(p.receive()[:2],(0,14))
            return b
        self.assertEqual(send(0),bytes([0,22]))
        self.assertEqual(send(151),bytes([0,22]))
        self.assertEqual(send(1,slot=74),bytes([0,19]))
        self.assertEqual(send(1,key=3019),bytes([0,19]))
        self.assertEqual(send(1,npc=16),bytes([0,7]))
        self.assertEqual(send(1),struct.pack('<BBHBBBHII4BHII',1,0,1,0,2,0,73,3171,149,0,0,0,1,1600,0,0))
        rewards={}
        for i in range(1,20):
            b=send(5)
            self.assertEqual(b[:23],struct.pack('<BBHBBBHII4BH',1,0,1,0,2,0,73,3171,149-i*5,0,int(i==12),int(i<=12),0,1600+min(12,i)*36))
            key,n=struct.unpack('<II',b[23:])
            if key:
                rewards[key]=rewards.get(key,0)+n
        self.assertEqual(send(5)[19:23],struct.pack('<BBH',0,2,2032))
        with closing(mysql_database.Session(self.db)) as db, db:
            self.assertEqual(db.execute('SELECT gift_count,favor,version FROM character_npc_favor').fetchone(),(20,2032,20))
            self.assertEqual(dict(db.execute('SELECT item_id,SUM(additional) FROM character_items WHERE slot>=9 GROUP BY item_id')),{3171:54,**rewards})
            db.execute('UPDATE character_npc_favor SET gift_day=gift_day-1,favor=1600')
            db.execute('UPDATE npc_mood SET deadline=UNIX_TIMESTAMP()-1')
        self.assertEqual(send(5)[5:6],bytes([0]))
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT gift_count,favor FROM character_npc_favor').fetchone(),(1,1624))

        p.close()
        self.stop()
        self.start()
        p=self.peer()
        p.roster()
        p.send(4,bytes([0]))
        self.assertEqual(p.receive()[:2],(1,4))
        p.read_player_sync()
        self.assertEqual((p.npc_favor[1],p.npc_mood[1]),(1624,0))

    def test_level(self):
        """低于公共表的开放等级时拒绝。"""
        p=self.prepare(19)
        test_town_presence.TownPresence.select(self,p,0)
        p.send(236,struct.pack('<HBHII',1,0,73,3171,5))
        self.assertEqual(p.receive(),(1,236,bytes([0,19])))

    def test_window(self):
        """从林纳斯对话打开背包。先取消数量及确认，再实际送礼并验证响应对话。"""
        self.prepare(count=5).close()
        def press(name):
            """模拟真实按钮点击。"""
            return [dict(type='click',control=name)]
        choose=click(348,220)
        events=ENTER+enter_street()+click(30,235)+press("npc:talk")
        events+=press("npc-dialog:gift")+press("inventory:page:2")
        events+=[dict(type='checkpoint',name='choosing')]
        events+=choose+press("stack-number:cancel")+choose+press("stack-number:ok")
        events+=[dict(type='checkpoint',name='confirm')]+press("gift:cancel")
        events+=choose+press("stack-number:ok")+press("gift:accept")
        events+=[dict(type='wait_server'),dict(type='checkpoint',name='result')]
        points=self.ui(events,'gifts')[0]['checkpoints']
        self.assertIn(points["choosing"]["ui"]["cursor"]["frame"],range(287,291))
        self.assertEqual(points["confirm"]["ui"]["cursor"]["frame"],62)
        self.assertIn("gift:accept",points["confirm"]["control_names"])
        self.assertIn("npc-dialog:gift",points["result"]["control_names"])
        self.assertIn("npc-dialog:progress",points["result"]["control_names"])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT gift_count,favor FROM character_npc_favor').fetchone(),(1,1636))
            self.assertIsNone(db.execute('SELECT slot FROM character_items WHERE item_id=3171').fetchone())

    def tokens(self, count):
        """赫顿玛尔的地图实例使用 7454 号材料。"""
        self.db=self.root/'characters.json'
        return self.seed([(0,73,7454,count,0,b'',0)])

    def test_vending(self):
        """核对原十字节投币与内嵌更新，不接受错误机器、分组、槽位或耗尽的硬币。"""
        p=self.tokens(25)
        test_town_presence.TownPresence.select(self,p,0)
        def send(machine=1,group=1,slot=73):
            """投币响应没有独立的库存通知。"""
            p.send(229,struct.pack('<IIH',machine,group,slot))
            k,c,b=p.receive()
            self.assertEqual((k,c),(1,229))
            return b
        for bad in [send(machine=0),send(group=2),send(slot=74)]:
            self.assertEqual(bad,bytes([0,17]))
        awards={}
        for left in reversed(range(25)):
            b=send()
            self.assertEqual(b[:7],struct.pack('<BHI',1,73,left))
            key,n,empty,pad,size=struct.unpack_from('<IIIIH',b,7)
            self.assertEqual((empty,pad,25+22*size),(0xffffffff,0,len(b)))
            if key in (30, 43):
                self.assertEqual(size, 0)
                k, op, body = p.receive()
                self.assertEqual((k, op), (0, 66))
                sub, kind, seconds = struct.unpack('<HBI', body)
                self.assertEqual((sub, kind), (2, 22 if key==30 else 27))
                self.assertGreater(seconds, 0)
                continue
            self.assertGreater(size,0)
            awards[key]=awards.get(key,0)+n
        self.assertEqual(send(),bytes([0,17]))
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT revival_coins FROM character_progress').fetchone(),(awards.pop(1,0),))
            self.assertEqual(dict(db.execute('SELECT item_id,SUM(additional) FROM character_items GROUP BY item_id')),awards)

    def test_mood_and_limit(self):
        """关键物品只改变心情，已有三个信赖关系时第四人止于第三级上界。"""
        p=self.prepare()
        with closing(mysql_database.Session(self.db)) as db,db:
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional) SELECT character_id,0,74,3052,1 FROM characters')
            db.executemany('INSERT INTO character_npc_favor(character_id,npc_id,favor) SELECT character_id,?,? FROM characters',[(1,2999),(2,3001),(3,3001),(4,3001)])
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional) SELECT character_id,0,75,3012,10 FROM characters')
        test_town_presence.TownPresence.select(self,p,0)
        p.send(236,struct.pack('<HBHII',8,0,74,3052,1))
        self.assertEqual(p.receive(),(1,236,struct.pack('<BBHBBBHII4BH',1,0,8,0,0,0,74,3052,0,1,0,0,0,p.npc_favor[8])))
        self.assertEqual(p.receive()[:2],(0,14))
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT cycle_index FROM npc_mood WHERE npc_id=8').fetchone(),(1,))
            self.assertEqual(db.execute('SELECT count(*) FROM character_items WHERE slot=74').fetchone(),(0,))
        p.send(236,struct.pack('<HBHII',1,0,75,3012,5))
        k,op,b=p.receive()
        self.assertEqual((k,op,b[:23]),(1,236,struct.pack('<BBHBBBHII4BH',1,0,1,0,2,0,75,3012,5,0,0,1,0,3000)))
        self.assertEqual(p.receive()[:2],(0,14))
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT COUNT(*) FROM character_npc_favor WHERE favor>3000').fetchone(),(3,))

    def test_machine_window(self):
        """从赫顿玛尔街道找到 80 号机器，取消一次后投币并停止显示结果。"""
        self.tokens(3).close()
        with closing(mysql_database.Session(self.db)) as db,db:
            db.execute("INSERT INTO dungeon_permissions SELECT character_id,2,1 FROM characters")
            db.execute("UPDATE characters SET level=20")
            db.execute("INSERT INTO character_area SELECT character_id,2,0,906,245,5 FROM characters")
        def press(name):
            """由控件名回放鼠标点击。"""
            return [dict(type='click',control=name)]
        walk=test_town_presence.walk
        events=ENTER+enter_street()+walk('Down',550)+walk('Left',1300)+walk('Down',640)
        events+=[dict(type='tick',milliseconds=6000)]+walk('Down',650)+walk('Right',2500)
        events+=click(382,170)+press('vending:start')+press('vending:cancel')
        events+=press('vending:start')+press('vending:accept')
        events+=[dict(type='wait_server'),dict(type='tick',milliseconds=500)]
        events+=press('vending:stop')+[dict(type='checkpoint',name='reward')]
        events+=[dict(type='key',key='Escape'),dict(type='checkpoint',name='closed')]
        pts=self.ui(events,'machine')[0]['checkpoints']
        self.assertIn('vending:light',pts['reward']['control_names'])
        self.assertIn('vending:reward',pts['reward']['control_names'])
        self.assertIn('vending:item:2',pts['reward']['control_names'])
        self.assertNotIn('vending:background',pts['closed']['control_names'])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT additional FROM character_items WHERE item_id=7454').fetchone(),(2,))
