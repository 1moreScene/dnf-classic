"""用隔离账号验证赛丽亚商城逐件扣款、发放和跨角色领取。"""
from contextlib import closing
import sqlite3
import struct
import unittest
import test_npc
from test_mail import wire
import test_town_presence


class CashShop(unittest.TestCase):
    """复用临时频道和真实城镇会话。"""
    setUp, tearDown = test_npc.NpcSession.setUp, test_npc.NpcSession.tearDown
    start, stop = test_npc.NpcSession.start, test_npc.NpcSession.stop
    peer, seed, ui = test_npc.NpcSession.peer, test_npc.NpcSession.seed, test_npc.NpcSession.ui

    def prepare(self):
        """仅对本次建角的临时账号注入测试余额。"""
        self.db=self.root/'characters.sqlite'
        p=self.seed([])
        self.assertEqual(p.create("乙方")[0],b'\1')
        with closing(sqlite3.connect(self.db)) as db,db:
            db.execute("INSERT OR REPLACE INTO account_currency(account_id,cera) SELECT account_id,50000 FROM characters")
        return p

    def buy(self,p,goods,recipient='',option=255,period=255,error=None):
        """发出带空附选表的标准请求，检查通知先于逐件回复。"""
        body=(b'\1'+wire(recipient) if recipient else b'\0')+struct.pack('<BBBBIBB',1,0,option,period,goods,0,0)
        p.send(67,body)
        notices=[]
        while True:
            kind,op,data=p.receive()
            if kind:
                self.assertEqual(op,67)
                break
            notices.append((op,data))
        if error is None:
            self.assertEqual(data[0],1,(goods,data))
            self.assertEqual(notices[-1][0],53)
        else:
            self.assertEqual(data[:2],bytes([0,error]),(goods,data))
            self.assertFalse(notices)
            data=data[1:]
        self.assertEqual(struct.unpack_from('<BIIIII',data,1)[2:],(goods,1,1,0xffffffff))
        return notices

    def test_purchase(self):
        """同一账号连续购买复活币、扩容、装扮，重复扩容和余额不足不得发奖。"""
        p=self.prepare()
        test_town_presence.TownPresence.select(self,p,0)
        self.buy(p,1,error=21)
        self.buy(p,100026,error=21)
        notes=self.buy(p,100001)
        self.assertEqual(notes[-1],(53,struct.pack('<BI',1,48600)))
        self.assertEqual(notes[0][0],14)
        self.assertEqual(self.buy(p,100063)[0][0],66)
        self.buy(p,100063,error=1)
        self.buy(p,120000,option=255,period=1,error=1)
        self.buy(p,120000,option=0,period=1)
        with closing(sqlite3.connect(self.db)) as db,db:
            self.assertEqual(db.execute('SELECT revival_coins,cargo_capacity FROM character_progress WHERE character_id=1').fetchone(),(10,24))
            self.assertEqual(db.execute('SELECT item_id,durability,(expires_at-acquired_at+5)/86400 FROM character_items WHERE space=1').fetchone(),(39000,0,7))
            db.execute('UPDATE account_currency SET cera=0')
        self.buy(p,100001,error=11)
        p.close()

    def test_gift(self):
        """禁止自赠和受限商品，验证收件人仅能领取一次。"""
        p=self.prepare()
        test_town_presence.TownPresence.select(self,p,0)
        self.buy(p,100001,'装扮甲',error=7)
        self.buy(p,100001,'查无此人',error=21)
        self.buy(p,100063,'乙方',error=1)
        self.buy(p,100001,'乙方')
        p.close()
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute('SELECT cera FROM account_currency').fetchone(),(48600,))
            key=struct.pack('<I',db.execute('SELECT id FROM character_mail WHERE character_id=2').fetchone()[0])
        p=self.peer()
        p.roster()
        test_town_presence.TownPresence.select(self,p,1)
        p.send(98,key)
        self.assertEqual(p.receive()[:2],(0,14))
        self.assertEqual(p.receive(),(1,98,b'\1'+key))
        p.send(98,key)
        self.assertEqual(p.receive(),(1,98,b'\0\x11'))
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute('SELECT revival_coins FROM character_progress WHERE character_id=2').fetchone(),(10,))
        p.close()

    def test_avatar_gift(self):
        """邮件 97 需要三十字节孔位。提取保持购买期限和选择属性，过期的附件仅保留正文。"""
        p=self.prepare()
        test_town_presence.TownPresence.select(self,p,0)
        for i in range(2):
            self.buy(p,120000,'乙方',option=i,period=1)
        p.close()
        with closing(sqlite3.connect(self.db)) as db,db:
            db.execute('UPDATE cash_gifts SET expires_at=1 WHERE mail_id=1')
            db.execute('UPDATE cash_gifts SET expires_at=expires_at-86400 WHERE mail_id=2')
            deadline=db.execute('SELECT expires_at FROM cash_gifts WHERE mail_id=2').fetchone()[0]
        p=self.peer()
        p.roster()
        test_town_presence.TownPresence.select(self,p,1)
        p.send(99,b'')
        kind,op,data=p.receive()
        self.assertEqual((kind,op,data[:6]),(0,97,struct.pack('<BBI',1,1,2)))
        self.assertIn(struct.pack('<I',30)+bytes(30),data)
        self.assertEqual(p.receive(),(1,99,bytes([1,0,0])))
        p.send(98,struct.pack('<I',1))
        self.assertEqual(p.receive(),(1,98,bytes([0,17])))
        p.send(98,struct.pack('<I',2))
        self.assertEqual(p.receive()[:2],(0,14))
        self.assertEqual(p.receive(),(1,98,struct.pack('<BI',1,2)))
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT item_id,durability,expires_at FROM character_items WHERE character_id=2 AND space=1").fetchall(),[(39000,1,deadline)])
        p.close()

    def test_basket(self):
        """商品逐条应答，第一件成功，第二件余额不足时不撤销第一件。"""
        p=self.prepare()
        with closing(sqlite3.connect(self.db)) as db,db:
            db.execute('UPDATE account_currency SET cera=1400')
        test_town_presence.TownPresence.select(self,p,0)
        p.send(67,b'\0\2'+struct.pack('<BBBIBB',0,255,255,100001,0,0)*2)
        for op in [14,53]:
            self.assertEqual(p.receive()[:2],(0,op))
        self.assertEqual(p.receive(),(1,67,struct.pack('<BBIIIIIH',1,0,1,100001,1,2,0xffffffff,0)))
        self.assertEqual(p.receive(),(1,67,struct.pack('<BBBIIIII',0,11,0,1,100001,2,2,0xffffffff)))
        p.close()

    def test_package_full(self):
        """为九件装扮预留八个空位，验证第九件装不下时整包回滚。"""
        p=self.prepare()
        with closing(sqlite3.connect(self.db)) as db,db:
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability,avatar_sockets,expires_at) VALUES(1,1,?,39000,0,0,?,0)',[(i,b'') for i in range(97)])
        test_town_presence.TownPresence.select(self,p,0)
        self.buy(p,80001031,error=4)
        with closing(sqlite3.connect(self.db)) as db,db:
            self.assertEqual(db.execute('SELECT cera FROM account_currency').fetchone(),(50000,))
            self.assertEqual(db.execute('SELECT count(*) FROM character_items').fetchone(),(97,))
            db.execute('DELETE FROM character_items WHERE slot=96')
        self.buy(p,80001031)
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute('SELECT cera FROM account_currency').fetchone(),(30200,))
            self.assertEqual(db.execute('SELECT count(*) FROM character_items WHERE space=1').fetchone(),(105,))
        p.close()

    def test_shop_window(self):
        """经赛丽亚切换四类商品，移除购物篮项，取消赠送，再从购物篮结算。"""
        self.prepare().close()
        def press(k):
            """点击原窗口注册的控件。"""
            return [dict(type='click',control='cash:'+k)]
        e=test_npc.ENTER+test_npc.click(370,206)+[dict(type='click',control='npc:cash')]
        for n in [0,2,3,1]:
            e+=press('tab:'+str(n))
        e+=press('next')+press('prev')+press('add:1')+press('remove:0')
        e+=press('give:0')+press('cancel')+press('add:0')+press('all')
        e+=[dict(type='checkpoint',name='bill')]+press('confirm')+[dict(type='wait_server'),dict(type='checkpoint',name='paid')]
        pts=self.ui(e,'cash')[0]['checkpoints']
        self.assertNotIn('cash:all',pts['bill']['control_names'])
        self.assertNotIn('cash:remove:0',pts['paid']['control_names'])
        state=dict(zip(pts['paid']['control_names'],pts['paid']['ui']['states']))
        self.assertEqual(state['cash:cera']['text'],'48,600')
        self.assertEqual(state['cash:coins']['text'],'10')
