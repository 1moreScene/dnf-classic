"""整理、手动丢弃、数量窗和地面实例的真实频道验证。"""
from contextlib import closing
import mysql_database
import struct
import time
import unittest
import test_storage as storage
import test_party_combat as combat
from test_storage import open_storage, snapshot, right_click, confirm
from test_skill_quickslot import ENTER, drag, pointer
from test_ui_runtime import png
from reference_characters import region
from test_dungeon_session import gate_events


def click(name):
    """公共鼠标按下、释放。"""
    return dict(type='click', control=name)


def state(point, name):
    """按控件名读取离屏检查点。"""
    return point['ui']['states'][point['control_names'].index(name)]


def bag(point):
    """读取主背包的真实频道快照。"""
    return point['game_ui']['data']['inventory']['spaces']['0']


class OriginalInventory(unittest.TestCase):
    """与本地指定版本的原始指令比较，独立于 Rust 实现。"""

    def test_step_and_transfer(self):
        """执行数量步进到格式化入口，并直接调用物品虚表 +58 的实现。"""
        from reference_physics_exe import OriginalPhysics
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESI, UC_X86_REG_ESP
        m = OriginalPhysics()
        cpu = m.cpu
        sp = 0x200D000
        # 编辑区取文本与整数转换仅提供输入，比较、跳转和加减均由原指令执行。
        cpu.mem_write(0xBA2CD0, bytes.fromhex('8b01 c3'))
        cpu.mem_write(0xC5BC83, bytes.fromhex('8b442404 c3'))
        m.write_i(m.obj+12, m.vector)
        for cap in (2,7,9,10,11,30):
            m.write_i(m.obj+0x48, cap)
            for value in range(cap+1):
                m.write_i(m.vector, value)
                for start, stop, step in [(0xA7593F,0xA7596E,1),(0xA759C0,0xA759EC,-1),
                                          (0xA75A3D,0xA75A70,10),(0xA75AC2,0xA75AF2,-10)]:
                    cpu.reg_write(UC_X86_REG_ESP, sp)
                    cpu.reg_write(UC_X86_REG_ESI, m.obj)
                    cpu.emu_start(start,stop,count=50)
                    self.assertEqual(cpu.reg_read(UC_X86_REG_EAX),min(cap,max(0,value+step)))
        for attach in range(4):
            for sealed in (0,1):
                m.write_i(m.obj+0x2c,attach)
                m.write_i(m.obj+0x30,sealed)
                m.write_i(sp,m.stop)
                cpu.reg_write(UC_X86_REG_ESP,sp)
                cpu.reg_write(UC_X86_REG_ECX,m.obj)
                cpu.emu_start(0x48BE90,m.stop,count=20)
                self.assertEqual(cpu.reg_read(UC_X86_REG_EAX)&255,attach==0 or (attach==3 and sealed))


