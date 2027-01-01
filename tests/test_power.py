"""隔离频道、临时公会与真实材料表，核对博肯和两方势力的处理。"""
from contextlib import closing
import mysql_database
import struct
import unittest

import test_npc
import test_town_presence
from test_town_presence import walk,enter_street


class GuildServices(unittest.TestCase):
    """复用真实选角和公会登记，只有测试夹具可设置尚未开战的公会点数。"""
    setUp,tearDown=test_npc.NpcSession.setUp,test_npc.NpcSession.tearDown
    start,stop=test_npc.NpcSession.start,test_npc.NpcSession.stop
    peer,seed,ui=test_npc.NpcSession.peer,test_npc.NpcSession.seed,test_npc.NpcSession.ui

    def prepare(self, cleared=False):
        """发送登记命令，获得会长身份和分为两堆的势力战券。"""
        self.db=self.root/'characters.json'
        p=self.seed([(0,73,3261,2000,0,b'',0),(0,74,3261,1500,0,b'',0)])
        with closing(mysql_database.Session(self.db)) as db,db:
            db.execute("UPDATE character_progress SET gold=3000000 WHERE character_id=1")
            if cleared:
                db.execute('INSERT INTO dungeon_permissions SELECT character_id,2,1 FROM characters')
        if cleared:
            from test_pvp import request, until
            selected = request(p,4,b'\0')
            self.assertEqual(selected[0],1)
            p.actor = struct.unpack_from('<H',selected,9)[0]
            p.read_player_sync()
            p.send(37,test_town_presence.position(474,234,speed=0))
            until(p,0,24)
        else:
            test_town_presence.TownPresence.select(self,p,0)
        for op in [241,242]:
            p.send(op,b'')
            self.assertEqual(p.receive(),(1,op,bytes([0,100])))
        p.send(168,b'')
        name = b'Citris'
        p.send(166, struct.pack('<I', len(name)) + name)
        self.assertEqual(p.receive(), (1, 166, bytes([1])))
        p.send(71,b'')
        self.assertEqual(p.receive(),(1,71,b'\x01'))
        for n in [71,14,2,139,70]:
            self.assertEqual(p.receive()[:2],(0,n))
        self.assertEqual(p.receive()[:2], (1,70))
        return p

    def test_agit(self):
        """核对等级、身份、过期、缺钱回滚、跨堆扣除、通知、重复创建与删除。"""
        p=self.prepare()
        def call(op,code=None,raw=b''):
            """命令回复先于库存和公会资料。"""
            p.send(op,raw)
            self.assertEqual(p.receive(),(1,op,bytes([1] if code is None else [0,code])))
        with closing(mysql_database.Session(self.db)) as db:
            call(241,1,b'\x01')
            call(241,181)
            with db:
                db.execute("UPDATE guild_state SET level=5")
                db.execute("UPDATE guild_members SET grade=2")
            call(241,36)
            with db:
                db.execute("UPDATE guild_members SET grade=1")
            call(241,178)
            with db:
                db.execute("INSERT INTO guild_power(guild_id,points) VALUES(1,6001)")
                db.execute("UPDATE character_items SET expires_at=1 WHERE slot=74")
            call(241,184)
            with db:
                db.execute("UPDATE character_items SET expires_at=0 WHERE slot=74")
                db.execute("UPDATE character_progress SET gold=1999999")
            call(241,185)
            self.assertEqual(db.execute("SELECT sum(additional) FROM character_items WHERE item_id=3261").fetchone(),(3500,))
            self.assertEqual(db.execute("SELECT points FROM guild_power").fetchone(),(6001,))
            with db:
                db.execute("UPDATE character_progress SET gold=2000001")
            call(241)
            self.assertEqual(p.receive(),(0,203,b''))
            self.assertEqual(p.receive()[:2],(0,14))
            k,op,b=p.receive()
            self.assertEqual((k,op,b[-6:]),(0,70,bytes([0,1,0,0,0,0])))
            call(241,179)
            self.assertEqual(db.execute("SELECT gold FROM character_progress").fetchone(),(1,))
            self.assertEqual(db.execute("SELECT points FROM guild_power").fetchone(),(1,))
            self.assertEqual(db.execute("SELECT stage FROM guild_agit").fetchone(),(1,))
            self.assertFalse(db.execute("SELECT 1 FROM character_items WHERE item_id=3261").fetchall())
            call(242)
            self.assertEqual(p.receive(),(0,204,b''))
            self.assertEqual(p.receive()[2][-6:],bytes(6))
            call(242,180)
            self.assertFalse(db.execute("SELECT 1 FROM guild_agit").fetchall())

    def test_guild_scope(self):
        """两个公会进入同一张地图，只有同公会成员收到身份、位置和删除通知。"""
        a=self.peer()
        a.roster()
        for name in ['会长甲','会长乙','会员丙']:
            self.assertEqual(a.create(name)[0],b'\x01')
        b,c=self.peer(),self.peer()
        b.roster()
        c.roster()
        with closing(mysql_database.Session(self.root/'characters.json')) as db,db:
            db.execute("INSERT INTO guilds(guild_id,name) VALUES(1,'One'),(2,'Two')")
            db.execute("INSERT INTO guild_state(guild_id,master,level) VALUES(1,1,5),(2,2,5)")
            db.execute("INSERT INTO guild_members VALUES(1,1,1),(2,2,1),(3,1,4)")
            db.execute("INSERT INTO guild_agit VALUES(1,1),(2,1)")
        def row(peer):
            """两个公会的地图、区域、位置完全相同。"""
            return struct.pack('<HBBHHBB',peer.actor,8,0,45,249,5,3)
        for i,p in enumerate([a,b,c]):
            p.send(4,bytes([i]))
            kind,op,selection=p.receive()
            self.assertEqual((kind,op,selection[0]),(1,4,1))
            p.actor=struct.unpack_from('<H',selection,9)[0]
            p.read_player_sync()
            self.assertEqual(p.receive(),(0,139,bytes([4 if i==2 else 1])))
            self.assertEqual(p.receive()[:2],(0,70))
            p.send(37,test_town_presence.position(474,234,speed=0))
            for code in [3,12,23,24]:
                self.assertEqual(p.receive()[:2],(0,code))
            self.assertEqual(p.receive()[:2],(1,70))
            if p==c:
                self.assertEqual(a.receive()[:2],(0,64))
                self.assertEqual(a.receive()[:2],(1,70))
            p.send(37,test_town_presence.position(872,226))
            p.send(38,row(p)[2:-1])
            self.assertEqual(p.receive(),(1,38,bytes(2)))
            if p==c:
                for peer in [c,a]:
                    for op in [2,3]:
                        self.assertEqual(peer.receive()[:2],(0,op))
                self.assertEqual(a.receive(),(0,23,row(c)))
            self.assertEqual(p.receive(),(0,23,row(p)))
            others=[row(a)] if p==c else []
            self.assertEqual(p.receive(),(0,24,test_town_presence.users(row(p),*others)))
        a.send(242,b'')
        for op in (242,204,70):
            self.assertEqual(a.receive()[:2],(int(op==242),op))
        for op in (204,139,70):
            self.assertEqual(c.receive()[:2],(0,op))
        # 删除时处于大厅，无需移动到门，但不得自行改落点。
        exit_row=test_town_presence.area(c.actor,1,474,336)
        c.send(38,test_town_presence.area(c.actor,1,473,336)[2:-1])
        self.assertEqual(c.receive(),(1,38,bytes([0,1])))
        c.send(38,exit_row[2:-1])
        self.assertEqual(c.receive(),(1,38,bytes(2)))
        self.assertEqual(c.receive(),(0,23,exit_row))
        self.assertEqual(c.receive(),(0,24,test_town_presence.users(exit_row)))
        b.send(38,row(b)[2:-1])
        self.assertEqual(b.receive(),(1,38,bytes([0,1])))

    def test_gate(self):
        """从赛利亚房间进入本公会基地，拒绝伪造坐标，基地删除后仍能原路返回。"""
        p=self.prepare()
        def travel(gate,town,area,x,y,ok):
            """用真实移动和换区请求，检查回执、个人位置、同区列表。"""
            p.send(37,test_town_presence.position(*gate))
            row=struct.pack('<HBBHHBB',p.actor,town,area,x,y,5,3)
            p.send(38,row[2:-1])
            self.assertEqual(p.receive(),(1,38,bytes([0,int(not ok)])))
            if ok:
                self.assertEqual(p.receive(),(0,23,row))
                self.assertEqual(p.receive(),(0,24,test_town_presence.users(row)))
        with closing(mysql_database.Session(self.db)) as db:
            travel((872,226),8,0,45,249,False)
            with db:
                db.execute("INSERT INTO guild_agit VALUES(1,1)")
            travel((872,226),8,0,46,249,False)
            travel((872,226),8,0,45,249,True)
            # 宽屏 GuildAgit_S.map 首门为 [34,229,4,40]，原图门中心横坐标 23 已在门外。
            travel((23,249),1,1,872,226,False)
            travel((36,249),2,0,872,226,False)
            with db:
                db.execute("DELETE FROM guild_agit")
            travel((36,249),1,1,872,226,True)
            travel((872,226),8,0,45,249,False)

    def setup_master(self, base=False):
        """离屏客户端走原始按键路线，账号内只预置公会和通行资格。"""
        self.db=self.root/'characters.json'
        self.seed([(0,73,3261,3500,0,b'',0)]).close()
        with closing(mysql_database.Session(self.db)) as db,db:
            db.execute("INSERT INTO guilds(guild_id,name) VALUES(1,'Citris')")
            db.execute("INSERT INTO guild_state(guild_id,master,level) VALUES(1,1,5)")
            db.execute("INSERT INTO guild_members VALUES(1,1,1)")
            db.execute("INSERT INTO guild_power(guild_id,points) VALUES(1,6001)")
            db.execute("UPDATE character_progress SET gold=3000000 WHERE character_id=1")
            db.execute("INSERT IGNORE INTO character_completed_quests(character_id,quest_id) VALUES(1,101)")
            if base:
                db.execute("INSERT INTO guild_agit VALUES(1,1)")
            else:
                db.execute("INSERT INTO character_area SELECT character_id,2,0,474,234,5 FROM characters")
                db.execute("INSERT INTO dungeon_permissions SELECT character_id,2,1 FROM characters")
                db.execute("UPDATE characters SET level=20")

    def test_gate_ui(self):
        """开门附件、换区和原路返回同时走真实地图渲染及移动。"""
        self.setup_master(True)
        events=test_npc.ENTER+walk('Right',2300)+[dict(type='tick',milliseconds=6000),
                dict(type='checkpoint',name='inside')]+walk('Left',450)+[dict(type='tick',milliseconds=6000)]
        r=self.ui(events,'agit')[0]
        inner=r['checkpoints']['inside']['town']['entry']
        origin=r['town']['entry']
        self.assertEqual((inner['town'],inner['area'],origin['town'],origin['area']),(8,0,1,1))

    def test_birken_ui(self):
        """通过博肯实际菜单创建，取消第一次删除，再按原确认词删除。"""
        self.setup_master()
        def hit(name):
            """使用真实窗口的控件点击。"""
            return [dict(type='click',control=name)]
        events=test_npc.ENTER+enter_street()+walk('Down',550)+walk('Left',1300)+walk('Down',640)
        events+=[dict(type='tick',milliseconds=6000)]+walk('Down',650)+walk('Right',3100)
        events+=walk('Down',1400)+[dict(type='tick',milliseconds=6000)]+walk('Down',600)+walk('Right',5200)
        npc=test_npc.click(404,217)
        events+=npc+hit('npc:create-agit')+hit('service:accept')+[dict(type='wait_server')]
        events+=test_npc.click(320,267)+npc+[dict(type='checkpoint',name='created')]
        remove=hit('npc:delete-agit')+hit('service:accept')
        events+=remove+hit('service:cancel')+npc+remove+hit('service:input')
        events+=[dict(type='text',text='立即删除')]+hit('service:accept')+[dict(type='wait_server')]+npc
        report=self.ui(events,'birken')[0]
        self.assertIn('npc:delete-agit',report['checkpoints']['created']['control_names'])
        self.assertIn('npc:create-agit',report['control_names'])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT points FROM guild_power").fetchone(),(1,))
            self.assertEqual(db.execute("SELECT gold FROM character_progress").fetchone(),(1000000,))
            self.assertFalse(db.execute("SELECT 1 FROM guild_agit").fetchall())

    def test_power_ui(self):
        """在维尔处先取消再选第二方，确认脚本按钮、通知及键入退出。"""
        self.setup_master()
        def hit(name):
            """以控件名点击真实窗口。"""
            return [dict(type='click',control=name)]
        events=test_npc.ENTER+enter_street()+walk('Down',550)+walk('Left',1300)+walk('Down',640)
        events+=[dict(type='tick',milliseconds=6000)]+walk('Down',650)+walk('Right',6100)
        enter=test_npc.click(225,218)+hit('npc:power')
        events+=enter+hit('service:cancel button')+enter+test_npc.click(379,314)
        events+=[dict(type='checkpoint',name='choice')]+hit('service:confirm button')+[dict(type='wait_server')]
        events+=test_npc.click(456,216)+[dict(type='checkpoint',name='joined')]+hit('npc:power')
        events+=hit('service:input')+[dict(type='text',text='确认退出')]+hit('service:accept')+[dict(type='wait_server')]
        points=self.ui(events,'power')[0]['checkpoints']
        self.assertIn('service:power radio',points['choice']['control_names'])
        labels=dict(zip(points['choice']['control_names'],points['choice']['ui']['states']))
        for key,word in [('confirm','确认'),('cancel','取消')]:
            self.assertEqual(labels[f'service:{key} button']['text'],word)
        self.assertIn('npc:power-war',points['joined']['control_names'])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT power,seceded_at IS NOT NULL FROM guild_power").fetchone(),(0,1))

    def test_power(self):
        """势力选择只接受 1、2，已申请时不可换边，退出后保留等待期。"""
        p=self.prepare()
        def join(n,code):
            """验证申请的失败和成功返回字节。"""
            p.send(187,bytes([n]))
            self.assertEqual(p.receive(),(1,187,bytes([int(code in (3,4)),code])))
        def identity(side):
            """申请和退出会先更新本人公开身份，再推送公会快照。"""
            self.assertEqual(p.receive()[:2],(0,2))
            kind,opcode,body=p.receive()
            self.assertEqual((kind,opcode,body[-6]),(0,70,side))

        join(3,1)
        join(1,34)
        with closing(mysql_database.Session(self.db)) as db:
            with db:
                db.execute("UPDATE guild_state SET level=1")
            join(1,1)
            with db:
                db.execute("INSERT IGNORE INTO character_completed_quests(character_id,quest_id) VALUES(1,101)")
            join(1,3)
            identity(3)
            join(2,129)
            p.send(188,b'')
            self.assertEqual(p.receive(),(1,188,b'\x01'))
            identity(0)
            join(2,127)
            with db:
                db.execute("UPDATE guild_power SET seceded_at=1")
            join(2,4)
            identity(4)
            self.assertEqual(db.execute("SELECT power FROM guild_power").fetchone(),(4,))

    def test_donation_and_power_gate(self):
        """捐赠用公会余额，南部溪谷只查本人的战点和上届正式势力，两个账户不混用。"""
        from test_pvp import request, until
        p = self.prepare(cleared=True)
        with closing(mysql_database.Session(self.db)) as db:
            def donate(quote, result):
                """项目扩展提交携带确认过的余额，失败没有库存和公会通知。"""
                self.assertEqual(request(p, 65531, struct.pack('<I', quote)), result)

            def saved():
                """两个余额与 GSP 一次核对，防止捐赠重放或越级。"""
                return db.execute('SELECT points,experience,skill_points FROM guild_power '
                                  'JOIN guild_state USING(guild_id)').fetchone()

            with db:
                db.execute('INSERT IGNORE INTO guild_power(guild_id) VALUES(1)')
                db.execute('UPDATE guild_power SET points=4')
                db.execute('UPDATE guild_state SET experience=1191,skill_points=0')
                db.execute('UPDATE guild_members SET grade=2')
            donate(4, bytes([0,36]))
            with db:
                db.execute('UPDATE guild_members SET grade=1')
            donate(0, bytes([0,183]))
            donate(3, bytes([0,183]))
            donate(4, bytes([0,1]))
            self.assertEqual(saved(), (4,1191,0))
            with db:
                db.execute('UPDATE guild_state SET experience=1190')
            donate(4, b'\1')
            until(p, 0, 70)
            donate(4, bytes([0,183]))
            self.assertEqual(saved(), (0,1350,0))

            def transfer(at, town, area, x, y, code=0):
                """核实未获准时保留上一条街道，获准时返回原地图的入口中心。"""
                p.send(37, test_town_presence.position(*at))
                self.assertEqual(request(p,38,struct.pack('<BBHHB',town,area,x,y,5)),bytes([0,code]))
                if not code:
                    until(p,0,24)

            with db:
                db.execute("INSERT INTO power_war_ranking VALUES(1,1,0,0,0,X'00')")
                db.execute('INSERT INTO character_power(character_id,points) VALUES(1,9)')
                db.execute('UPDATE guild_power SET power=3,points=999')
            transfer((474,326),1,0,785,158)
            transfer((13,252),2,1,3787,277)
            transfer((16,270),2,7,1113,235,0xbb)
            with db:
                db.execute('UPDATE guild_power SET power=2')
            transfer((16,270),2,7,1113,235,0xbb)
            with db:
                db.execute('UPDATE guild_power SET power=1')
            transfer((16,270),2,7,1113,235,0xb2)
            with db:
                db.execute('UPDATE character_power SET points=10')
            transfer((16,270),2,7,1113,235)
            self.assertEqual(db.execute('SELECT points FROM character_power').fetchone(), (10,))
            self.assertEqual(saved(), (999,1350,0))
