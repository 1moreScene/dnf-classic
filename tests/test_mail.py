"""用两个临时角色互寄，直接核对频道的附件段、信件段和物品实例。"""
from contextlib import closing
import sqlite3
import struct
import unittest

import test_npc
import test_town_presence


def wire(text):
    """按本机客户端代码页计入正文长度。"""
    raw = text.encode("gbk")
    return struct.pack("<I", len(raw)) + raw


def letter(to, gold=0, slot=0, item=0, count=0, body=""):
    """9FBEF3 的单附件寄信字段。"""
    return wire(to) + struct.pack("<IBHII", gold, 0, slot, item, count) + wire(body) + bytes(4)


class Mailbox(unittest.TestCase):
    """所有角色、库存和系统邮件只存在于本用例的临时数据库。"""
    setUp, tearDown = test_npc.NpcSession.setUp, test_npc.NpcSession.tearDown
    start, stop = test_npc.NpcSession.start, test_npc.NpcSession.stop
    peer, seed, ui = test_npc.NpcSession.peer, test_npc.NpcSession.seed, test_npc.NpcSession.ui

    def prepare(self):
        """预置稀有封装装备和材料。"""
        self.db = self.root / "characters.sqlite"
        p = self.seed([(0,9,27106,711,31,b"",0), (0,73,3171,20,0,b"",0)])
        self.assertEqual(p.create("乙方")[0], bytes([1]))
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("UPDATE character_items SET sealed=1,enhance_type=128 WHERE slot=9")
            db.execute("INSERT INTO character_progress(character_id,gold) SELECT character_id,10000 FROM characters")
        return p

    def test_transfer(self):
        """从寄信、扣费到领取，禁止冒领、重复提取和带附件删除。"""
        p = self.prepare()
        test_town_presence.TownPresence.select(self,p,0)
        for payload, code in [(letter("乙方"),17),(letter("乙方",20000),10),(letter("装扮甲",10),7),
                              (letter("不存在",1),19),(letter("乙方",0,73,3171,21),23)]:
            p.send(97,payload)
            self.assertEqual(p.receive(),(1,97,bytes([0,code])))
        for data in [letter("乙方",500,9,27106,1,"短剑"),letter("乙方",0,73,3171,4)]:
            p.send(97,data)
            self.assertEqual(p.receive()[:2],(0,14))
            self.assertEqual(p.receive()[:2],(0,14))
            self.assertEqual(p.receive(),(1,97,b"\1"))
        first = struct.pack("<I",1)
        p.send(98,first)
        self.assertEqual(p.receive(),(1,98,bytes([0,17])))
        p.close()
        self.stop()
        self.start()
        p = self.peer()
        p.roster()
        test_town_presence.TownPresence.select(self,p,1)
        p.send(99,b"")
        k,c,data = p.receive()
        self.assertEqual((k,c),(0,97))
        head = bytes([2,1])+first+wire("装扮甲")+struct.pack("<IIBIHBIBH",500,27106,1,711,31,0,0,128,0)
        self.assertTrue(data.startswith(head),data)
        self.assertIn(bytes(2)+b"\1\0"+first+bytes(4)+wire("装扮甲")+wire("短剑"), data)
        self.assertEqual(p.receive(),(1,99,b"\1\0\0"))
        for action in (0,3,2):
            msg = first + struct.pack("<H",action)
            p.send(144,msg)
            self.assertEqual(p.receive(),(1,144,b"\1"+msg if action==2 else bytes([0,17])))
        for n in (1,2):
            key = struct.pack("<I",n)
            p.send(98,key)
            self.assertEqual(p.receive()[:2],(0,14))
            if n==1:
                self.assertEqual(p.receive()[:2],(0,14))
            self.assertEqual(p.receive(),(1,98,b"\1"+key))
            p.send(98,key)
            self.assertEqual(p.receive(),(1,98,bytes([0,17])))
        for action in (3,0):
            msg=first+struct.pack("<H",action)
            p.send(144,msg)
            self.assertEqual(p.receive(),(1,144,b"\1"+msg))
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT gold FROM character_progress ORDER BY character_id").fetchall(),[(7275,),(10500,)])
            self.assertEqual(db.execute("SELECT character_id,item_id,additional,durability,sealed,enhance_type FROM character_items ORDER BY character_id,slot").fetchall(),
                             [(1,3171,16,0,0,0),(2,27106,711,31,1,128),(2,3171,4,0,0,0)])

    def test_paging(self):
        """20 封一页。打开第二页、过期和未领取的邮件分开计算。"""
        p=self.prepare()
        with closing(sqlite3.connect(self.db)) as db,db:
            db.executemany("INSERT INTO character_mail(character_id,sender,body,gold,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets) VALUES(1,'Dungeon',?,0,0,0,0,0,0,0,0,0,X'')",[(str(n),) for n in range(22)])
            db.execute("UPDATE character_mail SET created_at=unixepoch()-1296000 WHERE id=1")
        test_town_presence.TownPresence.select(self,p,0)
        for n,left in [(20,1),(1,0),(0,0)]:
            p.send(99,b"")
            k,op,data=p.receive()
            self.assertEqual((k,op,data[:6]),(0,97,struct.pack("<BBHH",0,1,left,n)))
            self.assertEqual(p.receive(),(1,99,struct.pack("<BH",1,left)))

    def test_destroy_full(self):
        """材料栏占满时仍扣除增幅费用，粉碎产物全部转寄，满包提取不丢附件。"""
        self.db=self.root/'characters.sqlite'
        p=self.seed([(0,i,27106,123,35,b'',0) for i in range(9,17)]+
                    [(0,i,3242,300,0,b'',0) for i in range(73,105)])
        with closing(sqlite3.connect(self.db)) as db,db:
            db.execute('INSERT INTO character_progress(character_id,gold) SELECT character_id,2000000 FROM characters')
            db.execute('UPDATE character_items SET attribute=16,enhance_type=1,enhance_value=300 WHERE slot BETWEEN 9 AND 16')
        test_town_presence.TownPresence.select(self,p,0)
        for slot in range(9,17):
            p.send(83,struct.pack('<BHIH',1,slot,27106,73))
            kind,op,data=p.receive()
            self.assertEqual((kind,op,data[0]),(1,83,1))
            self.assertEqual(p.receive()[:2],(0,14))
            self.assertEqual(p.receive(),(0,86,struct.pack('<BBHIB',1,data[10]==0,p.actor,27106,17 if data[10]==0 else 16)))
            if data[10]==0:
                continue
            self.assertEqual((data[10],data[14]),(3,0))
            with closing(sqlite3.connect(self.db)) as db:
                self.assertEqual(db.execute('SELECT gold FROM character_progress').fetchone(),(2000000-(slot-8)*99900,))
                self.assertEqual(db.execute('SELECT additional FROM character_items WHERE slot=73').fetchone(),(300-(slot-8)*17,))
                self.assertIsNone(db.execute('SELECT 1 FROM character_items WHERE slot=?',(slot,)).fetchone())
                rows=dict(db.execute('SELECT item_id,id FROM character_mail WHERE sender=?',('凯丽',)))
                self.assertTrue({3243,3244}<=rows.keys())
                p.send(98,struct.pack('<I',rows[3243]))
                self.assertEqual(p.receive(),(1,98,bytes([0,4])))
                self.assertEqual(db.execute('SELECT sum(claimed) FROM character_mail').fetchone(),(0,))
            return
        self.skipTest("本次实际抽签全部成功，没有粉碎")

    def test_windows(self):
        """在城镇点击邮箱，提取未净化装备后回信，取消一次，再实际发送。"""
        self.prepare().close()
        with closing(sqlite3.connect(self.db)) as db,db:
            db.execute("INSERT INTO character_mail(character_id,sender,body,gold,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets) VALUES(1,'乙方','短剑',500,27106,911,0,22,1,0,128,0,X'')")
        def press(k):
            """回放控件点击。"""
            return [dict(type="click",control=k)]
        wait=[dict(type="wait_server")]
        click=test_npc.click
        actions=test_npc.ENTER+click(583,270)+wait+[dict(type="checkpoint",name="mail")]
        actions+=click(160,217)+wait+[dict(type="checkpoint",name="read")]
        actions+=click(412,292)+wait+press("mail:reply")+click(175,330)
        actions+=[dict(type="text",text="邮件已收到")]+click(170,358)+[dict(type="text",text="500")]
        actions+=click(348,220)+[dict(type="checkpoint",name="send")]+press("mail:submit")
        actions+=press("mail:cancel")+press("mail:submit")+press("mail:accept")+wait
        points=self.ui(actions,"letters")[0]["checkpoints"]
        self.assertIn("mail:title",points["mail"]["control_names"])
        self.assertIn("mail:paper",points["read"]["control_names"])
        self.assertIn("mail:item",points["send"]["control_names"])
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT gold FROM character_progress WHERE character_id=1").fetchone(),(8875,))
            self.assertEqual(db.execute("SELECT additional,durability,enhance_type FROM character_items WHERE character_id=1 AND item_id=27106").fetchall(),[(911,22,128)])
            self.assertEqual(db.execute("SELECT body,gold,item_id,additional,durability,enhance_type FROM character_mail WHERE character_id=2").fetchall(),[("邮件已收到",500,27106,711,31,128)])

    def test_inbox_layout(self):
        """对照 9FDD94、9FDDAD 的五行和 9FD350 的层次，收件和保存页都用右侧滚动条。"""
        self.prepare().close()
        with closing(sqlite3.connect(self.db)) as db,db:
            db.executemany("INSERT INTO character_mail(character_id,sender,body,gold,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets,kept) VALUES(1,'乙方',?,?,?,1,0,0,0,0,0,0,X'',?)",
                           [('信件',0,0,0)]*4+[('',300,0,0),('',0,3171,0),('保存',0,0,1)])
        wait=dict(type='wait_server')
        from reference_mail_exe import OriginalMailRows
        from test_ui_runtime import png
        ref=OriginalMailRows()
        rows=ref.rows(78,199)
        self.assertEqual(len(rows),5)
        self.assertEqual(ref.paint(ref.children[0],False,True),rows[0])
        letter=rows[0]+[(84,205,29)]
        self.assertEqual(ref.paint(ref.children[0],True,False),letter)
        self.assertEqual(ref.paint(ref.children[0],True,True),letter+[(78,199,27)])
        def capture(name):
            """在同一帧时钟下保留光标进出邮件行的实际像素。"""
            return dict(type='checkpoint',name=name,screenshot=str((self.root/(name+'.png')).resolve()))
        events=test_npc.ENTER+test_npc.click(583,270)+[wait,capture('first'),
            test_npc.pointer(190,223),capture('hover'),test_npc.pointer(190,266),capture('out'),
            dict(type='pointer',x=190,y=223),dict(type='wheel',lines=-1),dict(type='checkpoint',name='last'),
            dict(type='click',control='mail:saved'),wait,dict(type='checkpoint',name='saved')]
        pts=self.ui(events,"mailbox")[0]["checkpoints"]
        def band(name):
            """只比较第一格左半边，排除光标精灵。"""
            return [line[78*3:160*3] for line in png(self.root/(name+'.png'))[2][199:239]]
        initial=band('first')
        self.assertNotEqual(initial,band('hover'))
        self.assertEqual(initial,band('out'))
        for name in ['first','last','saved']:
            point=pts[name]
            states=dict(zip(point['control_names'],point['ui']['states']))
            self.assertNotIn("mail:pages",states)
            self.assertNotIn("mail:row-bg:0",states)
            self.assertEqual(states["mail:scroll"]["position"],[297,199])
            for j,(base,socket) in enumerate(rows):
                self.assertEqual((base[2],socket[2]),(26,57))
                self.assertEqual(states[f"mail:slot:{j}"]["position"],list(base[:2]))
                self.assertEqual(states[f"mail:socket:{j}"]["position"],list(socket[:2]))
            self.assertNotIn("mail:slot:5",states)
            self.assertEqual(states['mail:from:0']['position'],[120,205])
        self.assertIn('mail:icon:0',pts['first']['control_names'])
        self.assertIn('mail:letter:1',pts['first']['control_names'])
        self.assertIn('mail:gold:1',pts['first']['control_names'])
        self.assertIn('mail:amount:1',pts['first']['control_names'])
        self.assertIn('mail:row:1',pts['last']['control_names'])
        self.assertNotIn('mail:row:6',pts['last']['control_names'])
        self.assertIn('mail:row:7',pts['saved']['control_names'])
        self.assertIn('mail:letter:0',pts['saved']['control_names'])