class InventorySession(unittest.TestCase):
    """隔离数据库与临时账号。"""
    setUp = storage.StorageSession.setUp
    tearDown = storage.StorageSession.tearDown
    start = storage.StorageSession.start
    stop = storage.StorageSession.stop
    peer = storage.StorageSession.peer
    ui = storage.StorageSession.ui
    seed = storage.StorageSession.seed

    def test_number(self):
        """不足十件的两端钳位，确认零直接关窗。按钮悬停和按下分别核验无光标的左边缘。"""
        self.seed([(0, 41, 1110, 7, 0, b'', 0)]).close()

        def capture(label):
            """截取相同逻辑时刻的按钮。"""
            return dict(type='checkpoint', name=label, screenshot=str(self.root/(label+'.png')))

        events = open_storage()+[click('inventory:page:1')]+right_click(348, 220)
        events += [dict(type='text', text='2'), click('stack-number:plus-ten'), snapshot('max'),
                   click('stack-number:minus-ten'), snapshot('min')]+confirm()+[snapshot('closed')]
        events += right_click(348, 220)+[pointer(200,100), capture('normal'), pointer(361,217),
                   capture('hover'), dict(type='mouse', down=True), capture('pressed'),
                   dict(type='mouse', down=False), dict(type='wait_server'), snapshot('put')]
        points = self.ui(events,'number')[0]['checkpoints']
        self.assertEqual(state(points['max'],'stack-number:input')['editor']['text'],'7')
        self.assertEqual(state(points['min'],'stack-number:input')['editor']['text'],'0')
        self.assertNotIn('stack-number:input',points['closed']['control_names'])
        self.assertEqual(bag(points['closed'])['41']['additional'],7)
        self.assertNotIn('41',bag(points['put']))
        x,y = state(points['normal'],'stack-number:ok')['position']
        self.assertEqual(len({region(b''.join(png(self.root/(label+'.png'))[2]),(x,y,16,20))
                              for label in ('normal','hover','pressed')}),3)

    def test_sort_destroy(self):
        """五分栏内压紧，快捷栏不动。取消、确认与部分销毁均通过真实鼠标释放。"""
        self.seed([(0,13,27000,123,25,b'',0),(0,4,1110,3,0,b'',0),
                   (0,45,1110,1,0,b'',0),(0,49,1110,6,0,b'',0)]).close()
        release = drag((348,220),(214,180))
        events = ENTER+[dict(type='key',key='I'),click('inventory:sort'),dict(type='wait_server'),snapshot('sorted')]
        events += release+[snapshot('ask'),click('discard:cancel'),snapshot('cancel')]
        events += release+[click('discard:accept'),dict(type='wait_server'),snapshot('equip'),click('inventory:page:1')]
        events += release+[snapshot('zero'),dict(type='text',text='2')]+confirm()
        events += [snapshot('count'),click('discard:accept'),dict(type='wait_server'),snapshot('done')]
        points=self.ui(events,'discard')[0]['checkpoints']
        for label in ('sorted','cancel'):
            self.assertEqual(bag(points[label])['9']['additional'],123)
            self.assertEqual(bag(points[label])['41']['additional'],7)
            self.assertEqual(bag(points[label])['4']['additional'],3)
            self.assertFalse({'13','45','49'}.intersection(bag(points[label])))
        self.assertNotIn('9',bag(points['equip']))
        self.assertEqual(state(points['zero'],'stack-number:input')['editor']['text'],'0')
        self.assertEqual(bag(points['count'])['41']['additional'],7)
        self.assertEqual(bag(points['done'])['41']['additional'],5)

    def test_denied(self):
        """城镇落地、过量销毁、过时模板、禁止丢弃和锁不得扣件。"""
        rows=[(0,41,1110,7,0,b'',0),(0,42,1,3,0,b'',0),(0,43,1110,5,0,b'',0)]
        peer=self.seed(rows)
        storage.test_town_presence.TownPresence.select(self,peer,0)
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('INSERT INTO character_item_locks SELECT character_id,0,43,0 FROM characters')
        currency,_=storage.loading_data(self.root,'装扮甲')
        main=[(slot,item,n,None,0) for _,slot,item,n,*_ in rows]
        check=storage.DungeonMachine().inventory(currency,[],main,7)
        peer.send(50,struct.pack('<hhBHIB',250,168,0,41,2,0))
        self.assertEqual(peer.receive(),(1,50,bytes([0,23,0])))
        for slot,item,n in ((41,1110,8),(41,1110,0),(41,1,1),(42,1,1),(43,1110,1)):
            peer.send(18,struct.pack('<BBHHIII',0,1,1,slot,item,n,check))
            self.assertEqual(peer.receive(),(1,18,bytes([0,23,0])))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT slot,item_id,additional FROM character_items ORDER BY slot').fetchall(),
                             [r[1:4] for r in rows])

    def test_cube_label(self):
        """真实丢出十七个无色小晶块，检查地面文字、背包余量与界面隐藏键。"""
        self.seed([(0,73,3037,20,0,b'',0)]).close()
        events = gate_events() + [click('worldmap-dungeon-0'), dict(type='wait_server'),
                 dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                 dict(type='tick', milliseconds=2400), dict(type='key', key='I'), click('inventory:page:2')]
        events += drag((348,220),(214,180)) + [dict(type='key',key='Period'),
                  dict(type='text',text='17')] + confirm()
        events += [dict(type='key',key='I'), dict(type='tick',milliseconds=600),
                   dict(type='key',key='Tab'), snapshot('tab'), dict(type='key',key='。'), snapshot('hidden'),
                   dict(type='key',key='Period'), snapshot('restored')]
        points = self.ui(events, 'cube-label')[0]['checkpoints']
        for label in ('tab', 'restored'):
            self.assertIn('hud:background', points[label]['control_names'])
        self.assertNotIn('hud:background', points['hidden']['control_names'])
        point = points['restored']
        self.assertEqual(bag(point)['73']['additional'], 3)
        item, = [v for v,_ in point['dungeon']['battle']['ground'] if v['index']==3037]
        self.assertEqual(item['additional'], 17)
        self.assertEqual(state(point, 'drop-name-'+str(item['uid']))['text'], '无色小晶块(17个)')

    def test_drop(self):
        """首房释放装备，核验通知坐标、品质、耐久与落地。"""
        self.seed([(0,9,27000,123,25,b'',0),(0,10,27044,34,12,b'',0),
                   (0,11,27044,56,14,b'',0),(0,41,1110,7,0,b'',0)]).close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE character_items SET sealed=1 WHERE slot=11')
        events=gate_events()+[click('worldmap-dungeon-0'),dict(type='wait_server'),
                dict(type='tick',milliseconds=1000),dict(type='wait_server'),
                dict(type='tick',milliseconds=2400),dict(type='key',key='I'),snapshot('ready')]
        events+=drag((348,220),(214,180))+[snapshot('drop'),dict(type='tick',milliseconds=600),snapshot('floor')]
        events+=drag((378,220),(214,180))+[snapshot('opened'),click('discard:cancel')]
        events+=drag((408,220),(214,180))+[snapshot('sealed'),click('inventory:page:1')]
        events+=drag((348,220),(214,180))+[snapshot('partial'),dict(type='text',text='3')]+confirm()+[snapshot('split')]
        points=self.ui(events,'drop')[0]['checkpoints']
        self.assertIn('hud:background', points['split']['control_names'])
        self.assertNotIn('9',bag(points['drop']))
        for label,height in [('drop',60),('floor',0)]:
            item,position=next(row for row in points[label]['dungeon']['battle']['ground'] if row[0]['index']==27000)
            self.assertEqual((item['additional'],item['durability']),(123,25))
            self.assertEqual(position[2],height)
        self.assertIn('discard:accept',points['opened']['control_names'])
        self.assertEqual(bag(points['sealed'])['10']['sealed'],0)
        self.assertNotIn('11',bag(points['sealed']))
        self.assertEqual(state(points['partial'],'stack-number:input')['editor']['text'],'7')
        self.assertEqual(bag(points['split'])['41']['additional'],4)
        self.assertIn((1110,3),[(v['index'],v['additional']) for v,_ in points['split']['dungeon']['battle']['ground']])


