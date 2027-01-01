"""用隔离账号验证赛丽亚商城逐件扣款、发放和跨角色领取。"""
from contextlib import closing
import json
import mysql_database
import struct
import unittest
import test_npc
from test_mail import wire
import test_town_presence


class CashMaterials(unittest.TestCase):
    """核对离线词条和本机同版本的汉化表。"""

    def test_native_tables(self):
        """从原指令和只读表核对动作、物品格、图像数字及带孔销售行入口。"""
        import hashlib
        from exe_disasm import ROOT, load_pe
        raw, _, _, offset = load_pe(ROOT/'raw-exe/DNF.exe')
        self.assertEqual(hashlib.sha256(raw).hexdigest(),
                         '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a')

        def read(address, fmt):
            """按虚拟地址取对应宽度的字段。"""
            return struct.unpack_from('<'+fmt, raw, offset(address))

        self.assertEqual(read(0xEBF698, '18i'), (8,-50,0, 3,0,0, 1,-35,0, 12,-20,0, 4,-35,0, 2,0,0))
        self.assertEqual(read(0xEBF8F8, '42i'), tuple(n for i in range(21) for n in (411+30*(i%7), 295+30*(i//7))))
        for va, value in [(0xA95125, 2000), (0xA9512C, 1000), (0xA95195, 2000), (0xA9519C, 1000)]:
            self.assertEqual(read(va, 'BI'), (0xBB, value))
        self.assertEqual(read(0xA8B1BA, 'BB'), (0x6A, 102))
        self.assertEqual(read(0xA84364, 'BB'), (0x6A, 10))
        self.assertEqual(read(0xA85FF6, '4B'), (0x6A, 2, 0x6A, 28))
        self.assertEqual(read(0xA894EE, '5BI'), (0x6A, 2, 0x6A, 255, 0x68, 0xEB5920))
        start = offset(0xEB5920)
        name = raw[start:start+128].decode('utf-16le', errors='replace').split('\0')[0]
        self.assertEqual(name.lower().replace('\\','/'), 'interface/digit/small_nonstroke.img')
        self.assertEqual(read(0xA8B623, 'BB'), (0x6A, 4))
        for code, string in [(1, 264), (20, 253)]:
            target, = read(0xA88398 + (code - 1) * 4, 'I')
            self.assertEqual(read(target, 'BI'), (0x68, string))
        for va, target in [(0x8DE0A0, 0x8CFD70), (0xA8B62A, 0xA8A750)]:
            self.assertEqual(read(va, 'Bi'), (0xE8, target-va-5))

    def test_language(self):
        """既校验原始资源标识，也比较运行时使用的完整键和前后缀映射。"""
        from cash_shop_language import ROOT, language, load_sources
        expected, resource = language(load_sources()['client'])
        self.assertEqual(list(resource), [10, 205, 1033])
        actual = json.loads((ROOT / 'dnf-client/native/cash-shop-zh.json').read_bytes())
        for kind in ('exact', 'prefixes', 'suffixes', 'previews'):
            self.assertTrue(expected[kind] == actual[kind], kind)


class CashShop(unittest.TestCase):
    """复用临时频道和真实城镇会话。"""
    setUp, tearDown = test_npc.NpcSession.setUp, test_npc.NpcSession.tearDown
    start, stop = test_npc.NpcSession.start, test_npc.NpcSession.stop
    peer, seed, ui = test_npc.NpcSession.peer, test_npc.NpcSession.seed, test_npc.NpcSession.ui

    def prepare(self):
        """仅对本次建角的临时账号注入测试余额。"""
        self.db=self.root/'characters.json'
        p=self.seed([])
        self.assertEqual(p.create("乙方")[0],b'\1')
        with closing(mysql_database.Session(self.db)) as db,db:
            db.execute("REPLACE INTO account_currency(account_id,cera) SELECT account_id,50000 FROM characters")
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
        with closing(mysql_database.Session(self.db)) as db,db:
            self.assertEqual(db.execute('SELECT revival_coins,cargo_capacity FROM character_progress WHERE character_id=1').fetchone(),(10,24))
            # MySQL 的 / 返回小数。直接校验秒数，保留发货与入库之间原有的五秒误差。
            item, durability, seconds = db.execute(
                'SELECT item_id,durability,expires_at-acquired_at FROM character_items WHERE space=1').fetchone()
            self.assertEqual((item, durability), (39000, 0))
            self.assertIn(seconds, range(7 * 86400 - 5, 7 * 86400 + 1))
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
        with closing(mysql_database.Session(self.db)) as db:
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
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT revival_coins FROM character_progress WHERE character_id=2').fetchone(),(10,))
        p.close()

    def test_socket_purchase(self):
        """期限行决定孔位和价格，重登后以真实 214 在第二孔镶嵌红色徽章。"""
        p = self.prepare()
        test_town_presence.TownPresence.select(self, p, 0)
        self.buy(p, 120002, option=0, period=1, error=1)
        notes = self.buy(p, 120002, option=0, period=4)
        holes = struct.pack('<HIHI', 1, 0, 1, 0).ljust(30, b'\0')
        self.assertEqual(notes[0][0], 14)
        self.assertEqual(notes[0][1][-30:], holes)
        self.assertEqual(notes[-1], (53, struct.pack('<BI', 1, 46920)))
        self.assertEqual(self.buy(p, 120000, option=1, period=1)[0][1][-30:], bytes(30))
        p.close()
        with closing(mysql_database.Session(self.db)) as db, db:
            self.assertEqual(db.execute('SELECT avatar_sockets,expires_at FROM character_items WHERE space=1 AND slot=0').fetchone(), (holes, 0))
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability,avatar_sockets,expires_at) VALUES(1,0,169,2050,2,0,?,0)', (b'',))
        p = self.peer()
        p.roster()
        test_town_presence.TownPresence.select(self, p, 0)
        p.send(214, struct.pack('<HIBHIB', 0, 39000, 1, 169, 2050, 1))
        self.assertEqual(p.receive(), (1, 214, struct.pack('<BBHI', 1, 1, 169, 1)))
        final = struct.pack('<HIHI', 1, 0, 1, 2050).ljust(30, b'\0')
        self.assertEqual(p.receive()[2][-30:], final)
        p.close()
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT avatar_sockets FROM character_items WHERE space=1 AND slot=0').fetchone(), (final,))

    def test_socket_gift(self):
        """核对邮件列表、提取通知与收件人的装扮实例。"""
        p = self.prepare()
        test_town_presence.TownPresence.select(self, p, 0)
        self.buy(p, 120002, '乙方', option=1, period=4)
        p.close()
        p = self.peer()
        p.roster()
        test_town_presence.TownPresence.select(self, p, 1)
        holes = struct.pack('<HIHI', 1, 0, 1, 0).ljust(30, b'\0')
        p.send(99, b'')
        self.assertIn(struct.pack('<I', 30) + holes, p.receive()[2])
        self.assertEqual(p.receive(), (1, 99, bytes([1, 0, 0])))
        key = struct.pack('<I', 1)
        p.send(98, key)
        self.assertEqual(p.receive()[2][-30:], holes)
        self.assertEqual(p.receive(), (1, 98, b'\1'+key))
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT durability,avatar_sockets,expires_at FROM character_items WHERE character_id=2 AND space=1').fetchone(), (1, holes, 0))
        p.close()

    def test_new_avatar_instances(self):
        """不带商城货号的普通取得也应生成本件孔位，不能顺带改写背包中的旧物品。"""
        p = self.prepare()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability,avatar_sockets,expires_at) VALUES(1,1,0,39000,0,0,?,0)', (bytes(30),))
        test_town_presence.TownPresence.select(self, p, 0)
        for i, (item, masks) in enumerate([(39000, (1, 1)), (40681, (16, 4, 4))], 1):
            p.send(0xfffd, struct.pack('<IH', item, 1))
            self.assertEqual(p.receive(), (1, 0xfffd, b'\1'))
            kind, op, data = p.receive()
            self.assertEqual((kind, op), (0, 14))
            self.assertEqual(struct.unpack_from('<BHHI', data), (1, 1, i, item))
            self.assertEqual(data[-30:], b''.join(struct.pack('<HI', m, 0) for m in masks).ljust(30, b'\0'))
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT avatar_sockets FROM character_items WHERE space=1 AND slot=0').fetchone(), (bytes(30),))
        p.close()

    def test_avatar_gift(self):
        """邮件 97 需要三十字节孔位。提取保持购买期限和选择属性，过期的附件仅保留正文。"""
        p=self.prepare()
        test_town_presence.TownPresence.select(self,p,0)
        for i in range(2):
            self.buy(p,120000,'乙方',option=i,period=1)
        p.close()
        with closing(mysql_database.Session(self.db)) as db,db:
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
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT item_id,durability,expires_at FROM character_items WHERE character_id=2 AND space=1").fetchall(),[(39000,1,deadline)])
        p.close()

    def test_basket(self):
        """商品逐条应答，第一件成功，第二件余额不足时不撤销第一件。"""
        p=self.prepare()
        with closing(mysql_database.Session(self.db)) as db,db:
            db.execute('UPDATE account_currency SET cera=1400')
        test_town_presence.TownPresence.select(self,p,0)
        p.send(67,b'\0\2'+struct.pack('<BBBIBB',0,255,255,100001,0,0)*2)
        for op in [14,53]:
            self.assertEqual(p.receive()[:2],(0,op))
        self.assertEqual(p.receive(),(1,67,struct.pack('<BBIIIIIH',1,0,1,100001,1,2,0xffffffff,0)))
        self.assertEqual(p.receive(),(1,67,struct.pack('<BBBIIIII',0,11,0,1,100001,2,2,0xffffffff)))
        p.close()

    def test_nested_package_delivery(self):
        """对照原始主包、子包、逐件通知、67 奖励回包和最终落库，不根据宣传文案猜测奖励。"""
        from test_cash_shop_packages import cash_packages
        packages = cash_packages()
        p = self.prepare()
        test_town_presence.TownPresence.select(self, p, 0)
        received = []
        balance = 50000
        for goods in (80001044, 80001089):
            package = packages[goods]
            balance -= package.price
            p.send(67, b'\0\1' + struct.pack('<BBBIBB', 0, 255, 255, goods, 0, 0))
            for item, count in package.rewards:
                kind, op, body = p.receive()
                self.assertEqual((kind, op), (0, 14))
                self.assertEqual(struct.unpack_from('<BHHI', body), (1, count, len(received), item))
                received.append((1, item))
            self.assertEqual(p.receive(), (0, 53, struct.pack('<BI', 1, balance)))
            kind, op, reply = p.receive()
            self.assertEqual((kind, op), (1, 67))
            self.assertEqual(struct.unpack_from('<BBIIIIIH', reply),
                             (1, 0, 4, goods, 1, 1, 0xffffffff, len(package.rewards)))
            self.assertEqual(tuple(struct.iter_unpack('<II', reply[24:-8])), package.rewards)
            self.assertEqual(reply[-8:], struct.pack('<II', 0xffffffff, 0))
        p.close()
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT space,item_id FROM character_items '
                                        'WHERE character_id=1 ORDER BY space,slot').fetchall(), received)
            self.assertEqual(db.execute('SELECT cera FROM account_currency').fetchone(), (balance,))

    def test_product_hover(self):
        """六类商品、购物篮、结算与选装扮共用 42 号窗，只有礼包卡片显示预览附窗。"""
        self.prepare().close()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE characters SET job=2')
        click = test_npc.click

        def hover(name, x=32, y=186):
            """移动到实际图标，记录当帧的悬停对象和说明。"""
            return [test_npc.pointer(x, y), dict(type='checkpoint', name=name)]

        events = test_npc.ENTER + click(370, 206) + [dict(type='click', control='npc:cash')]
        events += hover('coin') + hover('edge', 49, 204) + hover('outside', 50, 204)
        events += click(96, 111) + hover('item') + hover('kit', 222, 188)
        events += click(160, 112) + hover('premium') + click(235, 18) + hover('pet')
        events += click(101, 114) + hover('food') + click(38, 17) + hover('avatar')
        events += click(318, 16) + hover('package') + click(160, 188) + hover('basket', 430, 100)
        events += hover('again') + click(160, 224) + hover('part', 180, 85)
        events += hover('covered') + [dict(type='key', key='Escape')]
        events += click(126, 18) + hover('coin2') + click(160, 224) + hover('bill', 96, 133)
        pts = self.ui(events, 'product-hover')[0]['checkpoints']

        def info(name):
            """预览没有背包实例或已选属性，商品说明应以预览上下文生成。"""
            self.assertEqual(pts[name]['ui']['item_hover']['context'], 6, name)
            return pts[name]['ui']['item_info']

        def text(name):
            """拼合字体换行后的各段，逐件核对真实脚本名称和数量。"""
            return ''.join(entry['text'] for entry in info(name)['entries'])

        for name in ('coin', 'edge', 'bill', 'coin2'):
            self.assertEqual(info(name)['id'], 1)
            self.assertIn('复活币', text(name))
            self.assertIn('使用后可在地下城死亡时立即复活', text(name))
        for key in ('outside', 'covered'):
            self.assertNotIn('item_info', pts[key]['ui'])
        for name in ('item', 'premium', 'pet', 'food', 'avatar'):
            state = dict(zip(pts[name]['control_names'], pts[name]['ui']['states']))
            self.assertIn(state['cash:name:0']['text'], text(name))
            self.assertGreater(len(info(name)['entries']), 1, name)
        self.assertIn('增加到24格', text('kit'))
        for name in ('package', 'basket', 'again'):
            self.assertEqual(info(name)['id'], 10148576)
            self.assertIn('套包组成物', text(name))
            self.assertEqual(text(name).count(']1个'), 9)
            self.assertIn('[隐秘忍者红色护额 [C款]]1个', text(name))
        self.assertNotIn('package_preview', info('basket'))
        for name in ('package', 'again'):
            self.assertEqual(info(name)['package_preview'],
                             {'path': 'interface/cashshop/citris_pkg_preview.img', 'frame': 347})
        self.assertEqual(info('part')['id'], 104551034)

    def test_older_package_hover(self):
        """鬼剑士末页的嵌套礼包分别走 EXE 帧表及 STK 预览，悬停应展示实际子包明细。"""
        self.prepare().close()
        events = test_npc.ENTER + test_npc.click(370, 206) + [dict(type='click', control='npc:cash')]
        events += test_npc.click(318, 16)
        for _ in range(8):
            events += test_npc.click(385, 134)
        packages = [(163, 266, 9, '2008_choosuk_avatar.img', 4),
                    (112, 346, 5, '2008childrensdayeventavatar.img', 4),
                    (746, 426, 9, '2009_wedding_avatar.img', 0)]
        for item, y, *_ in packages:
            events += [test_npc.pointer(225, y), dict(type='checkpoint', name=str(item))]
        pts = self.ui(events, 'older-packages')[0]['checkpoints']
        for item, _, count, image, frame in packages:
            info = pts[str(item)]['ui']['item_info']
            self.assertEqual(info['id'], item)
            self.assertEqual(info['package_preview']['path'].lower(), 'interface/cashshop/' + image)
            self.assertEqual(info['package_preview']['frame'], frame)
            body = ''.join(line['text'] for line in info['entries']).split('套包组成物')[1]
            self.assertEqual(body.count(']1个'), count)
            self.assertNotIn('称号', body)

    def test_package_full(self):
        """为九件装扮预留八个空位，验证第九件装不下时整包回滚。"""
        p=self.prepare()
        with closing(mysql_database.Session(self.db)) as db,db:
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability,avatar_sockets,expires_at) VALUES(1,1,?,39000,0,0,?,0)',[(i,b'') for i in range(97)])
        test_town_presence.TownPresence.select(self,p,0)
        self.buy(p,80001031,error=4)
        with closing(mysql_database.Session(self.db)) as db,db:
            self.assertEqual(db.execute('SELECT cera FROM account_currency').fetchone(),(50000,))
            self.assertEqual(db.execute('SELECT count(*) FROM character_items').fetchone(),(97,))
            db.execute('DELETE FROM character_items WHERE slot=96')
        self.buy(p,80001031)
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT cera FROM account_currency').fetchone(),(30200,))
            self.assertEqual(db.execute('SELECT count(*) FROM character_items WHERE space=1').fetchone(),(105,))
        p.close()

    def test_shop_window(self):
        """复活币三档、移出卡片收起菜单、跨边缘点购买和结算遮挡都走真实鼠标命中。"""
        self.prepare().close()
        click, pointer = test_npc.click, test_npc.pointer

        def mark(name):
            """保存当前控件层级和各项数值。"""
            return [dict(type='checkpoint', name=name)]

        events = test_npc.ENTER + click(370, 206) + [dict(type='click', control='npc:cash')]
        events += [pointer(228, 343)] + mark('coins') + [pointer(102, 268)] + mark('hover')
        events += click(161, 307) + click(580, 16) + mark('confirm') + click(463, 424)
        events += [pointer(250, 180)] + click(352, 188) + mark('added') + click(430, 100)
        events += [pointer(65, 180)] + click(161, 208) + mark('gift') + click(464, 423)
        events += [pointer(65, 180)] + click(162, 188) + click(563, 252) + mark('bill')
        events += click(405, 423) + [dict(type='wait_server')] + mark('paid')
        pts = self.ui(events, 'cash')[0]['checkpoints']

        def state(name):
            """按控件名读取实际渲染状态。"""
            return dict(zip(pts[name]['control_names'], pts[name]['ui']['states']))

        base = state('coins')
        self.assertEqual([base[f'cash:card:{i}']['position'] for i in range(3)],
                         [[12, 150], [205, 150], [12, 230]])
        self.assertEqual([base[f'cash:sub:{i}']['text'] for i in range(3)], ['复活币', '道具', '优惠'])
        self.assertEqual([base[f'cash:cost:{i}']['text'] for i in range(3)], ['1400点券', '6500点券', '9900点券'])
        self.assertNotIn('cash:card:3', base)
        self.assertNotIn('cash:page', base)
        self.assertEqual(sum(k.startswith('cash:basket:') for k in base), 35)
        self.assertFalse(any(k.startswith('cash:buy:') for k in base))
        self.assertEqual([k for k in state('hover') if k.startswith('cash:buy:')], ['cash:buy:2'])
        self.assertEqual(state('hover')['cash:buy:2']['position'], [118, 297])
        self.assertEqual(state('confirm')['cash:value:23073']['text'], '40100 点券')
        self.assertIn('cash:remove:0', pts['added']['control_names'])
        self.assertIn('cash:recipient', pts['gift']['control_names'])
        self.assertIn('cash:all', pts['bill']['control_names'])
        self.assertIn('cash:dialog:close', pts['bill']['control_names'])
        self.assertEqual(state('bill')['cash:bill']['position'], [76, 73])
        self.assertEqual(state('bill')['cash:row:0']['position'], [80, 116])
        self.assertEqual(state('bill')['cash:confirm']['position'], [377, 412])
        self.assertNotIn('cash:remove:0', state('paid'))
        self.assertEqual(state('paid')['cash:cera']['text'], '48600点券')
        self.assertEqual(state('paid')['cash:coins']['text'], '10个')

    def test_gunner_catalog(self):
        """男神枪手使用真实分类、PVF 货号和 DLL 原词条，验证套装和单件选择窗。"""
        self.prepare().close()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE characters SET job=2")
        click, pointer = test_npc.click, test_npc.pointer

        def mark(name):
            """离屏记录分类与订单。"""
            return [dict(type='checkpoint', name=name)]

        events = test_npc.ENTER + click(370, 206) + [dict(type='click', control='npc:cash')]
        events += click(96, 111) + mark('items') + click(160, 112) + mark('premium')
        events += click(235, 18) + mark('pet') + [pointer(55, 180)] + click(160, 224) + mark('blocked')
        events += click(385, 134) + mark('pet2') + click(101, 114) + mark('food')
        events += click(318, 16) + mark('package') + [pointer(55, 180)] + click(160, 224) + mark('parts')
        events += click(327, 408) + click(38, 17) + mark('avatar')
        events += click(46, 181) + mark('try') + click(157, 224) + mark('single')
        events += click(403, 424) + mark('incomplete')
        events += click(344, 149) + click(191, 184) + click(344, 172) + click(191, 206) + mark('selected')
        events += click(404, 424) + [dict(type='wait_server')] + mark('paid')
        pts = self.ui(events, 'catalog')[0]['checkpoints']

        def state(name):
            """对照实际控件与选择结果。"""
            return dict(zip(pts[name]['control_names'], pts[name]['ui']['states']))

        for key in ['items', 'premium', 'food']:
            self.assertIn('cash:name:0', pts[key]['control_names'])
        self.assertEqual(state('pet')['cash:count:0']['text'], '贝雷斯宠物蛋')
        self.assertEqual(state('pet')['cash:page']['text'], '1 / 2')
        self.assertNotIn('cash:bill', state('blocked'))
        self.assertEqual(state('pet2')['cash:page']['text'], '2 / 2')
        self.assertEqual(state('package')['cash:page']['text'], '1 / 9')
        self.assertEqual(state('package')['cash:name:0']['text'], '阿拉德忍者礼包 C款 (男枪手)')
        self.assertEqual(state('parts')['cash:parts:page']['text'], '1 / 3')
        self.assertEqual(state('parts')['cash:product:0']['text'], '隐秘忍者红色护额 [C款]')
        self.assertIn('cash:part:3', pts['parts']['control_names'])
        self.assertEqual(state('avatar')['cash:page']['text'], '1 / 22')
        self.assertEqual(state('avatar')['cash:name:0']['text'], '白色天族护卫胸甲')
        for key, control, image, first in [
                ('avatar', 'cash:level:0:n', 'interface/digit/small_nonstroke.img', -1),
                ('single', 'cash:row-level:0:n', 'interface/cashshop/cashshopimg.img', 28)]:
            index = pts[key]['control_names'].index(control)
            digits = pts[key]['ui']['parameters'][index]['parameters']
            self.assertEqual((digits['path'], digits['first_frame'], digits['value']), (image, first, 30))
        self.assertIn('cash:worn:3', pts['try']['control_names'])
        self.assertEqual(state('single')['cash:attribute:0']['selection'], -1)
        self.assertEqual(state('incomplete')['cash:period:0']['selection'], -1)
        self.assertEqual(state('selected')['cash:attribute:0']['selection'], 1)
        self.assertEqual(state('selected')['cash:period:0']['selection'], 1)
        self.assertEqual(state('selected')['cash:value:23072']['text'], '3000 点券')
        self.assertEqual(state('paid')['cash:cera']['text'], '47000点券')
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT item_id,durability FROM character_items WHERE space=1").fetchall(),
                             [(48842, 1)])

    def test_wardrobe(self):
        """男枪手忍者 B 款九件逐槽核对。重登看腰甲、空格、换页、试穿及模态遮挡。"""
        p = self.prepare()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE characters SET job=2')
        test_town_presence.TownPresence.select(self, p, 0)
        p.send(67, b'\0\1' + struct.pack('<BBBIBIBB', 0, 255, 255, 80001544, 1, 104530963, 0, 0))
        for _ in range(9):
            self.assertEqual(p.receive()[:2], (0, 14))
        self.assertEqual(p.receive()[:2], (0, 53))
        self.assertEqual(p.receive()[:2], (1, 67))
        p.close()
        with closing(mysql_database.Session(self.db)) as db, db:
            rows = db.execute('SELECT avatar_sockets FROM character_items WHERE space=1 ORDER BY slot')
            expected = [struct.pack('<HIHI', m, 0, m, 0).ljust(30, b'\0') for m in (1, 1, 2, 4, 4, 8, 0, 2, 8)]
            self.assertEqual([s for s, in rows], expected)
            db.execute('UPDATE character_items SET slot=21 WHERE space=1 AND slot=0')

        def hover(name, x, y):
            """仅移动指针，读取实际悬停和两张说明窗。"""
            return [test_npc.pointer(x, y), dict(type='checkpoint', name=name)]

        click = test_npc.click
        events = test_npc.ENTER + click(370, 206) + [dict(type='click', control='npc:cash')] + click(38, 17)
        slots = self.root/'wardrobe-slots.png'
        events += [test_npc.pointer(307, 62), dict(type='checkpoint', name='slots', screenshot=str(slots))]
        events += hover('belt', 457, 339) + hover('empty', 422, 308)
        events += click(626, 376) + hover('hat', 422, 308) + click(626, 298)
        events += click(46, 181) + hover('try', 575, 127) + [test_npc.pointer(50, 180)]
        events += click(160, 224) + hover('blocked', 457, 339)
        events += [dict(type='select', control='cash:attribute:0', value=0),
                   dict(type='select', control='cash:period:0', value=2)]
        events += click(402, 423) + [dict(type='wait_server'), dict(type='click', control='dialog-ok')]
        events += hover('coat', 422, 308)
        pts = self.ui(events, 'closet')[0]['checkpoints']
        from test_emblem import check_icon_pixels
        from test_ui_runtime import png
        rows = png(slots)[2]
        for index, mask in [(1, 1), (2, 2), (3, 4), (8, 8)]:
            pos = (411 + index % 7 * 30, 295 + index // 7 * 30)
            check_icon_pixels(self, rows, pos, [(mask, 0), (mask, 0)])
        info = pts['belt']['ui']['item_info']
        self.assertEqual(info['id'], 104530963)
        self.assertEqual(pts['belt']['ui']['item_hover']['context'], 21)
        lines = [r['text'] for r in info['entries']]
        self.assertEqual(lines[0], '隐秘忍者黑色腰甲 [B款]')
        self.assertIn('腰部装扮', lines)
        self.assertEqual(lines.count('[蓝色徽章镶嵌栏]'), 2)
        self.assertEqual(lines.count('暂未镶嵌徽章'), 2)
        self.assertIn('火属性抗性 25 增加', lines)
        self.assertIn('无限制', lines[-1])
        self.assertEqual(info['set']['entries'][0]['text'].replace(' ', ''), '高级装扮套装')
        self.assertEqual(info['set']['rect'][1], info['rect'][1] + 10)
        self.assertEqual(info['set']['rect'][1] + info['set']['rect'][3], 480)
        self.assertEqual(pts['hat']['ui']['item_hover']['slot'], 21)
        self.assertEqual(pts['try']['ui']['item_hover']['context'], 6)
        for key in ('empty', 'blocked'):
            self.assertNotIn('item_info', pts[key]['ui'])
        self.assertEqual(pts['coat']['ui']['item_info']['id'], 48842)
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT cera FROM account_currency').fetchone(), (8600,))
            self.assertEqual(db.execute('SELECT avatar_sockets FROM character_items WHERE space=1 AND slot=0').fetchone(), (expected[3],))

    def test_fitting(self):
        """实测角标、自动动作、六职业背面定帧、角色预设写入与重启读取。"""
        self.prepare().close()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE characters SET job=2")
        click = test_npc.click

        def mark(name):
            """检查离屏绘制器实际提交的动作与按钮。"""
            return [dict(type='checkpoint', name=name)]

        enter = test_npc.ENTER + click(370, 206) + [dict(type='click', control='npc:cash')] + click(36, 17)
        events = enter + [test_npc.pointer(215, 53)] + mark('idle')
        for key, ms in [('peak', 1000), ('rest', 1000), ('move', 2000), ('back', 2000), ('idle2', 1000)]:
            events += [dict(type='tick', milliseconds=ms)] + mark(key)
        events += click(415, 223) + click(476, 223) + mark('select') + click(458, 223)
        events += click(436, 223) + mark('reset') + click(476, 223) + mark('read')
        for i in range(1, 4):
            events += click(415, 223) + click(476+i*17, 223) + click(458, 223)
        events += click(419, 132)
        for job in range(6):
            events += [dict(type='select', control='cash:job', value=job)] + mark(str(job))
        events += click(518, 134) + mark('forward')
        pts = self.ui(events, 'fitting')[0]['checkpoints']

        def state(name):
            """不依赖职业图层数量。"""
            return dict(zip(pts[name]['control_names'], pts[name]['ui']['states']))

        for phase, name in enumerate(('idle', 'rest', 'move', 'back', 'idle2')):
            self.assertIn(f'cash:preview:2:{phase % 4}-0', state(name))
        for name, alpha in [('idle', 0), ('peak', 255), ('rest', 0)]:
            self.assertEqual(state(name)['cash:tag:0:glow']['alpha'], alpha)
            self.assertEqual(state(name)['cash:sticker:0:glow']['alpha'], 255 - alpha)
        for job, (frame, x) in enumerate([(8, 424), (3, 474), (1, 439), (12, 454), (4, 439), (2, 474)]):
            s = state(str(job))
            model = s[f'cash:preview:{job}:3-0']
            self.assertEqual(model['position'], [x, 200])
            self.assertEqual(model['animation']['frame'], frame)
            self.assertFalse(model['animation']['playing'])
            self.assertEqual('cash:save' in s, job == 2)
        self.assertIn('cash:preview:5:0-0', state('forward'))
        self.assertTrue(state('idle')['cash:save']['disabled'])
        self.assertFalse(state('select')['cash:save']['disabled'])
        self.assertNotIn('cash:worn:3', state('reset'))
        self.assertIn('cash:worn:3', state('read'))
        cfg = (self.root/'DNF.cfg').read_text(encoding='utf-16')
        restore = enter.copy()
        saved = set()
        for i in range(4):
            raw = bytes.fromhex(cfg.split(f'AVATAR_CODY_{i+1}=')[1].splitlines()[0])
            self.assertEqual(len(raw), 41)
            self.assertEqual(raw[0], 1)
            self.assertEqual(sum(raw[:-1]) & 255, raw[-1])
            self.assertNotEqual(struct.unpack_from('<9I', raw, 4)[3], 0xffffffff)
            saved.add(raw)
            restore += click(436, 223) + click(476+i*17, 223) + mark(str(i))
        self.assertEqual(len(saved), 4)
        reopened = self.ui(restore, 'fitting2')[0]['checkpoints']
        for i in range(4):
            self.assertIn('cash:worn:3', reopened[str(i)]['control_names'])

    def test_package_options(self):
        """实际结算三页九部件，核对属性编号随各部件入库且只扣一次。"""
        self.prepare().close()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE characters SET job=2")
        click = test_npc.click
        events = test_npc.ENTER + click(370, 206) + [dict(type='click', control='npc:cash')]
        events += click(318, 16) + [test_npc.pointer(55, 180)] + click(160, 224)
        events += click(333, 372) + [dict(type='checkpoint', name='browse')]
        events += click(269, 372) + click(274, 407) + [dict(type='checkpoint', name='incomplete')]
        for index in range(9):
            events.append(dict(type='select', control=f'cash:part:{index}', value=index % 2))
            if index in (3, 7, 8):
                events += click(274, 407)
        events += [dict(type='checkpoint', name='ready')] + click(401, 422) + [dict(type='wait_server')]
        result = self.ui(events, 'parts')[0]
        self.assertIn('cash:part:4', result['checkpoints']['browse']['control_names'])
        self.assertIn('cash:part:0', result['checkpoints']['incomplete']['control_names'])
        self.assertIn('cash:bill', result['checkpoints']['ready']['control_names'])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT cera FROM account_currency').fetchone(), (15100,))
            rows = db.execute("SELECT durability FROM character_items WHERE space=1 ORDER BY slot")
            self.assertEqual([n for n, in rows], [i % 2 for i in range(9)])
