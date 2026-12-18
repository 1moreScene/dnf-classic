"""城镇 NPC 拾取、商店及本地 EXE 报价与频道持久化的独立验证。"""
from contextlib import closing
import sqlite3
import struct
import unittest

from reference_skill_exe import OriginalSkills
import test_equipment
from test_skill_quickslot import ENTER, pointer
import test_town_presence
from test_town_presence import enter_street


def click(x, y):
    """按真实鼠标按下及释放选择场地目标。"""
    return [pointer(x, y), dict(type='mouse', down=True), dict(type='mouse', down=False)]


def cost(machine, base, grade, current, maximum=35, rate=1.0):
    """只在隔离 x86 内存执行原 459C30，传入 EQU 读出的基价、耐久、品级和倍率。"""
    bits = struct.unpack('<I', struct.pack('<f', rate))[0]
    return machine.call(0x459c30, [base, current, maximum, grade, 0, bits])


class NpcSession(unittest.TestCase):
    """每个用例单独建角，物品只预置于临时数据库。"""
    setUp, tearDown = test_equipment.EquipmentSession.setUp, test_equipment.EquipmentSession.tearDown
    start, stop = test_equipment.EquipmentSession.start, test_equipment.EquipmentSession.stop
    peer, seed, ui = test_equipment.EquipmentSession.peer, test_equipment.EquipmentSession.seed, test_equipment.EquipmentSession.ui

    def prepare(self, gold):
        """穿戴、快捷格和背包各放一把有不同品质种子的短剑。"""
        self.db = self.root / 'characters.sqlite'
        peer = self.seed([(3, 9, 27000, 789, 1, b'', 0), (0, 3, 27001, 911, 10, b'', 0),
                          (0, 9, 27004, 123, 0, b'', 0)])
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute('INSERT INTO character_progress(character_id,gold) SELECT character_id,? FROM characters', (gold,))
        return peer

    def state(self):
        """读取提交结果，检查余额、种子及耐久。"""
        with closing(sqlite3.connect(self.db)) as db:
            return (db.execute('SELECT gold FROM character_progress').fetchone()[0],
                    db.execute('SELECT additional,durability FROM character_items ORDER BY space,slot').fetchall())

    def student(self,level=1):
        """从空技能栏、已给定 SP 的角色开始，排除 CHR 初始技能的影响。"""
        peer=self.prepare(10000)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("UPDATE characters SET level=?",(level,))
            db.execute("UPDATE character_progress SET skill_points=35,sp_awarded_level=?",(level,))
        return peer

    def test_skills(self):
        """同一技能先检查前置，再消费 SP、分配主动与被动槽，拒绝重复和跨级。"""
        p=self.student(2)
        test_town_presence.TownPresence.select(self,p,0)
        def learn(n):
            """原版单树只向频道发送一个技能字节。"""
            p.send(31,bytes([n]))
            return p.receive()
        self.assertEqual(learn(28),(1,31,bytes([0,0x12])))
        self.assertEqual(learn(5),(1,31,bytes([1,10,0,0,5,1])))
        self.assertEqual(learn(5),(1,31,bytes([0,0x12])))
        self.assertEqual(learn(28),(1,31,bytes([1,0,0,132,28,1])))
        self.assertEqual(learn(28),(1,31,bytes([0,0x12])))
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT skill_points FROM character_progress").fetchone(),(0,))
            self.assertEqual(db.execute("SELECT skill_id,slot_index FROM character_skill_slots ORDER BY skill_id").fetchall(),[(5,0),(28,132)])

        p.close()
        self.stop()
        self.start()
        p=self.peer()
        p.roster()
        p.send(4,b'\x00')
        self.assertEqual(p.receive()[:2],(1,4))
        msg=p.read_player_sync()[-1][1]
        self.assertEqual(msg[:3],bytes((0,0,2)))
        self.assertEqual(set(struct.iter_unpack('<BBB',msg[3:-1])),{(0,5,1),(132,28,1)})

    def test_panel_slot_rules(self):
        """命令 30 在技能页与技能栏之间互换，拒绝错页、被动技能进入快捷栏和公会保留槽。"""
        peer = self.student(2)
        test_town_presence.TownPresence.select(self, peer, 0)
        for skill in (5, 28):
            peer.send(31, bytes([skill]))
            self.assertEqual(peer.receive()[2][0], 1)
        for source, target, ok in [(0, 6, False), (0, 204, False), (132, 1, False),
                                   (0, 132, False), (0, 133, True), (133, 216, True)]:
            peer.send(30, bytes([source, target]))
            reply = bytes([1, target, source]) if ok else bytes([0, 0x15])
            self.assertEqual(peer.receive(), (1, 30, reply))
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT skill_id,slot_index FROM character_skill_slots ORDER BY skill_id").fetchall(),[(5,216),(28,132)])

    def test_skill_inventory(self):
        """学习鬼斩后打开技能窗口，在两个真实窗口共存时换页和拖动，核对回包与落库。"""
        from test_skill_quickslot import drag, bar
        import shutil
        from test_pvf import ROOT
        self.student().close()
        events = ENTER + enter_street() + click(30,235)
        events += [dict(type='click',control=k) for k in ('npc:learn','learn:page:3','learn:skill:5','learn:accept')]
        toggle = [dict(type='key', key='K')]
        events += [dict(type='wait_server')]
        events += [dict(type='click',control='skills:page:4'),dict(type='checkpoint', name='common'),
                   dict(type='click',control='skills:page:3')]
        events += drag((390,453),(365,135)) + [dict(type='checkpoint',name='moved')]
        events += toggle + [dict(type='checkpoint',name='closed')] + toggle
        result, output = self.ui(events,'skill-inventory')
        folder = ROOT/'artifacts'/'quest-testing'
        folder.mkdir(parents=True,exist_ok=True)
        shutil.copyfile(output,folder/'skill-inventory.png')
        states = result['checkpoints']
        self.assertEqual([s['slot'] for s in states['common']['game_ui']['skill_inventory']],list(range(174,216)))
        self.assertIn('learn:skill:5',states['common']['control_names'])
        self.assertNotIn(0,bar(states['moved']))
        self.assertEqual(states['moved']['game_ui']['skill_inventory'][0]['icon']['id'],5)
        self.assertFalse(states['closed']['game_ui']['skill_inventory'])
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute('SELECT skill_id,slot_index FROM character_skill_slots').fetchall(),[(5,132)])

    def test_skill_contract(self):
        """K 窗口打开商城后仅定位契约，退出时保留原页签且不创建订单。"""
        self.student().close()
        events=ENTER+enter_street()+[dict(type='key',key='K'),dict(type='click',control='skills:page:4'),
            dict(type='click',control='skills:contract'),dict(type='checkpoint',name='shop'),
            dict(type='click',control='cash:exit'),dict(type='checkpoint',name='back')]
        checkpoints=self.ui(events,'skill-contract')[0]['checkpoints']
        self.assertIn('cash:slots',checkpoints['shop']['control_names'])
        self.assertNotIn('skills:contract',checkpoints['shop']['control_names'])
        self.assertIn('skills:contract',checkpoints['back']['control_names'])
        self.assertEqual([s['slot'] for s in checkpoints['back']['game_ui']['skill_inventory']],list(range(174,216)))

    def test_teacher(self):
        """点击林纳斯学习技能，取消后再学习，核对角色 SP 和槽位。"""
        self.student().close()
        def press(k):
            """通过真实控件发送一次按下和释放。"""
            return [dict(type='click',control=k)]
        events=ENTER+enter_street()+click(30,235)+press('npc:learn')+[dict(type='checkpoint',name='first')]+press('learn:page:3')
        events+=[pointer(137,162),dict(type='checkpoint',name='offers')]+press('learn:skill:5')+press('learn:cancel')+press('learn:skill:5')
        events+=press('learn:accept')+[dict(type='wait_server'),dict(type='checkpoint',name='learned')]
        checkpoints=self.ui(events,'learner')[0]['checkpoints']
        self.assertNotIn('learn:skill:5',checkpoints['first']['control_names'])
        self.assertIn('skills:contract',checkpoints['first']['control_names'])
        self.assertIn('learn:skill:28:prerequisite',checkpoints['offers']['control_names'])
        tip = checkpoints['offers']['ui']['skill_info']
        self.assertEqual((tip['skill'],tip['learned_level'],tip['level']),(5,0,1))
        result=checkpoints['learned']
        self.assertIn('learn:skill:5',result['control_names'])
        self.assertNotIn('learn:accept',result['control_names'])
        self.assertIn('learn:skill:5:sp',result['control_names'])
        self.assertNotIn('learn:skill:5:prerequisite',result['control_names'])
        self.assertNotIn('learn:skill:28:prerequisite',result['control_names'])
        self.assertIn('learn:skill:28:need',result['control_names'])
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT skill_points FROM character_progress").fetchone(),(10,))
            self.assertEqual(db.execute("SELECT skill_id,slot_index FROM character_skill_slots").fetchall(),[(5,0)])

    def ship(self,unlocked):
        """把临时角色的登录城镇设置为根特，任务状态由选角响应同步。"""
        p=self.prepare(10000)
        with closing(sqlite3.connect(self.db)) as db,db:
            db.execute("INSERT INTO character_area SELECT character_id,6,4,474,234,5 FROM characters")
            if unlocked:
                db.execute("INSERT INTO character_completed_quests SELECT character_id,4414 FROM characters")
        return p

    def test_travel(self):
        """核对任务完成位、出发地图、双向目的地，以及错误坐标的拒绝响应。"""
        from test_town_presence import position,users
        peer=self.ship(True)
        peer.send(4,b'\x00')
        kind,op,body=peer.receive()
        self.assertEqual((kind,op,body[0]),(1,4,1))
        actor=struct.unpack_from('<H',body,9)[0]
        start=18+5*body[17]+4+60
        self.assertEqual(body[start:start+70],struct.pack('<BBI',1,6,64)+bytes(61)+bytes([1,0,0]))
        self.assertEqual(body[start+70],6)
        peer.read_player_sync()
        peer.send(37,position(474,234,speed=0))
        for opcode in (3,12,23,24):
            self.assertEqual(peer.receive()[:2],(0,opcode))

        def travel(town,area,x,y,ok=True):
            """用原命令 38 和两条通知校验同一组坐标。"""
            data=struct.pack('<BBHHB',town,area,x,y,5)
            peer.send(38,data)
            self.assertEqual(peer.receive(),(1,38,bytes([0,int(not ok)])))
            if ok:
                row=struct.pack('<H',actor)+data+bytes([3])
                self.assertEqual(peer.receive(),(0,23,row))
                self.assertEqual(peer.receive(),(0,24,users(row)))
        travel(3,6,272,272,False)
        peer.send(37,position(474,325))
        travel(6,1,1172,159)
        peer.send(37,position(830,345))
        travel(6,0,886,149)
        travel(3,6,273,272,False)
        travel(3,6,272,272)
        travel(6,0,390,270)

    def board(self,unlocked):
        """在根特工坊和市场按实际通路行走，点开马琳·基希卡的区域移动。"""
        from test_town_presence import walk
        self.ship(unlocked).close()
        return (ENTER+enter_street()+walk('Down',550)+walk('Left',1530)+walk('Down',690)
                +walk('Down',640)+walk('Left',2220)+click(265,205)+[dict(type='click',control='npc:travel')])

    def test_travel_locked(self):
        """任务未完成时只能看到原提示。"""
        result=self.ui(self.board(False),'locked')[0]
        self.assertIn('终于开启的天界之门',result['flow']['modal']['message'])
        self.assertNotIn('travel:accept',result['control_names'])
        self.assertEqual(result['town']['entry']['town'],6)

    def test_travel_ui(self):
        """取消后重选，往返根特市场与西海岸，核对实际入场位置。"""
        events=self.board(True)+[dict(type='click',control='travel:cancel'),dict(type='checkpoint',name='cancel')]
        for y,n in [(205,'west'),(230,'gent')]:
            events+=click(265,y)+[dict(type='click',control='npc:travel'),dict(type='click',control='travel:accept'),
                    dict(type='wait_server'),dict(type='tick',milliseconds=6000),dict(type='checkpoint',name=n)]
        points=self.ui(events,'ship')[0]['checkpoints']
        for name,town,area,point in [('cancel',6,0,[886,149]),('west',3,6,[272,272]),('gent',6,0,[390,270])]:
            entry=points[name]['town']['entry']
            self.assertEqual((entry['town'],entry['area'],entry['position']),(town,area,point))
            self.assertNotIn('travel:accept',points[name]['control_names'])

    def test_trade(self):
        """按 SHP 索引购入材料、装备和设计图，出售时核对数量及三字段和。"""
        p=self.prepare(200000)
        test_town_presence.TownPresence.select(self,p,0)

        def trade(cmd,body,ok):
            """交易成功后还应收到最终的物品通知。"""
            p.send(cmd,body)
            k,op,row=p.receive()
            self.assertEqual((k,op,row[0]),(1,cmd,int(ok)),row)
            if ok:
                self.assertEqual(p.receive()[:2],(0,14))
                return struct.unpack_from('<I',row,1)[0]

        for item,count,shop in [(3175,0,2),(3175,1,1000),(3175,1,35),(27001,2,2),(1016,1,1000)]:
            trade(21,struct.pack('<III',item,count,shop),False)
        self.assertEqual(trade(21,struct.pack('<III',3175,8,2),True),199920)
        trade(24,struct.pack('<BHHI',0,73,3,75),False)
        self.assertEqual(trade(24,struct.pack('<BHHI',0,73,3,76),True),199926)
        self.assertEqual(trade(21,struct.pack('<III',27001,1,2),True),197826)
        self.assertEqual(trade(21,struct.pack('<III',5092,1,35),True),47826)
        trade(21,struct.pack('<III',5092,1,35),False)
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute('SELECT slot,item_id,additional FROM character_items WHERE slot>10 ORDER BY slot').fetchall(),
                             [(41,5092,1),(73,3175,5)])
            self.assertEqual(db.execute('SELECT durability FROM character_items WHERE slot=10').fetchone(),(35,))

    def test_shop_ui(self):
        """鼠标切换购买和出售，先取消一笔，再通过两次确认买入并卖出。"""
        self.prepare(10000).close()
        def button(name):
            """点击按钮声明的原命中区。"""
            return [dict(type='click',control=name)]
        actions=ENTER+enter_street()+click(30,235)+button('npc:shop')
        actions+=button('shop:buy')+[dict(type='checkpoint',name='buy')]+click(93,214)+button('trade:cancel')
        actions+=button('shop:buy')+click(93,214)+button('trade:accept')+[dict(type='wait_server')]
        actions+=button('shop:sell')+[dict(type='checkpoint',name='sell')]+click(378,220)+button('trade:accept')
        actions+=[dict(type='wait_server')]
        points=self.ui(actions,'trade')[0]['checkpoints']
        self.assertIn(points['buy']['ui']['cursor']['frame'],range(64,68))
        self.assertIn(points['sell']['ui']['cursor']['frame'],range(68,72))
        self.assertEqual(len(self.state()[1]),3)
        self.assertGreater(self.state()[0],7900)
        self.assertLess(self.state()[0],10000)

    def test_repair(self):
        """实测单件、全修、重复请求、满耐久、非法空间和快速栏范围。"""
        m = OriginalSkills()
        self.assertEqual(cost(m, 12345, 25, 10, 40, 1.5), 4166)
        p = self.prepare(1000)
        test_town_presence.TownPresence.select(self, p, 0)
        for space, slot in [(1, 9), (0, 0), (3, 23), (0, 11)]:
            p.send(25, struct.pack('<BH', space, slot))
            self.assertEqual(p.receive(), (1, 25, bytes([0, 17])))
        gold = 1000 - cost(m, 560, 1, 1) - cost(m, 1680, 3, 10)
        for _ in range(2):
            p.send(25, struct.pack('<BH', 0, 65535))
            self.assertEqual(p.receive(), (1, 25, struct.pack('<BIBH', 1, gold, 0, 65535)))
            self.assertEqual(self.state(), (gold, [(911, 35), (123, 0), (789, 35)]))
        gold -= cost(m, 4800, 6, 0)
        p.send(25, struct.pack('<BH', 0, 9))
        self.assertEqual(p.receive(), (1, 25, struct.pack('<BIBH', 1, gold, 0, 9)))
        self.assertEqual(self.state(), (gold, [(911, 35), (123, 35), (789, 35)]))

    def test_town_windows(self):
        """镜像赛丽亚和铁匠共用 NPC 指针，菜单遮挡、对话、单件和全部修理均经过公共窗口。"""
        def snap(name):
            """截取当前页面控件和实际渲染游标。"""
            return dict(type='checkpoint', name=name)

        def button(name):
            """通过控件名字定位实际按钮。"""
            return [dict(type='click', control=name)]

        self.prepare(10000).close()
        esc = dict(type='key', key='Escape')
        actions = ENTER + [pointer(372,199), snap('hover'), dict(type='tick', milliseconds=180),
                           snap('hover2'), pointer(242,150), snap('out')]
        actions += click(373,202) + [snap('menu')] + button('npc:talk') + [snap('talk'),esc]
        actions += enter_street() + [pointer(30,130),snap('chat'),pointer(104,130),snap('skills'),pointer(30,235),snap('linus')]
        actions += click(30,235) + button('npc:shop') + button('shop:repair') + [snap('repair')]
        actions += click(348,220) + button('repair:cancel') + [snap('cancel')]
        actions += button('shop:repair') + click(348,220) + button('repair:accept')
        actions += [dict(type='wait_server'),snap('single')] + button('shop:all')
        actions += button('repair:accept') + [dict(type='wait_server'),snap('all'),esc,snap('exit')]
        result = self.ui(actions,'town')[0]['checkpoints']
        cursor = lambda name: result[name]['ui']['cursor']['frame']
        self.assertIn(cursor('hover'),range(120,124))
        self.assertEqual(cursor('hover2'),120 + (cursor('hover')+1)%4)
        self.assertEqual(cursor('out'),62)
        self.assertEqual(cursor('menu'),62)
        self.assertIn('npc-dialog:body',result['talk']['control_names'])
        self.assertEqual(cursor('chat'),62)
        self.assertIn(cursor('skills'),range(220,223))
        self.assertIn(cursor('linus'),range(120,124))
        self.assertEqual(cursor('repair'),9)
        self.assertNotIn('repair:accept',result['cancel']['control_names'])
        self.assertNotIn('shop:all',result['exit']['control_names'])
        self.assertEqual(self.state(),(9344,[(911,35),(123,35),(789,35)]))

    def test_rollback(self):
        """余额不足及批处理中第二件失效时，第一件也不得写入。"""
        p = self.prepare(1)
        test_town_presence.TownPresence.select(self, p, 0)
        before = self.state()
        p.send(25, bytes([0, 255, 255]))
        self.assertEqual(p.receive(), (1, 25, bytes([0, 10])))
        self.assertEqual(self.state(), before)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute('UPDATE character_progress SET gold=1000')
            db.execute('UPDATE character_items SET expires_at=1 WHERE space=0 AND slot=3')
        before = self.state()
        p.send(25, bytes([0, 255, 255]))
        self.assertEqual(p.receive(), (1, 25, bytes([0, 17])))
        self.assertEqual(self.state(), before)


