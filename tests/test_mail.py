"""用两个临时角色互寄，直接核对频道的附件段、信件段和物品实例。"""
from viewport import INSET
from contextlib import closing
import mysql_database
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


class GuildDispatch(unittest.TestCase):
    """用固定原版客户端的实际写包顺序核对公会信与普通信。"""

    def test_native_dispatch(self):
        """9FF7F3 对公会编号和职级都复核一次，两个分支只改变首尾两个字段。"""
        from reference_mail_exe import OriginalGuildMail
        original = OriginalGuildMail()
        group = 0x11223344
        body = letter("g", body="集合")[:-4] + struct.pack("<I", group)
        for grade in (1, 2):
            self.assertEqual(original.send(group, grade), (97, body, None))
        for guild, grade in [(0, 1), (group, 0), (group, 3), (group, 4), (group, 5)]:
            self.assertEqual(original.send(guild, grade), (None, b"", 6585))
        self.assertEqual(original.send(group, 0, False), (97, letter("乙方", body="集合"), None))


class Mailbox(unittest.TestCase):
    """所有角色、库存和系统邮件只存在于本用例的临时数据库。"""
    setUp, tearDown = test_npc.NpcSession.setUp, test_npc.NpcSession.tearDown
    start, stop = test_npc.NpcSession.start, test_npc.NpcSession.stop
    peer, seed, ui = test_npc.NpcSession.peer, test_npc.NpcSession.seed, test_npc.NpcSession.ui

    def prepare(self):
        """预置稀有封装装备和材料。"""
        self.db = self.root / "characters.json"
        p = self.seed([(0,9,27106,711,31,b"",0), (0,73,3171,20,0,b"",0)])
        self.assertEqual(p.create("乙方")[0], bytes([1]))
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE character_items SET sealed=1,enhance_type=128 WHERE slot=9")
            db.execute("UPDATE character_progress SET gold=10000")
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
        self.assertEqual(p.mail_count,2)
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
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT gold FROM character_progress ORDER BY character_id").fetchall(),[(7475,),(10500,)])
            self.assertEqual(db.execute("SELECT character_id,item_id,additional,durability,sealed,enhance_type FROM character_items ORDER BY character_id,slot").fetchall(),
                             [(1,3171,16,0,0,0),(2,27106,711,31,1,128),(2,3171,4,0,0,0)])

    def test_carry_limit(self):
        """已持有的不同期限物品占用携带额度，超限时附件与金币都留在邮件中。"""
        p = self.seed([(0, 41, 1025, 7, 0, b"", 4102444800)])
        path = self.root / "characters.json"
        with closing(mysql_database.Session(path)) as db, db:
            db.executemany(
                "INSERT INTO character_mail(character_id,sender,body,gold,item_id,additional,attribute,"
                "durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets) "
                "VALUES(1,'Dungeon','',1,1025,?,0,0,0,0,0,0,X'')", [(1000,), (993,)])
            before = db.execute("SELECT gold FROM character_progress").fetchone()[0]
        test_town_presence.TownPresence.select(self, p, 0)
        p.send(99, b"")
        self.assertEqual(p.receive()[:2], (0, 97))
        self.assertEqual(p.receive(), (1, 99, b"\1\0\0"))
        p.send(98, struct.pack("<I", 1))
        self.assertEqual(p.receive(), (1, 98, bytes([0, 4])))
        key = struct.pack("<I", 2)
        p.send(98, key)
        for _ in range(2):
            self.assertEqual(p.receive()[:2], (0, 14))
        self.assertEqual(p.receive(), (1, 98, b"\1" + key))
        with closing(mysql_database.Session(path)) as db:
            self.assertEqual(db.execute("SELECT claimed FROM character_mail ORDER BY id").fetchall(), [(0,), (1,)])
            self.assertEqual(db.execute("SELECT gold FROM character_progress").fetchone(), (before + 1,))
            self.assertEqual(db.execute("SELECT additional FROM character_items ORDER BY slot").fetchall(),
                             [(7,), (993,)])

    def test_online_delivery(self):
        """两名角色同时在线。投递成功后直接通知收件人，开箱读取实际正文。"""
        sender = self.prepare()
        recipient = self.peer()
        recipient.roster()
        for index, peer in enumerate((sender, recipient)):
            test_town_presence.TownPresence.select(self, peer, index)
            self.assertEqual(peer.mail_count, 0)
        sender.send(97, letter("乙方", 1, body="在线收件"))
        self.assertEqual(sender.receive()[:2], (0, 14))
        self.assertEqual(sender.receive(), (1, 97, b"\1"))
        self.assertEqual(recipient.receive(), (0, 99, struct.pack("<h", 1)))
        recipient.send(99, b"")
        kind, opcode, data = recipient.receive()
        self.assertEqual((kind, opcode), (0, 97))
        self.assertIn(wire("在线收件"), data)
        self.assertEqual(recipient.receive(), (1, 99, b"\1\0\0"))

    def test_paging(self):
        """20 封一页。打开第二页、过期和未领取的邮件分开计算。"""
        p=self.prepare()
        with closing(mysql_database.Session(self.db)) as db,db:
            db.executemany("INSERT INTO character_mail(character_id,sender,body,gold,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets) VALUES(1,'Dungeon',?,0,0,0,0,0,0,0,0,0,X'')",[(str(n),) for n in range(22)])
            db.execute("UPDATE character_mail SET created_at=UNIX_TIMESTAMP()-1296000 WHERE id=1")
        test_town_presence.TownPresence.select(self,p,0)
        self.assertEqual(p.mail_count,21)
        for n,left in [(20,1),(1,0),(0,0)]:
            p.send(99,b"")
            k,op,data=p.receive()
            self.assertEqual((k,op,data[:6]),(0,97,struct.pack("<BBHH",0,1,left,n)))
            self.assertEqual(p.receive(),(1,99,struct.pack("<BH",1,left)))

    def test_destroy_full(self):
        """材料栏占满时仍扣除增幅费用，粉碎产物全部转寄，满包提取不丢附件。"""
        self.db=self.root/'characters.json'
        p=self.seed([(0,i,27106,123,35,b'',0) for i in range(9,17)]+
                    [(0,i,3242,300,0,b'',0) for i in range(73,105)])
        with closing(mysql_database.Session(self.db)) as db,db:
            db.execute('UPDATE character_progress SET gold=2000000')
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
            with closing(mysql_database.Session(self.db)) as db:
                self.assertEqual(db.execute('SELECT gold FROM character_progress').fetchone(),(2000000-(slot-8)*99900,))
                self.assertEqual(db.execute('SELECT additional FROM character_items WHERE slot=73').fetchone(),(300-(slot-8)*17,))
                self.assertIsNone(db.execute('SELECT 1 FROM character_items WHERE slot=?',(slot,)).fetchone())
                rows=dict(db.execute('SELECT item_id,id FROM character_mail WHERE sender=?',('凯丽',)))
                self.assertTrue({3243,3244}<=rows.keys())
                self.assertEqual(p.receive(),(0,99,struct.pack("<h",len(rows))))
                p.send(98,struct.pack('<I',rows[3243]))
                self.assertEqual(p.receive(),(1,98,bytes([0,4])))
                self.assertEqual(db.execute('SELECT sum(claimed) FROM character_mail').fetchone(),(0,))
            return
        self.skipTest("本次实际抽签全部成功，没有粉碎")

    def test_empty_inventory(self):
        """零金币、整个背包为空。右击首格、中部和末格都不应触发交易提示。"""
        self.seed([]).close()
        click = test_npc.click
        actions = test_npc.ENTER + click(583, 270) + [dict(type="wait_server")] + click(178, 180)
        for index, pos in enumerate([(348, 220), (405, 255), (555, 308)]):
            actions += test_npc.test_equipment.right_click(*pos)
            actions += [dict(type="checkpoint", name=str(index))]
        points = self.ui(actions, "empty_bag")[0]["checkpoints"]
        for point in points.values():
            names = point["control_names"]
            self.assertIn("mail:text", names)
            self.assertFalse(any(k.startswith("inventory:item:") for k in names))
            self.assertNotIn("mail:item", names)
            self.assertNotIn("hud:mail", names)
            self.assertIsNone(point["flow"]["modal"])

    def test_windows(self):
        """在城镇点击邮箱，提取未净化装备后回信，取消一次，再实际发送。"""
        self.prepare().close()
        with closing(mysql_database.Session(self.db)) as db,db:
            db.execute("INSERT INTO character_mail(character_id,sender,body,gold,item_id,additional,attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets) VALUES(1,'乙方','短剑',500,27106,911,0,22,1,0,128,0,X'')")
        def press(k):
            """回放控件点击。"""
            return [dict(type="click",control=k)]
        wait=[dict(type="wait_server")]
        click=test_npc.click
        actions=test_npc.ENTER+[dict(type="checkpoint",name="entry")]+click(281,424)+wait+[dict(type="checkpoint",name="mail")]
        actions+=click(160,217)+wait+[dict(type="checkpoint",name="read")]
        actions+=click(412,292)+wait+press("mail:reply")+click(175,228)
        actions+=[dict(type="text",text="邮件已收到")]+click(170,358)+[dict(type="text",text="500")]
        actions+=click(348,220)+[dict(type="checkpoint",name="click")]
        actions+=test_npc.test_equipment.right_click(410,255)+[dict(type="checkpoint",name="empty")]
        actions+=test_npc.test_equipment.right_click(348,220)+[dict(type="checkpoint",name="right")]
        for dest,label in [((240,300),"outside"),((285,360),"attached")]:
            actions+=click(348,220)[:2]+[test_npc.pointer(*dest),dict(type="mouse",down=False),dict(type="checkpoint",name=label)]
        actions+=click(285,360)+[dict(type="checkpoint",name="removed")]
        actions+=click(348,220)[:2]+[test_npc.pointer(285,360),dict(type="mouse",down=False)]
        actions+=[dict(type="checkpoint",name="send")]+press("mail:submit")
        actions+=press("mail:cancel")+press("mail:submit")+press("mail:accept")+wait
        points=self.ui(actions,"letters")[0]["checkpoints"]
        self.assertIn("mail:title",points["mail"]["control_names"])
        self.assertIn("mail:paper",points["read"]["control_names"])
        for key in ("entry","mail","read"):
            self.assertIn("hud:mail",points[key]["control_names"])
            index = points[key]["control_names"].index("hud:mail")
            self.assertEqual(points[key]["ui"]["states"][index]["position"], [271, 411])
        for key in ("click","empty","right","outside","removed"):
            self.assertNotIn("mail:item",points[key]["control_names"])
            self.assertNotIn("hud:mail",points[key]["control_names"])
            self.assertIsNone(points[key]["flow"]["modal"])
        self.assertIn("inventory:item:9", points["removed"]["control_names"])
        for key in ("attached","send"):
            self.assertNotIn("inventory:item:9", points[key]["control_names"])
            self.assertIn("mail:item",points[key]["control_names"])
        raw = (self.root/"DNF.cfg").read_text("utf-16")
        line = next(s for s in raw.splitlines() if s.startswith("LATEST SEND TO NAME="))
        saved = bytes.fromhex(line.split("=")[1])
        self.assertEqual(saved[:-1],"乙方".encode("utf-16-le")+bytes(636))
        self.assertEqual(saved[-1],sum(saved[:-1])%256)
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT gold FROM character_progress WHERE character_id=1").fetchone(),(8975,))
            self.assertEqual(db.execute("SELECT additional,durability,enhance_type FROM character_items WHERE character_id=1 AND item_id=27106").fetchall(),[(911,22,128)])
            self.assertEqual(db.execute("SELECT body,gold,item_id,additional,durability,enhance_type FROM character_mail WHERE character_id=2").fetchall(),[("邮件已收到",500,27106,711,31,128)])

    def recipient_rows(self, point):
        """只读取公共组合框最终登记的候选命中区。"""
        index = point["control_names"].index("mail:to")
        return [h["rect"] for h in point["ui"]["hits"]
                if h["control"] == index and h["action"]["type"] == "list_row"]

    def test_recipients(self):
        """十个历史姓名加首项，展开、关闭、手输和末行选择均走同一个组合框。"""
        self.prepare().close()
        names = ["收件人" + str(i) for i in range(10)]
        history = b"".join(name.encode("utf-16-le").ljust(64, b"\0") for name in names)
        cfg = "[ID test]\nLATEST SEND TO NAME=" + (history + bytes([sum(history) % 256])).hex()
        (self.root / "DNF.cfg").write_text(cfg, encoding="utf-16")
        click = test_npc.click
        arrow = click(296, 202)
        events = test_npc.ENTER + click(583, 270) + [dict(type="wait_server")] + click(178, 180)
        events += arrow + [dict(type="checkpoint", name="list"), dict(type="key", key="Escape"),
                           dict(type="checkpoint", name="closed")]
        events += arrow + click(151, 201) + [dict(type="text", text="乙方"), dict(type="checkpoint", name="typed")]
        events += arrow + click(161, 378) + [dict(type="checkpoint", name="selected")]
        events += arrow + click(165, 218) + [dict(type="checkpoint", name="denied")]
        points = self.ui(events, "recipients")[0]["checkpoints"]
        self.assertEqual(self.recipient_rows(points["list"]), [[131,212+16*i,174,16] for i in range(11)])
        for key, value in [("closed", ""), ("typed", "乙方"), ("selected", names[-1])]:
            point = points[key]
            self.assertEqual(self.recipient_rows(point), [])
            self.assertEqual(point["ui"]["states"][point["control_names"].index("mail:to")]["editor"]["text"], value)
        self.assertIsNotNone(points["denied"]["flow"]["modal"])

    def test_composer(self):
        """用原位置点击正文、下拉框和堆叠附件，核实首行、中文容量及确认框回填。"""
        from reference_mail_exe import OriginalMailRows
        ref=OriginalMailRows()
        origin,rows,gap=ref.compose(78,153)
        self.assertEqual((origin,rows,gap),([86,223],7,3))
        for x,y,inside in [(271,355,False),(272,348,True),(303,379,True),(304,379,False),(285,380,False)]:
            self.assertEqual(ref.attachment_hit(x,y),inside)
        self.prepare().close()
        history='乙方'.encode('utf-16le')+bytes(636)
        cfg='[ID test]\nLATEST SEND TO NAME='+(history+bytes([sum(history)%256])).hex()
        (self.root/'DNF.cfg').write_text(cfg,encoding='utf-16')
        click=test_npc.click
        def mark(label):
            """保留每次物理鼠标操作后的界面状态。"""
            return [dict(type='checkpoint',name=label)]
        events=test_npc.ENTER+click(583,270)+[dict(type='wait_server')]+click(178,180)+mark('initial')
        events+=click(296,202)+mark('list')+click(160,234)+mark('name')
        events+=click(109,269)+[dict(type='preedit',text='zhong'),dict(type='commit',text='中文')]
        events+=[dict(type='key',key='Enter'),dict(type='text',text='第二行')]+mark('body')
        events+=click(171,315)+[dict(type='text',text='末尾')]+mark('end')
        events+=[dict(type='key',key='SelectAll'),dict(type='text',text='甲'*127+'a乙')]+mark('limit')
        events+=click(446,195)+click(348,220)[:2]+[test_npc.pointer(285,360),dict(type='mouse',down=False)]+mark('quantity')
        events+=[dict(type='text',text='4'),dict(type='click',control='stack-number:ok')]+mark('placed')
        events+=[dict(type='click',control='mail:submit'),dict(type='click',control='mail:accept'),dict(type='wait_server')]
        pts=self.ui(events,'compose')[0]['checkpoints']
        def state(point,control):
            """从回放取实际控件和编辑缓冲。"""
            p=pts[point]
            return p['ui']['states'][p['control_names'].index(control)]
        self.assertEqual(state('initial','mail:text')['position'],origin)
        for key, label in [('to','收件人:'),('gold','发送金额:'),('balance','余额:'),('fee','金额:')]:
            self.assertEqual(state('initial','mail:label:'+key)['text'], label)
        self.assertEqual(state('initial','mail:length')['text'],'(91/255)')
        self.assertTrue(state('initial','mail:submit')['disabled'])
        self.assertEqual([item['text'] for item in state('list','mail:to')['items']], ['全体公会成员', '乙方'])
        self.assertEqual(self.recipient_rows(pts['list']), [[131,212,174,16], [131,228,174,16]])
        self.assertEqual(self.recipient_rows(pts['name']), [])
        self.assertEqual(state('name','mail:to')['editor']['text'],'乙方')
        self.assertEqual(state('body','mail:text')['editor']['text'],'中文\n第二行')
        self.assertEqual(state('end','mail:text')['editor']['text'],'中文\n第二行末尾')
        self.assertEqual(state('limit','mail:length')['text'],'(255/255)')
        self.assertIn('stack-number:panel',pts['quantity']['control_names'])
        self.assertEqual(state('placed','mail:fee')['text'],'1,000')
        self.assertEqual(state('placed','mail:balance')['text'],'9,000')
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT item_id,additional,body FROM character_mail WHERE character_id=2').fetchone(),(3171,4,'甲'*127+'a'))
            self.assertEqual(db.execute('SELECT additional FROM character_items WHERE slot=73').fetchone(),(16,))

    def test_guild_mail_window(self):
        """用收件人首项群发，手续费、余额、禁用槽位和实际送达共用原角色的公会。"""
        self.prepare().close()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE character_progress SET gold=120000')
            db.execute("INSERT INTO guilds(guild_id,name) VALUES(8,'同盟')")
            db.execute("INSERT INTO guild_state(guild_id,master) VALUES(8,1)")
            db.execute("INSERT INTO guild_members VALUES(1,8,1),(2,8,0)")
        click = test_npc.click
        events = test_npc.ENTER + click(583,270) + [dict(type='wait_server')] + click(178,180)
        events += click(165,356) + [dict(type='text', text='1234')]
        events += click(296,202) + click(160,218) + click(109,269)
        events += [dict(type='text', text='集合'), dict(type='checkpoint', name='group'),
                   dict(type='click', control='mail:submit'), dict(type='wait_server')]
        point = self.ui(events, 'guild_mail')[0]['checkpoints']['group']

        def state(name):
            """从真实控件名取回寄信页文本和禁用状态。"""
            return point['ui']['states'][point['control_names'].index('mail:' + name)]

        self.assertEqual(state('to')['editor']['text'], '全体公会成员')
        self.assertEqual(state('gold')['editor']['text'], '')
        self.assertTrue(state('gold')['disabled'])
        self.assertTrue(state('extract')['disabled'])
        self.assertFalse(state('submit')['disabled'])
        self.assertEqual(state('fee')['text'], '50,000')
        self.assertEqual(state('balance')['text'], '70,000')
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT character_id,sender,body,gold,item_id FROM character_mail').fetchall(),
                             [(2,'装扮甲','集合',0,0)])
            self.assertEqual(db.execute('SELECT gold FROM character_progress WHERE character_id=1').fetchone(), (70000,))

    def test_inbox_layout(self):
        """对照 9FDD94、9FDDAD 的五行和 9FD350 的层次，收件和保存页都用右侧滚动条。"""
        self.prepare().close()
        with closing(mysql_database.Session(self.db)) as db,db:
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
            return [line[(78+INSET)*3:(160+INSET)*3] for line in png(self.root/(name+'.png'))[2][199:239]]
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