class PickupSession(unittest.TestCase):
    """组队测试只替换选角前的库存，加载值交给原 EXE 独立计算。"""
    setUp = combat.PartyCombat.setUp
    start = combat.PartyCombat.start
    stop = combat.PartyCombat.stop
    tearDown = combat.PartyCombat.tearDown
    peer = combat.PartyCombat.peer
    player = combat.PartyCombat.player
    command = combat.PartyCombat.command
    read = combat.PartyCombat.read
    invite = combat.PartyCombat.invite
    update = combat.PartyCombat.update
    gate = combat.PartyCombat.gate
    loading = combat.PartyCombat.loading
    ready = combat.PartyCombat.ready

    def test_pickup_carry_limit(self):
        """第二席已有 999 个时不能收两件，第一席仍可拾回相同地面实例。"""
        stacks = [('同图甲', 41, 2), ('同图乙', 3, 999)]
        items = (1005, 1025)

        def select_with_stack(peer, slot):
            """两个角色的背包都留有空格，第二席只在快捷栏放置同编号物品。"""
            with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
                db.executemany("INSERT IGNORE INTO character_items(character_id,space,slot,item_id,additional) "
                               "SELECT character_id,0,?,?,? FROM characters WHERE name=?",
                               [(first + offset, item, amount, name) for name, first, amount in stacks
                                for offset, item in enumerate(items)])
            combat.PartyCombat.select(self, peer, slot)

        self.select = select_with_stack
        users, masks = self.loading(2)
        for index, (name, first, amount) in enumerate(stacks):
            currency, _ = combat.party.loading_data(self.root, name)
            rows = [(first + offset, item, amount, None, 0) for offset, item in enumerate(items)]
            check = combat.party.DungeonMachine().inventory(currency, [], rows, 0x5566)
            masks[index] = struct.pack('<I', check) + masks[index][4:]
        self.ready(users, masks)
        a, b = users
        for slot, item in enumerate(items, 41):
            self.command(a, 50, struct.pack('<hhBHIB', 250, 168, 0, slot, 2, 0), struct.pack('<BBHI', 1, 0, slot, 2))
            self.read(a, 14)
            drop = self.read(a, 40)
            self.assertEqual(drop, self.read(b, 40))
            source = drop[:2] + bytes(14)
            if item == 1005:
                # 普通物品直接拾取失败后，地面 UID 仍然有效。
                self.command(b, 46, source, bytes([0, 4]))
                self.command(a, 46, source)
            else:
                # 狂龙之吼按品级掷骰，发起拾取的第二席已超额，只有第一席有资格。
                self.command(b, 46, source)
            picked = self.read(a, 39)
            self.assertEqual(picked, self.read(b, 39))
            self.assertEqual((picked[5], struct.unpack_from('<H', picked, 8)[0]), (0, a.actor))
            self.read(a, 14)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute("SELECT slot,item_id,additional FROM character_items ORDER BY slot").fetchall(),
                             [(3, 1005, 999), (4, 1025, 999), (41, 1005, 2), (42, 1025, 2)])

    def select(self, peer, slot):
        """第一席物品栏已满，快捷栏有一件封装装备，背包内有同模板的已解封实例。"""
        if not hasattr(self,'expires'):
            self.expires=int(time.time())+12
            with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
                db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                               'SELECT character_id,0,?,27044,11,12 FROM characters',[(n,) for n in range(9,41)])
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional,attribute,durability,'
                           'sealed,enhance_type,enhance_value,acquired_at,expires_at) '
                           'SELECT character_id,0,3,27044,132,4,19,1,1,7,?,? FROM characters',(self.expires-3600,self.expires))
        combat.PartyCombat.select(self,peer,slot)

    def test_transfer(self):
        """未封装拒绝，快捷栏装备经第二席拾取后仍是原实例，重复拾取失败。"""
        users,masks=self.loading(2)
        currency,_=combat.party.loading_data(self.root,'同图甲')
        rows=[(3,27044,1,4,19)]+[(n,27044,1,0,12) for n in range(9,41)]
        check=combat.party.DungeonMachine().inventory(currency,[],rows,0x5566)
        masks[0]=struct.pack('<I',check)+masks[0][4:]
        self.ready(users,masks)
        a,b=users
        for slot,amount in ((9,1),(3,2)):
            self.command(a,50,struct.pack('<hhBHIB',250,168,0,slot,amount,0),bytes([0,23,0]))
        self.command(a,50,struct.pack('<hhBHIB',250,168,0,3,1,0),struct.pack('<BBHI',1,0,3,1))
        self.read(a,14)
        body=self.read(a,40)
        self.assertEqual(body,self.read(b,40))
        uid=struct.unpack_from('<H',body)[0]
        self.assertEqual(body,struct.pack('<HhhHIBIHIBH',uid,250,168,a.actor,27044,0,132,19,0,1,7))
        source=struct.pack('<H14x',uid)
        self.command(b,46,source)
        picked=self.read(a,39)
        self.assertEqual(self.read(b,39),picked)
        self.assertEqual(struct.unpack_from('<HHB',picked,8),(b.actor,9,0))
        self.read(b,14)
        self.command(b,46,source,bytes([0,21]))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT name,slot,item_id,additional,attribute,durability,sealed,enhance_type,'
                       'enhance_value,acquired_at,expires_at FROM character_items JOIN characters USING(character_id) '
                       'WHERE sealed=1').fetchall(),[('同图乙',9,27044,132,4,19,1,1,7,self.expires-3600,self.expires)])
        # 接收者不再发送任何命令，仍应在原实例期限收到删除通知。
        b.sock.settimeout(20)
        removed=self.read(b,14)
        self.assertEqual(struct.unpack_from('<BHHI',removed),(0,1,9,0xffffffff))