class NpcMaterials(unittest.TestCase):
    """独立核对重封包的目录、来源及正文。"""

    def test_registry(self):
        """独立遍历 MAP 的 NPC 段，验证每个可加载人物的动画、头像和全部商店声明。"""
        import json
        import re
        from collections import Counter
        from reference_npk import ROOT
        from reference_pvf import Archive
        from town_area_resources import parse
        root=ROOT/'dnf-client'
        a=Archive.open(root/'Script.pvf')
        def registry(folder,ext):
            """保持登记表原始编号，不用文件名推测编号。"""
            data=a.read(folder+'/'+folder+'.lst')
            return {int(k):folder+'/'+path.decode('ascii').lower() for k,path in
                    re.findall(rb'([0-9]+)\s+`([^`]+\.'+ext+rb')`',data,re.I)}
        actors=registry('npc',b'npc')
        shops=registry('itemshop',b'shp')
        available=set()
        for name in ('npc','storage','ui','item-summon'):
            available.update(json.loads((root/(name+'-resources.json')).read_bytes())['image_candidates'])
        self.assertEqual((len(actors),len(shops)),(65,42))
        self.assertEqual([k for k,v in actors.items() if v not in a.by_path],[16])
        for k,script in actors.items():
            if script not in a.by_path:
                continue
            doc=a.read(script)
            path=re.search(rb'\[field animation\]\s*`([^`]+)`',doc,re.I)[1].decode('ascii').lower()
            ani=parse(a.read('npc/'+path))
            for image in ani['image_paths']:
                if image['text']:
                    self.assertIn('sprite/'+image['text'].lower(),available,script)
            for face in re.findall(rb'\[popup face\]\s*`([^`]+)`',doc,re.I):
                self.assertIn('sprite/'+face.decode('ascii').lower(),available,script)
            for key in re.findall(rb'`\[(?:item ?shop|product item)\]`\s+(\d+)',doc,re.I):
                self.assertIn(shops[int(key)],a.by_path)
        occurrences=Counter()
        missing=set()
        for path in a.by_path:
            if not path.endswith('.map') or path.startswith('sample/'):
                continue
            for block in re.findall(rb'\[npc\](.*?)\[/npc\]',a.read(path),re.I|re.S):
                for raw in re.findall(rb'(-?\d+)\s+`\[(?:right|left)\]`',block,re.I):
                    key=int(raw)
                    occurrences[key]+=1
                    if key not in actors:missing.add(path)
        self.assertEqual(missing,{'map/hendonmyre/jap_replace/hendon.map'})
        self.assertEqual(set(occurrences)-actors.keys(),{43,*range(46,55)})
        self.assertEqual(sum(occurrences.values()),355)
        self.assertEqual([occurrences[n] for n in (1000,1001,1005)],[175,72,6])

    def test_entries(self):
        """用两个读取器核对清单，逐条与原包比对。"""
        import json
        import subprocess
        from reference_npk import ROOT, filename_key, read_index, sha256
        from version_manifest import load_sources
        root = ROOT / 'dnf-client'
        source = load_sources()['client']
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        for manifest in ['npc-resources.json', 'npc-skill-resources.json', 'npc-service-resources.json', 'cash-shop-resources.json', 'mail-resources.json', 'npc-audio.json', 'upgrade-resources.json', 'upgrade-audio.json', 'town-agit-resources.json']:
            for package in json.loads((root/manifest).read_bytes())['packages']:
                name = package.get('output') or package['path']
                target = root / name
                original = source / (package.get('source') or name.replace('/npc_', '/').replace('/upgrade_', '/'))
                self.assertEqual(sha256(target), package['sha256'])
                self.assertEqual(sha256(original), package['source_sha256'])
                rows = json.loads(subprocess.check_output([ROOT/'target/debug/npk-tool', 'list', target]))
                with original.open('rb') as src, target.open('rb') as dst:
                    table = {r['path'].lower():r for r in read_index(src, original.stat().st_size, key)}
                    entries = read_index(dst, target.stat().st_size, key)
                    self.assertEqual([(r['path'], r['offset'], r['length']) for r in rows],
                                     [(r['path'], r['offset'], r['bytes']) for r in entries])
                    self.assertCountEqual([r['path'].lower() for r in entries],
                                          [(e if isinstance(e,str) else e['path']).lower() for e in package['entries']])
                    for row in entries:
                        old = table[row['path'].lower()]
                        src.seek(old['offset'])
                        dst.seek(row['offset'])
                        self.assertEqual(src.read(old['bytes']), dst.read(row['bytes']))
