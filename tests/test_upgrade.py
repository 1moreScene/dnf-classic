"""真实临时频道验证 83、217 和 218，直接核对原字段顺序和 MySQL 装备实例。"""
from viewport import INSET
from contextlib import closing
import mysql_database
import struct
import unittest

import test_equipment
import test_town_presence


class UpgradeSession(unittest.TestCase):
    """只使用本地 PVF 已登记的 55 级稀有短剑、卷轴和材料。"""
    setUp, tearDown = test_equipment.EquipmentSession.setUp, test_equipment.EquipmentSession.tearDown
    start, stop = test_equipment.EquipmentSession.start, test_equipment.EquipmentSession.stop
    peer, seed, ui = test_equipment.EquipmentSession.peer, test_equipment.EquipmentSession.seed, test_equipment.EquipmentSession.ui

    def prepare(self, gold=900000):
        """三个独立目标分别用于净化、赋予和强化。"""
        self.db = self.root/'characters.json'
        rows = [(0, n, 27106, 717+n, 35, b'', 0) for n in (9,10,11)]
        rows += [(0, n, k, 3, 0, b'', 0) for n,k in [(41,1183),(42,1184),(43,1190),(44,7273),(73,3171),(74,3242)]]
        p = self.seed(rows)
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE character_progress SET gold=?',(gold,))
            db.execute('UPDATE character_items SET enhance_type=128 WHERE slot=9')
        return p

    def state(self):
        """同时查询主背包数量、强化等级和异次元选项。"""
        with closing(mysql_database.Session(self.db)) as db:
            return db.execute('SELECT gold FROM character_progress').fetchone()[0], {
                n:(qty,a,t,v) for n,qty,a,t,v in db.execute(
                    'SELECT slot,additional,attribute,enhance_type,enhance_value FROM character_items WHERE space=0')}

    def test_all_options(self):
        """四类属性依次赋予、换成下一类并增幅，检查品质种子和高位标志始终保留。"""
        self.db=self.root/'characters.json'
        kinds=[(1186,1190,300),(1187,1191,300),(1184,1188,5),(1185,1189,5)]
        rows=[(0,9+i,27106,711+i,35,b'',0) for i in range(4)]
        for i,(invest,change,_) in enumerate(kinds):
            rows.extend([(0,41+i,invest,1,0,b'',0),(0,45+i,change,1,0,b'',0)])
        rows.append((0,73,3242,4,0,b'',0))
        p=self.seed(rows)
        with closing(mysql_database.Session(self.db)) as db,db:
            db.execute('UPDATE character_progress SET gold=900000 WHERE character_id=1')
            db.execute('UPDATE character_items SET attribute=32 WHERE item_id=27106')
        test_town_presence.TownPresence.select(self,p,0)
        for i,(invest,_,value) in enumerate(kinds):
            other=(i+1)%4
            for mode,material,book,kind,base in [(0,41+i,invest,i+1,value),
                (1,45+other,kinds[other][1],other+1,kinds[other][2])]:
                p.send(218,struct.pack('<BHIHI',mode,9+i,27106,material,book))
                self.assertEqual(p.receive(),(1,218,struct.pack('<BBHIHBH',1,mode,material,0,9+i,kind,base)))
                self.assertEqual(p.receive()[:2],(0,14))
            p.send(83,struct.pack('<BHIH',1,9+i,27106,73))
            self.assertEqual(p.receive(),(1,83,struct.pack('<BBHIBBBBH',1,1,73,3-i,0,0,0,1,9+i)))
            self.assertEqual(p.receive()[:2],(0,14))
        p.close()
        money,items=self.state()
        self.assertEqual(money,900000-4*99900)
        self.assertEqual(items,{9+i:(711+i,33,(i+1)%4+1,kinds[(i+1)%4][2]) for i in range(4)})

    def test_purify_ineligible(self):
        """低等级装备即使带有未净化标记也不能扣除净化书。"""
        p = self.prepare()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE character_items SET item_id=27000 WHERE slot=9 AND space=0')
        test_town_presence.TownPresence.select(self,p,0)
        before = self.state()
        p.send(217,struct.pack('<HIHI',9,27000,41,1183))
        self.assertEqual(p.receive(),(1,217,bytes([0,8])))
        self.assertEqual(self.state(),before)

    def test_sequence(self):
        """未净化不可强化，净化、赋予、扭转、增幅及强化独立结算。"""
        p = self.prepare()
        test_town_presence.TownPresence.select(self,p,0)

        def send(cmd, body, error=None):
            """每次成功同时检查实际更新的库存通知。"""
            p.send(cmd,body)
            kind, code, result = p.receive()
            self.assertEqual((kind,code),(1,cmd))
            if error is not None:
                self.assertEqual(result,bytes([0,error]))
            else:
                self.assertEqual(result[0],1,result)
                self.assertEqual(p.receive()[:2],(0,14))
            return result

        def level(mode,slot,material):
            """命令 83 的九字节正文。"""
            return struct.pack('<BHIH',mode,slot,27106,material)

        def invest(mode,slot,material,key):
            """命令 218 用双编号校验所用卷轴。"""
            return struct.pack('<BHIHI',mode,slot,27106,material,key)

        initial = self.state()
        send(83,level(0,9,73),23)
        send(83,level(1,10,74),23)
        send(218,invest(1,10,43,1190),21)
        send(218,invest(0,10,42,1187),17)
        self.assertEqual(self.state(),initial)
        body = struct.pack('<HIHI',9,27106,41,1183)
        result = send(217,body)
        self.assertIn(result[9],range(1,5))
        self.assertEqual(result,struct.pack('<BHIHBH',1,41,2,9,result[9],300 if result[9]<=2 else 5))
        send(217,body,17)
        self.assertEqual(send(218,invest(0,10,42,1184)),struct.pack('<BBHIHBH',1,0,42,2,10,3,5))
        self.assertEqual(send(218,invest(1,10,43,1190)),struct.pack('<BBHIHBH',1,1,43,2,10,1,300))
        send(218,invest(1,10,43,1190),23)
        self.assertEqual(send(83,level(1,10,74)),struct.pack('<BBHIBBBBH',1,1,74,2,0,0,0,1,10))
        send(218,invest(1,10,43,1190),18)
        self.assertEqual(send(83,level(0,11,73)),struct.pack('<BBHIBBBBH',1,0,73,2,0,0,0,1,11))
        self.assertEqual(send(83,level(0,11,44)),struct.pack('<BBHIBBBBH',1,0,44,2,1,1,0,7,11))
        money, bag = self.state()
        self.assertEqual(money,900000-33300*3-39960*3)
        self.assertEqual(bag[10],(727,1,1,300))
        self.assertEqual(bag[11],(728,7,0,0))
        self.assertEqual([bag[i][0] for i in (41,42,43,44,73,74)],[2]*6)

        # 重启临时频道后直接解码主背包 21 字节行，排除内存快照掩盖持久化错误。
        p.close()
        self.stop()
        self.start()
        p=self.peer()
        p.roster()
        p.send(4,b'\x00')
        self.assertEqual(p.receive()[:2],(1,4))
        raw=p.read_player_sync()[0][1]
        stored={r[0]:(r[2],r[3],r[-2],r[-1]) for r in struct.iter_unpack('<HIIBHBIBH',raw[3:])}
        self.assertEqual([stored[i] for i in (9,10,11)],[bag[i] for i in (9,10,11)])

    def test_purify_amplify_wear(self):
        """同一把短剑从未净化拒绝穿戴，到净化、增幅、穿戴并保存原实例。"""
        from reference_dungeon_exe import DungeonMachine, loading_data
        self.db=self.root/'characters.json'
        peer=self.seed([(0,9,27106,711,35,b'',0),(0,41,1183,1,0,b'',0),(0,73,3242,1,0,b'',0)])
        with closing(mysql_database.Session(self.db)) as db,db:
            db.execute("UPDATE characters SET level=55")
            db.execute("UPDATE character_progress SET gold=200000,sp_awarded_level=55")
            db.execute("UPDATE character_items SET enhance_type=128 WHERE slot=9")
        test_town_presence.TownPresence.select(self,peer,0)
        machine=DungeonMachine()
        def equip(level,materials):
            """用同版 936050 生成当前真实背包的校验值。"""
            currency,_=loading_data(self.root,'装扮甲')
            check=machine.inventory(currency,[],[(9,27106,1,level,35)]+materials,7)
            peer.send(19,struct.pack('<BHIIBHII',0,9,27106,1,3,9,0,check))
            return peer.receive()
        self.assertEqual(equip(0,[(41,1183,1,None,0),(73,3242,1,None,0)]),(1,19,bytes([0,21,0,3])))
        peer.send(217,struct.pack('<HIHI',9,27106,41,1183))
        k,op,body=peer.receive()
        self.assertEqual((k,op,body[0]),(1,217,1))
        opt,base=struct.unpack_from('<BH',body,9)
        self.assertIn(opt,range(1,5))
        self.assertEqual(peer.receive()[:2],(0,14))
        peer.send(83,struct.pack('<BHIH',1,9,27106,73))
        self.assertEqual(peer.receive(),(1,83,struct.pack('<BBHIBBBBH',1,1,73,0,0,0,0,1,9)))
        self.assertEqual(peer.receive()[:2],(0,14))
        k,op,body=equip(1,[])
        self.assertEqual((k,op,body[0]),(1,19,1),body)
        self.assertEqual(peer.receive()[:2],(0,14))
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT space,slot,item_id,additional,attribute,durability,enhance_type,enhance_value FROM character_items').fetchall(),
                             [(3,9,27106,711,1,35,opt,base)])

    def test_mail_to_equipped_amplification(self):
        """同一件邮件附件经领取、净化、扭转、增幅后，在正式客户端穿戴和重登。"""
        from test_npc import ENTER
        self.db=self.root/'characters.json'
        peer=self.seed([(0,41,1183,1,0,b'',0),(0,42,1190,1,0,b'',0),
                        (0,43,1191,1,0,b'',0),(0,73,3242,1,0,b'',0)])
        with closing(mysql_database.Session(self.db)) as db,db:
            db.execute("UPDATE characters SET level=55")
            db.execute("UPDATE character_progress SET gold=200000,sp_awarded_level=55 WHERE character_id=1")
            db.execute("INSERT INTO character_mail(character_id,sender,body,gold,item_id,additional,"
                       "attribute,durability,sealed,enchant,enhance_type,enhance_value,avatar_sockets) "
                       "VALUES(1,'乙方','短剑',0,27106,711,0,35,0,0,128,0,X'')")
        test_town_presence.TownPresence.select(self,peer,0)
        key=struct.pack('<I',1)
        peer.send(98,key)
        self.assertEqual(peer.receive()[:2],(0,14))
        self.assertEqual(peer.receive(),(1,98,b'\x01'+key))
        self.assertEqual(self.state()[1][9],(711,0,128,0))
        def operate(op,fmt,*args):
            """成功必须同时返回应答和库存增量。"""
            peer.send(op,struct.pack(fmt,*args))
            k,n,b=peer.receive()
            self.assertEqual((k,n,b[0]),(1,op,1),b)
            self.assertEqual(peer.receive()[:2],(0,14))
            return b
        purify=operate(217,'<HIHI',9,27106,41,1183)
        self.assertIn(purify[9],range(1,5))
        # 依净化结果选择不同属性，不修改服务器随机源。
        kind=2 if purify[9]==1 else 1
        twist=operate(218,'<BHIHI',1,9,27106,41+kind,1189+kind)
        self.assertEqual(struct.unpack_from('<BH',twist,10),(kind,300))
        operate(83,'<BHIH',1,9,27106,73)
        self.assertEqual(self.state()[1][9],(711,1,kind,300))
        peer.close()
        events=ENTER+[dict(type='key',key='I'),dict(type='checkpoint',name='before')]
        report=self.ui(events+test_equipment.right_click(348,220),'mailamp')[0]
        def base(r):
            """读取角色实际属性，排除界面文字格式差异。"""
            tag='[hp max]' if kind==1 else '[mp max]'
            return r['game_ui']['status']['attributes']['values'][tag]['base']
        self.assertGreaterEqual(base(report)-base(report['checkpoints']['before']),300)
        again=self.ui(ENTER,'mailagain')[0]
        self.assertEqual(base(again),base(report))
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT space,slot,additional,attribute,enhance_type,enhance_value "
                                        "FROM character_items WHERE item_id=27106").fetchall(),[(3,9,711,1,kind,300)])
            self.assertEqual(db.execute("SELECT claimed FROM character_mail WHERE item_id=27106").fetchall(),[(1,)])

    def test_scroll_ui(self):
        """在真实物品栏右键净化、赋予、扭转和强化券，先取消再确认。"""
        from test_npc import ENTER, click
        self.prepare().close()
        events = ENTER + [dict(type='key',key='I')]
        for n,target in enumerate([0,0,1,1,2]):
            scroll=max(0,n-1)
            events += [dict(type='click',control='inventory:page:1')]
            events += test_equipment.right_click(348+scroll*30,220)[:-1]
            events += [dict(type='checkpoint',name=f'select{n}')]
            events += click(348+target*30,220)
            events += [dict(type='checkpoint',name=f'confirm{n}')]
            events += [dict(type='click',control='upgrade:cancel' if not n else 'upgrade:accept')]
            if n:
                events.append(dict(type='wait_server'))
        points = self.ui(events,'upgrades')[0]['checkpoints']
        for n, first in enumerate([271,271,283,279,205]):
            self.assertIn(points[f'select{n}']['ui']['cursor']['frame'], range(first, first + 4))
            point = points[f'confirm{n}']
            self.assertIn('upgrade:accept',point['control_names'])
            self.assertEqual(point['ui']['cursor']['frame'], 62)
        money,bag=self.state()
        self.assertEqual((money,bag[10],bag[11]),(900000,(727,0,1,300),(728,7,0,0)))
        self.assertIn(bag[9][2],range(1,5))
        self.assertEqual([bag[i][0] for i in [41,42,43,44]],[2]*4)

    def test_expired_amp_stack(self):
        """增幅选择指定首堆，跨堆时跳过刚到期的中间材料，过期首堆拒绝且不扣款。"""
        self.db=self.root/'characters.json'
        p=self.seed([(0,9,27106,123,35,b'',0),(0,73,3242,1,0,b'',0),
                     (0,74,3242,16,0,b'',0),(0,75,3242,16,0,b'',0),(0,41,10014791,1,0,b'',0)])
        with closing(mysql_database.Session(self.db)) as db,db:
            db.execute('UPDATE character_progress SET gold=200000 WHERE character_id=1')
            db.execute('UPDATE character_items SET attribute=16,enhance_type=1,enhance_value=300 WHERE slot=9')
        test_town_presence.TownPresence.select(self,p,0)
        with closing(mysql_database.Session(self.db)) as db,db:
            db.execute('UPDATE character_items SET expires_at=1 WHERE slot=74')
        old=self.state()
        p.send(83,struct.pack('<BHIH',1,9,27106,74))
        self.assertEqual(p.receive(),(1,83,bytes([0,22])))
        self.assertEqual(self.state(),old)
        p.send(83,struct.pack('<BHIH',1,9,27106,73))
        k,n,b=p.receive()
        self.assertEqual((k,n,b[0]),(1,83,1))
        self.assertEqual(p.receive()[:2],(0,14))
        self.assertEqual(p.receive(),(0,86,struct.pack('<BBHIB',1,b[10]==0,p.actor,27106,17 if b[10]==0 else 16)))
        money,bag=self.state()
        self.assertEqual((money,bag[74][0],bag[9][2:]),(100100,16,(1,300)))
        self.assertNotIn(73,bag)
        self.assertNotIn(75,bag)

    def test_high_grade(self):
        """保留真实概率，每次核对强化或粉碎、保护券和跨堆扣料，不依赖指定抽签结果。"""
        self.high_grade(0,3171,8050,39960*3,24)

    def test_high_amplification(self):
        """增幅失败时检查红字保留、增幅保护券、额外奖励和独立费用。"""
        self.high_grade(1,3242,10014791,33300*3,17)

    def high_grade(self,mode,material,ticket,price,count):
        """两个模式在同一品级上独立验证每次请求的响应与实际入库结果。"""
        self.db=self.root/'characters.json'
        p=self.seed([(0,i,27106,123,35,b'',0) for i in range(9,17)]+[
            (0,73,material,1,0,b'',0),(0,74,material,300,0,b'',0),(0,41,ticket,1,0,b'',0)])
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE character_progress SET gold=2000000')
            db.execute('UPDATE character_items SET attribute=16,enhance_type=?,enhance_value=? WHERE slot BETWEEN 9 AND 16',(mode,300*mode))
        test_town_presence.TownPresence.select(self,p,0)
        protected=True
        for i in range(9,17):
            p.send(83,struct.pack('<BHIH',mode,i,27106,73 if i==9 else 74))
            kind,opcode,row=p.receive()
            self.assertEqual((kind,opcode,row[0]),(1,83,1),row)
            self.assertEqual(p.receive()[:2],(0,14))
            self.assertEqual(p.receive(),(0,86,struct.pack('<BBHIB',1,row[10]==0,p.actor,27106,17 if row[10]==0 else 16)))
            money,bag=self.state()
            self.assertEqual(money,2000000-(i-8)*price)
            self.assertEqual(bag[74][0],301-(i-8)*count)
            if row[10]==0:
                self.assertEqual(bag[i],(123,17,mode,300*mode))
            elif protected:
                self.assertEqual(row[10],2)
                self.assertNotIn(41,bag)
                self.assertEqual(bag[i],(123,0,mode,300*mode))
                protected=False
            else:
                self.assertEqual(row[10],3)
                self.assertNotIn(i,bag)
                self.assertGreaterEqual(row[14],3)
                rewards={key for _,key,_ in struct.iter_unpack('<HII',row[15:])}
                self.assertIn(3243,rewards)
                if mode:
                    self.assertIn(3244,rewards)

    def test_reject(self):
        """缺钱、伪造编号及无效尾部不能扣料。"""
        p=self.prepare(1)
        test_town_presence.TownPresence.select(self,p,0)
        old=self.state()
        for body,code in [(struct.pack('<BHIH',0,11,27106,73),10),
                          (struct.pack('<BHIH',0,11,27107,73),17),(bytes(15)+b'x',17)]:
            p.send(83,body)
            self.assertEqual(p.receive(),(1,83,bytes((0,code))))
            self.assertEqual(self.state(),old)

    def machine(self, town, route, point, command, target):
        """经街道地图点击店主和装备，再通过原按钮发包，检查扣费与模态。"""
        from test_npc import ENTER, click
        from test_town_presence import enter_street
        self.prepare().close()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('INSERT INTO character_area SELECT character_id,?,0,474,234,5 FROM characters',(town,))
            db.executemany("INSERT INTO dungeon_permissions SELECT character_id,?,1 FROM characters",[(2,),(26,)])
            db.execute("UPDATE character_items SET enhance_type=1,enhance_value=300 WHERE slot=10")
            if command=='npc:amplify':
                # 材料栏首堆在登录前锁定，客户端应从后续可用堆发起请求。
                db.execute('UPDATE character_items SET item_id=3242 WHERE slot=73')
                db.execute('INSERT INTO character_item_locks VALUES(1,0,73,0)')
        events = ENTER + enter_street() + route + click(*point)
        from test_skill_quickslot import drag, pointer
        from test_item_hover import checkpoint, click as press
        source = (target, 220)
        events += [press(command), pointer(*source), checkpoint('open')] + click(*source)
        events += [checkpoint('ordinary'), press('upgrade:start'), pointer(*source), checkpoint('selecting')]
        events += test_equipment.right_click(*source) + click(*source) + [checkpoint('cancelled')]
        # 旧代码在普通按下时记住旧槽，换位后点击强化就会报 1657。
        events += drag(source, (438, 220)) + [checkpoint('moved'), press('upgrade:start'), checkpoint('retry')]
        events += test_equipment.right_click(300, 170) + drag((438, 220), source)
        events += drag(source, (192, 296), [checkpoint('held')]) + [checkpoint('dragged'), press('upgrade:cancel')]
        events += [checkpoint('discarded'), press('upgrade:start')] + click(*source)
        events += [press('upgrade:cancel'), pointer(*source), checkpoint('restored')] + click(*source)
        events += [checkpoint('modal'), press('upgrade:accept')]
        if command == 'npc:upgrade':
            elapsed = 0
            for ms in (250, 750, 1125, 2062, 3031, 4050, 4100, 4400, 5150, 5900):
                events += [dict(type='tick', milliseconds=ms-elapsed),
                           dict(type='checkpoint', name=f'light{ms}', screenshot=str(self.root/f'{ms}.png'))]
                elapsed = ms
        else:
            events += [dict(type='tick', milliseconds=1500), checkpoint('rising'),
                       dict(type='tick', milliseconds=4400)]
        events += [
                   dict(type='checkpoint',name='running'),dict(type='tick',milliseconds=1),dict(type='wait_server'),
                   dict(type='checkpoint',name='done'),dict(type='click',control='upgrade-result:confirm'),
                   dict(type='checkpoint',name='closed'), dict(type='pointer', x=target, y=220),
                   dict(type='checkpoint',name='upgraded')]
        pts = self.ui(events,command.split(':')[1])[0]['checkpoints']
        # 关闭结果窗后立即读取同一格，不重新登录，也不以数据库里的等级代替显示验证。
        from reference_equipment_stats_exe import OriginalEquipment
        from reference_pvf import Archive
        from test_equipment_stats import ROOT, item
        from test_skill_info import texts
        instance = item(27106, 9, 1, int(command == 'npc:amplify'))
        instance['enhance_value'] = 300 if instance['enhance_type'] else 0
        native = OriginalEquipment(Archive.open(ROOT / 'dnf-client/Script.pvf'))
        attack, _, addition = native.evaluate(instance)
        lines = texts(pts['upgraded']['ui']['item_info'])
        for label, value in zip(('物理攻击力', '魔法攻击力'), attack):
            if value:
                self.assertIn(f' 无视防御的{label} +{value}', lines)
        if instance['enhance_type']:
            self.assertIn(f'增幅 : 异次元体力 + {addition}', lines)
        first = 275 if command == 'npc:amplify' else 205
        for name in ('open', 'ordinary', 'cancelled', 'moved', 'held', 'discarded'):
            self.assertNotIn('upgrade:target', pts[name]['control_names'], name)
            self.assertNotIn('upgrade:accept', pts[name]['control_names'], name)
            self.assertNotIn(pts[name]['ui']['cursor']['frame'], range(first, first + 4), name)
        for name in ('selecting', 'retry', 'restored'):
            self.assertIn(pts[name]['ui']['cursor']['frame'], range(first, first + 4))
        moved = pts['moved']['game_ui']['data']['inventory']['spaces']['0']
        self.assertNotIn(str(9 + (target - 348) // 30), moved)
        self.assertEqual(moved['12']['id'], 27106)
        self.assertIn('upgrade:accept', pts['dragged']['control_names'])
        self.assertNotIn('upgrade:target', pts['modal']['control_names'])
        if command == 'npc:upgrade':
            self.check_lights(pts)
        self.assertEqual(pts['modal']['ui']['cursor']['frame'], 62)
        self.assertNotIn('upgrade-result:confirm',pts['closed']['control_names'])
        self.assertIn('upgrade:accept',pts['modal']['control_names'])
        self.assertIn('upgrade:target',pts['running']['control_names'])
        self.assertNotIn('upgrade:accept',pts['done']['control_names'])
        if command=='npc:amplify':
            for point in ['rising','running']:
                self.assertIn('upgrade:energy',pts[point]['control_names'])
            self.assertNotIn('upgrade:flash',pts['running']['control_names'])
            self.assertNotIn('upgrade:energy',pts['done']['control_names'])
        self.assertIn('upgrade-result:confirm',pts['done']['control_names'])
        self.assertIn('upgrade-result:item:0',pts['done']['control_names'])
        return self.state()

    def check_lights(self, points):
        """核验两灯交替、加速、盖板闪光、淡出和离屏实际像素。"""
        from test_ui_runtime import png
        def alpha(ms):
            """按控件名读取绘制时的四个 Alpha。"""
            point = points[f'light{ms}']
            return [point['ui']['states'][point['control_names'].index('upgrade:' + name)]['alpha']
                    for name in ('flash', 'right-light', 'left-light', 'pair-light')]
        from reference_physics_exe import OriginalPhysics
        from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_ESI, UC_X86_REG_EDI,
                                       UC_X86_REG_EIP, UC_X86_REG_FPCW)
        machine = OriginalPhysics()
        cpu = machine.cpu
        # 四个分段常量各有自己的初始化入口，分别在返回指令前停止。
        for address in range(0xcfbb80, 0xcfbbc0, 16):
            cpu.emu_start(address, address + 10, count=1)
        cpu.emu_start(0xcfbbc0, 0xcfbbdf, count=10)

        def original(ms, swap):
            """输入启动时间差和机器 +1B0 的随机位，执行原版正弦、分段及取整，停在提交绘制之前。"""
            bp = machine.vector
            machine.write_i(machine.obj + 0x1b0, swap)
            cpu.reg_write(UC_X86_REG_ESI, machine.obj)
            cpu.reg_write(UC_X86_REG_EDI, ms)
            cpu.reg_write(UC_X86_REG_EBP, bp)
            cpu.reg_write(UC_X86_REG_ESP, bp - 0x40)
            cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
            cpu.emu_start(0x97d02e, 0x97d1d2, count=500)
            assert cpu.reg_read(UC_X86_REG_EIP) == 0x97d1d2
            flash, left, right = cpu.mem_read(bp - 3, 3)
            return [flash, right, left, flash]

        times = [250, 750, 1125, 2062, 3031, 4050, 4100, 4400, 5150, 5900]
        # 随机位每次启动只取一次，整条时间线必须吻合同一个分支。
        self.assertIn([alpha(ms) for ms in times],
                      [[original(ms, swap) for ms in times] for swap in (0, 1)])
        self.assertNotIn('upgrade:pair-light', points['done']['control_names'])
        frames = [png(self.root/f'{ms}.png')[2] for ms in (250, 750)]
        for x in (214, 234):
            self.assertNotEqual(*[b''.join(row[(INSET+x)*3:(INSET+x+18)*3] for row in rows[283:301]) for rows in frames])

    def norton(self):
        """从赫顿玛尔入口走到市政厅街道，点击 MAP 上的诺顿及他的分解菜单。"""
        from test_npc import ENTER, click
        from test_town_presence import enter_street, walk
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.execute('INSERT INTO character_area SELECT character_id,2,0,906,245,5 FROM characters')
            db.execute('INSERT INTO dungeon_permissions SELECT character_id,2,1 FROM characters')
        wait = [dict(type='tick', milliseconds=6000)]
        events = ENTER + enter_street() + walk('Down', 550) + walk('Left', 1300) + walk('Down', 640) + wait
        events += walk('Down', 650) + walk('Right', 3070) + walk('Down', 1800) + wait
        return events + click(103, 267) + [dict(type='click', control='npc:disjoint')]

    def test_norton_disjoint(self):
        """实际拖放和光标选材，检查取消、模态阻挡、两秒边界、材料合堆和结果关闭。"""
        from test_inventory_discard import bag, state
        from test_item_hover import checkpoint, click as press
        from test_npc import click
        from test_skill_quickslot import drag, pointer
        from test_ui_runtime import png
        self.db = self.root / 'characters.json'
        self.seed([(0, 9, 27001, 221, 35, b'', 0), (0, 10, 27106, 220, 35, b'', 0),
                   (0, 73, 3037, 13, 0, b'', 0)]).close()

        def capture(name):
            """同时保留窗口状态和离屏绘制结果。"""
            return dict(type='checkpoint', name=name, screenshot=str(self.root / (name + '.png')))

        escape = dict(type='key', key='Escape')
        events = self.norton() + [capture('open')]
        events += drag((348, 220), (192, 296)) + [capture('dragged'), press('disjoint:cancel')]
        events += [press('disjoint:start'), pointer(378, 220), checkpoint('selecting')]
        events += test_equipment.right_click(300, 170) + [checkpoint('cancelled'), press('disjoint:start')]
        events += click(378, 220) + [escape, checkpoint('restored')] + click(378, 220)
        events += [capture('confirm'), press('disjoint:accept'), dict(type='tick', milliseconds=500)]
        events += click(348, 220) + [escape, capture('running'), dict(type='tick', milliseconds=1500),
                                   dict(type='wait_server'), checkpoint('boundary'), dict(type='tick', milliseconds=1),
                                   dict(type='wait_server'), capture('result')]
        events += click(135, 350) + [checkpoint('blocked'), press('disjoint-result:accept'), checkpoint('idle'),
                                    press('game-window:disjoint:cancel'), checkpoint('closed')]
        report, _ = self.ui(events, 'disjoint')
        points = report['checkpoints']
        self.assertNotIn('shop:buy', points['open']['control_names'])
        self.assertEqual(state(points['open'], 'game-window:disjoint:title')['text'], '装备分解机')
        for key in ('dragged', 'confirm'):
            self.assertIn('disjoint:target:icon', points[key]['control_names'])
            self.assertIn('disjoint:accept', points[key]['control_names'])
            self.assertNotIn('production:accept', points[key]['control_names'])
        for key in ('selecting', 'restored'):
            self.assertIn(points[key]['ui']['cursor']['frame'], range(114, 118))
        self.assertNotIn(points['cancelled']['ui']['cursor']['frame'], range(114, 118))
        for key in ('running', 'boundary'):
            self.assertIn('disjoint:work', points[key]['control_names'])
            self.assertEqual(bag(points[key])['10']['id'], 27106)
        self.assertNotEqual(*[b''.join(row[(INSET+130)*3:(INSET+240)*3] for row in png(self.root / (k + '.png'))[2][256:338])
                              for k in ('open', 'running')])
        for key in ('result', 'blocked'):
            self.assertIn('disjoint-result:accept', points[key]['control_names'])
            self.assertNotIn('disjoint:work', points[key]['control_names'])
        result = points['result']
        self.assertNotIn('10', bag(result))
        self.assertEqual(bag(result)['9']['id'], 27001)
        cubes = bag(result)['73']['additional']
        self.assertGreater(cubes, 14)
        self.assertEqual(state(result, 'disjoint-result:name:0')['text'], f'无色小晶块 x{cubes - 13}')
        self.assertIn('disjoint-result:icon:1', result['control_names'])
        self.assertIn('disjoint:start', points['idle']['control_names'])
        self.assertNotIn('disjoint:start', points['closed']['control_names'])
        tags = [c['Play']['tag'] for c in report['audio']['commands'] if 'Play' in c]
        for sound in ('DISSOLVE_WORK', 'DISSOLVE_ITEM'):
            self.assertEqual(tags.count(sound), 1)
        gold, stored = self.state()
        self.assertEqual(gold, 0)
        self.assertNotIn(10, stored)
        self.assertIn(9, stored)
        self.assertEqual(stored[73][0], cubes)

    def test_norton_batch(self):
        """任务勾选层按槽复选，混合清单中的神器和史诗都须在首笔 28 前独立确认。"""
        from test_inventory_discard import bag, state
        from test_item_hover import checkpoint, click as press
        from test_npc import click
        from test_skill_quickslot import drag, pointer
        self.db = self.root / 'characters.json'
        ids = [27001, 27021, 27098, 27106, 27001]
        self.seed([(0, 9+i, item, 220+i, 35, b'', 0) for i, item in enumerate(ids)] +
                  [(0, 73, 3037, 13, 0, b'', 0)]).close()

        def capture(name):
            """保留勾选、清单及额外确认的离屏像素。"""
            return dict(type='checkpoint', name=name, screenshot=str(self.root / (name+'.png')))

        accept = press('disjoint:accept')
        extra = press('disjoint:valuable:accept')
        start = press('disjoint:start')
        batch = press('disjoint:batch')
        tick = dict(type='tick', milliseconds=2001)
        wait = dict(type='wait_server')
        events = self.norton() + drag((378, 220), (192, 296))
        events += [accept, capture('single-warning'), press('disjoint:cancel'), batch, checkpoint('empty')]
        events += click(348, 220) + click(378, 220) + click(348, 220) + [checkpoint('toggle')]
        events += test_equipment.right_click(300, 170) + [checkpoint('clear'), batch]
        for x in (348, 378, 408, 438):
            events += click(x, 220)
        events += [pointer(150, 170), capture('picked'), start, capture('list'), pointer(310, 210),
                   dict(type='wheel', lines=-3), checkpoint('scroll'), accept, capture('unique'),
                   extra, capture('epic'), tick, wait, dict(type='key', key='Escape'), checkpoint('back')]
        events += [start, accept, checkpoint('again'), extra, extra, tick, wait, capture('rewards'),
                   press('disjoint-result:accept'), checkpoint('done')]
        report, _ = self.ui(events, 'norton-batch')
        points = report['checkpoints']

        def marks(key):
            """只收集分解标记，不把同编号的另一槽计算在内。"""
            return {name for name in points[key]['control_names'] if name.startswith('disjoint:pick:')}

        selected = {f'disjoint:pick:0:{i}:{part}' for i in range(9, 13) for part in ('selected-light', 'selected')}
        self.assertEqual(marks('toggle'), {name for name in selected if ':10:' in name})
        for key in ('clear', 'empty', 'done'):
            self.assertFalse(marks(key))
        for key in ('picked', 'back'):
            self.assertEqual(marks(key), selected)
        self.assertEqual(state(points['list'], 'disjoint:question')['text'], '装备分解 (4)')
        self.assertEqual(state(points['scroll'], 'disjoint:target:0:name')['text'], '(旧) 紫薇星剑')
        for key, label, name in [('single-warning', '神器', '(旧) 紫薇星剑'), ('unique', '神器', '(旧) 紫薇星剑'),
                                 ('epic', '史诗', '无影剑 - 艾雷诺'), ('again', '神器', '(旧) 紫薇星剑')]:
            self.assertEqual(state(points[key], 'disjoint:valuable:rarity')['text'], label)
            self.assertEqual(state(points[key], 'disjoint:valuable:name')['text'], name)
            self.assertIn('无法再复原', state(points[key], 'disjoint:valuable:warning')['text'])
            self.assertNotIn('disjoint:work', points[key]['control_names'])
        self.assertEqual(bag(points['back']), bag(points['empty']))
        result = points['rewards']
        self.assertIn('disjoint-result:accept', result['control_names'])
        for slot in range(9, 13):
            self.assertNotIn(str(slot), bag(result))
        self.assertEqual(bag(result)['13']['id'], 27001)
        cubes = bag(result)['73']['additional']
        self.assertEqual(state(result, 'disjoint-result:name:0')['text'], f'无色小晶块 x{cubes-13}')
        self.assertEqual(self.state()[1][73][0], cubes)
        tags = [c['Play']['tag'] for c in report['audio']['commands'] if 'Play' in c]
        for tag in ('DISSOLVE_WORK', 'DISSOLVE_ITEM'):
            self.assertEqual(tags.count(tag), 1)

    def test_norton_batch_full(self):
        """首件白装只合堆，第二件稀有装备缺材料格，后面的白装不能继续销毁。"""
        from test_inventory_discard import bag
        from test_item_hover import checkpoint, click as press
        from test_npc import click
        self.recipe_fixture(True).close()
        with closing(mysql_database.Session(self.db)) as db, db:
            # 用旧有的无色小晶块堆替换 3166，保证稀有装备的额外产物没有可合并的堆。
            db.execute('UPDATE character_items SET item_id=3037 WHERE item_id=3166 AND space=0')
            db.execute('UPDATE character_items SET enhance_type=0 WHERE slot=9')
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                       'SELECT character_id,0,11,27001,222,35 FROM characters')
        before = self.state()
        events = self.norton() + [press('disjoint:batch')]
        events += click(378, 220) + click(348, 220) + click(408, 220)
        events += [press('disjoint:start'), press('disjoint:accept'), dict(type='tick', milliseconds=2001),
                   dict(type='wait_server'), checkpoint('failure'), dict(type='key', key='Escape'),
                   checkpoint('received'), press('disjoint-result:accept'), checkpoint('idle')]
        points = self.ui(events, 'norton-batch-full')[0]['checkpoints']
        self.assertIn('物品栏空间不足', points['failure']['flow']['modal']['message'])
        self.assertIn('disjoint-result:accept', points['received']['control_names'])
        self.assertNotIn('10', bag(points['idle']))
        after = self.state()
        self.assertNotIn(10, after[1])
        for slot in (9, 11):
            self.assertEqual(after[1][slot], before[1][slot])
        self.assertGreater(after[1][75][0], before[1][75][0])
        self.assertEqual(after[0], before[0])

    def test_norton_full(self):
        """分解等级不足先拦截，合格装备在背包已满时收到 28 的错误回执，原槽不变。"""
        from test_item_hover import checkpoint, click as press
        from test_inventory_discard import bag
        from test_skill_quickslot import drag
        self.recipe_fixture(True).close()
        with closing(mysql_database.Session(self.db)) as db, db:
            # [grade] 分别为 57 和 3。分解技能降到 1 级后只有后一把能进入确认。
            db.execute('UPDATE character_skills SET level=1 WHERE skill_id=179')
            db.execute('UPDATE character_items SET enhance_type=0 WHERE slot=9')
        before = self.state()
        events = self.norton() + drag((348, 220), (192, 296))
        events += [checkpoint('low'), dict(type='key', key='Escape')] + drag((378, 220), (192, 296))
        events += [press('disjoint:accept'), dict(type='tick', milliseconds=2001), dict(type='wait_server'),
                   checkpoint('error'), dict(type='key', key='Escape'), checkpoint('idle')]
        points = self.ui(events, 'disjoint-full')[0]['checkpoints']
        self.assertIn('分解技能Lv过低', points['low']['flow']['modal']['message'])
        self.assertNotIn('disjoint:accept', points['low']['control_names'])
        self.assertIn('物品栏空间不足', points['error']['flow']['modal']['message'])
        self.assertNotIn('disjoint-result:accept', points['error']['control_names'])
        self.assertEqual(bag(points['idle'])['10']['id'], 27001)
        self.assertIsNone(points['idle']['flow']['modal'])
        self.assertIn('disjoint:start', points['idle']['control_names'])
        self.assertEqual(self.state(), before)

    def test_kiri(self):
        """赫顿玛尔凯丽的普通强化。"""
        from test_town_presence import walk
        route = walk('Down',550)+walk('Left',1300)+walk('Down',640)+[dict(type='tick',milliseconds=6000)]
        route += walk('Down',650)+walk('Right',9220)
        money,bag = self.machine(2,route,(475,260),'npc:upgrade',408)
        self.assertEqual((money,bag[11],bag[73][0]),(780120,(728,1,0,0),2))

    def test_klonter(self):
        """阿法利亚克伦特的装备增幅。"""
        from test_town_presence import walk
        money,bag = self.machine(4,walk('Down',550)+walk('Right',6070),(448,218),'npc:amplify',378)
        self.assertEqual((money,bag[10],bag[73][0],bag[74][0]),(800100,(727,1,1,300),3,2))

    def recipe_fixture(self, full=False):
        """按 5092 七项材料建临时角色，额外准备罗杰第一张配方所需的材料。"""
        self.db=self.root/'characters.json'
        materials=[(3245,10),(3042,3),(3166,140),(3040,3),(3041,3),(3038,3),(3039,3),(3030,1)]
        rows=[(0,9,27106,720,35,b'',0),(0,10,27001,221,35,b'',0)]
        rows.extend((0,73+n,k,v,0,b'',0) for n,(k,v) in enumerate(materials))
        if full:
            rows.extend((0,n,3175,1,0,b'',0) for n in range(81,105))
            rows.extend((0,n,1183,1,0,b'',0) for n in range(41,73))
        peer=self.seed(rows)
        with closing(mysql_database.Session(self.db)) as db,db:
            db.execute('UPDATE character_progress SET gold=200000')
            db.execute('UPDATE character_items SET enhance_type=128 WHERE slot=9')
        return peer

    def test_production(self):
        """消耗设计图与七项材料，检查不能越过图纸、重复制作或消耗错误的材料。"""
        p=self.recipe_fixture()
        test_town_presence.TownPresence.select(self,p,0)

        def run(cmd,body,ok=True):
            """逐笔验证响应和最终通知。"""
            before=self.state()
            p.send(cmd,body)
            k,op,row=p.receive()
            self.assertEqual((k,op,row[0]),(1,cmd,int(ok)),row)
            if ok:
                self.assertEqual(p.receive()[:2],(0,14))
            else:
                self.assertEqual(before,self.state())
            return row

        run(27,struct.pack('<IBH',5092,1,1),False)
        run(21,struct.pack('<III',5092,1,35))
        run(27,struct.pack('<IBH',41,0,2),False)
        result=run(27,struct.pack('<IBHB',41,0,1,1))
        self.assertEqual(result[1],8)
        self.assertEqual(struct.unpack_from('<BHI',result,2+8*7),(1,41,1183))
        run(27,struct.pack('<IBH',41,0,1),False)
        run(217,struct.pack('<HIHI',9,27106,41,1183))
        self.assertIn(self.state()[1][9][2],range(1,5))
        run(27,struct.pack('<IBH',5057,1,1))
        self.assertEqual(self.state()[0],49950)
        run(27,struct.pack('<IBH',5057,1,1),False)
        result=run(28,struct.pack('<HB',10,0))
        self.assertGreater(result[4],0)
        self.assertNotIn(10,self.state()[1])
        run(28,struct.pack('<HB',10,0),False)

    def roger_bag(self):
        """填满材料栏，放入三份破旧的皮革和一堆可继续叠加的轻薄的皮革。"""
        self.db = self.root / 'characters.json'
        items = {76: (3028, 3), 77: (3138, 1)}
        return self.seed([(0, slot, *items.get(slot, (3030, 1)), 0, b'', 0)
                          for slot in range(73, 105)])

    def test_roger_window(self):
        """离屏点击罗杰的制作窗口，区分产物无处存放、实际缺料和金币不足。"""
        from test_item_hover import click as press, checkpoint
        from test_npc import ENTER, click
        from test_town_presence import enter_street, walk

        self.roger_bag().close()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE character_progress SET gold=300')
            db.execute('UPDATE characters SET level=60')
            db.execute('INSERT INTO character_area SELECT character_id,3,0,474,234,5 FROM characters')
            db.executemany('INSERT INTO dungeon_permissions SELECT character_id,?,1 FROM characters', [(2,), (26,)])
        events = ENTER + enter_street() + walk('Down', 550) + walk('Right', 8000)
        events += click(113, 210) + [press('npc:production')]
        for x, name in [(269, 'full'), (245, 'merge'), (245, 'again'), (269, 'reuse'),
                        (269, 'missing'), (93, 'gold')]:
            events += click(x, 184) + [press('production:accept'), dict(type='wait_server'), checkpoint(name)]
            if name in ('full', 'missing'):
                events.append(press('dialog-ok'))
        points = self.ui(events, 'roger')[0]['checkpoints']
        self.assertEqual(points['full']['flow']['modal']['message'], '物品栏空间不足， 无法存放合成物品')
        for name in ('merge', 'again', 'reuse'):
            self.assertIsNone(points[name]['flow']['modal'])
        self.assertEqual(points['missing']['flow']['modal']['message'], '合成所需的物品不足')
        self.assertEqual(points['gold']['flow']['modal']['message'], '所持金额不足')
        self.assertEqual(self.state()[0], 0)

    def test_roger_material_capacity(self):
        """罗杰满栏制作先检验失败回滚，再检验补堆和最后一份材料腾出的槽。"""
        peer = self.roger_bag()
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute('UPDATE character_progress SET gold=450')
        test_town_presence.TownPresence.select(self, peer, 0)

        def produce(recipe, count, error=None):
            """使用客户端发出的完整 27 正文，核对失败时的原始错误码与库存。"""
            before = self.state()
            peer.send(27, struct.pack('<IBHB', recipe, 1, count, 1))
            reply = peer.receive()
            if error is not None:
                self.assertEqual(reply, (1, 27, bytes([0, error])))
                self.assertEqual(self.state(), before)
                return
            self.assertEqual(reply[:2], (1, 27))
            self.assertEqual(reply[2][:2], bytes([1, 2]))
            self.assertEqual(peer.receive()[:2], (0, 14))
            return struct.unpack_from('<BHII', reply[2], 2 + 2 * 7)

        produce(5062, 1, 4)
        self.assertEqual(produce(5061, 1), (1, 77, 3138, 2))
        self.assertEqual(produce(5062, 2), (1, 76, 3139, 2))
        self.assertEqual(self.state()[0], 0)
        produce(5057, 1, 10)
        produce(5062, 1, 17)
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute(
                'SELECT slot,item_id,additional FROM character_items WHERE space=0 AND slot IN (76,77) ORDER BY slot'
            ).fetchall(), [(76, 3139, 2), (77, 3138, 2)])

    def test_all_recipes(self):
        """从原 PVF 独立读取九份图纸，逐个制作并检查消耗及产物。"""
        import re
        from collections import Counter
        from pathlib import Path
        from reference_pvf import Archive
        archive=Archive.open(Path(__file__).resolve().parents[1] / 'dnf-client/Script.pvf')
        index={int(k):v.decode('ascii') for k,v in re.findall(rb'(\d+)\s+`([^`]+)`',archive.read('stackable/stackable.lst')) if 5092<=int(k)<=5100}
        rows=[]
        costs=Counter()
        for slot,key in enumerate(range(5092,5101),41):
            script=archive.read('stackable/'+index[key].lower())
            data=list(map(int,script.split(b'[int data]')[1].split(b'[/int data]')[0].split()))
            self.assertEqual((data[0],data[15:]),(7,[1,1183+key-5092,1,0]))
            rows.append((0,slot,key,1,0,b'',0))
            costs.update(dict(zip(data[1:15:2],data[2:15:2])))
        rows.extend((0,n,k,v,0,b'',0) for n,(k,v) in enumerate(costs.items(),73))
        self.db=self.root/'characters.json'
        rows.extend((0,slot,27106,700+slot,35,b'',0) for slot in range(9,14))
        peer=self.seed(rows)
        with closing(mysql_database.Session(self.db)) as db,db:
            db.execute('UPDATE character_items SET enhance_type=128 WHERE space=0 AND slot=9')
        test_town_presence.TownPresence.select(self,peer,0)
        for slot in range(41,50):
            peer.send(27,struct.pack('<IBHB',slot,0,1,1))
            k,op,row=peer.receive()
            self.assertEqual((k,op,row[:2]),(1,27,b'\x01\x08'),row)
            self.assertEqual(struct.unpack_from('<BHI',row,2+8*7),(1,slot,1183+slot-41))
            self.assertEqual(peer.receive()[:2],(0,14))
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT slot,item_id,additional FROM character_items WHERE space=0 AND slot>=41 ORDER BY slot').fetchall(),
                             [(slot,1183+slot-41,1) for slot in range(41,50)])
        # 沿用本次制作的全部九件道具。四个目标轮转一位，确保没有同属性扭转。
        peer.send(217,struct.pack('<HIHI',9,27106,41,1183))
        kind,cmd,b=peer.receive()
        self.assertEqual((kind,cmd,b[0]),(1,217,1))
        self.assertIn(b[9],range(1,5))
        self.assertEqual(peer.receive()[:2],(0,14))
        for mode in [0,1]:
            for i,option in enumerate([3,4,1,2]):
                slot=10+(i+mode)%4
                material=42+i+4*mode
                peer.send(218,struct.pack('<BHIHI',mode,slot,27106,material,1184+i+4*mode))
                value=300 if option<=2 else 5
                self.assertEqual(peer.receive(),(1,218,struct.pack('<BBHIHBH',1,mode,material,0,slot,option,value)))
                self.assertEqual(peer.receive()[:2],(0,14))
                self.assertEqual(self.state()[1][slot],(700+slot,0,option,value))
        self.assertEqual(sorted(self.state()[1]),list(range(9,14)))

    def test_full(self):
        """背包已满时确认购买和分解不会扣钱或销毁原物品。"""
        p=self.recipe_fixture(True)
        test_town_presence.TownPresence.select(self,p,0)
        before=self.state()
        for cmd,body in [(21,struct.pack('<III',5092,1,35)),(28,struct.pack('<HB',10,0))]:
            p.send(cmd,body)
            self.assertEqual(p.receive(),(1,cmd,bytes([0,4])))
            self.assertEqual(self.state(),before)

    def test_klonter_recipe(self):
        """从克伦特购买、右键制作、在同一格使用净化书，无需重登。"""
        from test_npc import ENTER,click
        from test_town_presence import enter_street,walk
        self.recipe_fixture().close()
        with closing(mysql_database.Session(self.db)) as db,db:
            db.execute('INSERT INTO character_area SELECT character_id,4,0,474,234,5 FROM characters')
            db.executemany('INSERT INTO dungeon_permissions SELECT character_id,?,1 FROM characters',[(2,),(26,)])
        def button(k):
            """通过控件命中区域点击。"""
            return [dict(type='click',control=k)]
        wait=[dict(type='wait_server')]
        events=ENTER+enter_street()+walk('Down',550)+walk('Right',6070)+click(448,218)
        events+=button('npc:shop')+button('shop:buy')+click(93,184)+button('trade:accept')+wait
        events+=[dict(type='key',key='Escape'),dict(type='key',key='I')]+button('inventory:page:1')
        events+=test_equipment.right_click(348,220)[:-1]+button('production:accept')+wait
        events+=test_equipment.right_click(348,220)[:-1]+click(348,220)+button('upgrade:accept')+wait
        self.ui(events,'recipe')
        money,bag=self.state()
        self.assertEqual(money,50000)
        self.assertIn(bag[9][2],range(1,5))
        self.assertNotIn(41,bag)
        self.assertTrue(set(range(73,80)).isdisjoint(bag))
