"""按本机原版索引、原 EXE 代码和独立 TCP 客户端核对任务。"""
from contextlib import closing
import hashlib
import re
import mysql_database
import struct
import subprocess
import unittest
from reference_pvf import Archive
from test_pvf import ROOT
import test_equipment
import test_town_presence
import test_dungeon_battle


class QuestSources(unittest.TestCase):
    """独立拆分原始 QST 的条目长度和类型。"""

    def test_catalog(self):
        """核对每条索引、前置组、对白、掉落、奖励和目标的类型与长度。"""
        archive = Archive((ROOT / 'dnf-client/Script.pvf').read_bytes())
        paths = re.findall(rb'(?m)^\s*(\d+)\s+\x60([^\x60]+)\x60', archive.read('quest/quest.lst'))
        result = subprocess.run(['cargo','run','--offline','--quiet','-p','dnf-pvf','--example','quest_catalog'],
                                cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True)
        rows = [list(map(int, line.split())) for line in result.stdout.splitlines()]
        actual = {i:values for i,*values in rows}
        self.assertEqual(len(paths), 2016)
        self.assertEqual(len(paths), len(rows))
        self.assertEqual(set(actual), {int(i) for i,_ in paths})
        for key, raw in paths:
            source = archive.read('quest/' + raw.decode('cp949').lower()).decode('cp949')
            fields = re.findall(r'(?ms)^\[([^/\]\r\n][^\]\r\n]*)\](.*?)(?=^\[|\Z)', source)
            single = {tag: re.findall(r'\x60[^\x60]*\x60|\S+', contents) for tag,contents in fields}
            grade = ['normaly repeat','common unique','epic','achievement','daily'].index(single['grade'][0][2:-2])
            objective = ['seeking','condition under clear','hunt monster','clear map','meet npc','pvp rank','hunt enemy'].index(single['type'][0][2:-2])
            reward = {'item':0,'grow type':1,'awakening type':2,'hell challenge':3,'creature evolution':10,'expert job':20}[single.get('reward type',['`[item]`'])[0][2:-2]]
            expected = [grade,objective,reward,len(single['int data']),len(single['reward int data']),
                        len(single.get('reward selection int data',[]))//2,source.count('[pre required quest]'),source.count('[dialog]')]
            for tag,width in [('monster reward item',7),('enemy reward item',8),('clear reward item',6),('depend give item',2),('target character',3)]:
                size = len(single.get(tag,[]))
                self.assertEqual(size % width,0,(key,tag))
                expected.append(size//width)
            self.assertEqual(actual[int(key)],expected,(key,raw))

    def test_exe(self):
        """检查 EXE 版本、QST 比较字串、进度位宽和分类表。"""
        from exe_disasm import load_pe
        data,_,_,offset = load_pe(ROOT/'raw-exe/DNF.exe')
        self.assertEqual(hashlib.sha256(data).hexdigest(),'93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a')
        for va,tag in [(0x915667,'pre required quest'),(0x91570d,'collision quest'),(0x915a37,'seeking'),
                       (0x915a57,'condition under clear'),(0x915a7b,'hunt monster'),(0x915a9f,'clear map'),
                       (0x915ac3,'meet npc'),(0x915ae7,'pvp rank'),(0x915b0b,'hunt enemy'),(0x915f49,'collision reward int data')]:
            op,ptr = struct.unpack_from('<BI',data,offset(va))
            self.assertEqual(op,0x68)
            self.assertTrue(data.startswith(('['+tag+']\0').encode('utf-16le'),offset(ptr)))
        self.assertEqual(struct.unpack_from('<8I',data,offset(0x55250c)),(0x5524bb,0x5524c2,0x5524c9,0x5524d0,0x5524d7,0x5524db,0x5524e2,0x5524e9))
        for va in (0x55220b,0x55221d,0x552230):
            self.assertIn(struct.pack('<I',511),data[offset(va):offset(va)+6])
        # 945A7F 以物件模板号匹配建筑目标，5533FE 只发送行标志，不传入任意剩余量。
        for va,target in [(0x945a7f,0x5532f0),(0x5533fe,0x552940),(0xa71190,0x553610),
                          (0x416f16,0xa21fc0),(0x41714e,0xa225d0)]:
            op,relative=struct.unpack_from('<Bi',data,offset(va))
            self.assertEqual((op,va+5+relative),(0xe8,target))
        for va,mask in [(0x5529cf,64),(0x5529d3,32),(0x5529d7,16)]:
            self.assertEqual(data[offset(va):offset(va)+2],bytes([0xb3,mask]))

    def test_evolution_targets(self):
        """逐份按物品表解析出战形态和输出形态，检查六个任务的目标种类。"""
        archive = Archive((ROOT / 'dnf-client/Script.pvf').read_bytes())
        def scripts(kind):
            """从登记路径读取脚本，保留原编号。"""
            rows = archive.read(f'{kind}/{kind}.lst')
            for key,path in re.findall(rb'(?m)^\s*(\d+)\s+`([^`]+)`',rows):
                path = path.decode('cp949').lower()
                if kind == 'equipment' and not path.startswith('creature/'):
                    continue
                yield int(key), archive.read(kind+'/'+path).decode('cp949')
        items = {key:dict(re.findall(r'\[([^\]]+)\]\s+(-?\d+)',src))
                 for key,src in scripts('equipment')}
        covered = set()
        for key,src in scripts('quest'):
            if '`[creature evolution]`' not in src:
                continue
            fields = {tag:data.split() for tag,data in re.findall(r'(?ms)^\[([^/\]\r\n][^\]\r\n]*)\](.*?)(?=^\[|\Z)',src)}
            if fields.get('exposed by npc') == ['0'] or fields.get('event') == ['1']:
                continue
            sources = [row for row in items.values() if row.get('sub type') == '0'
                       and row.get('creature species') == fields['creature kind'][0]]
            self.assertTrue(sources,key)
            for row in sources:
                target = items[int(row['output index'])]
                self.assertEqual(target['sub type'],'0',key)
                self.assertEqual(target['creature species'],fields['reward int data'][0],key)
            covered.add(key)
        self.assertEqual(covered,{2102,2104,2105,2108,2111,2112})

    def test_runtime_gates(self):
        """独立统计不可见声明和缺前置机制的任务，防止目录误把尚未结算的脚本标作可交付。"""
        archive = Archive((ROOT / 'dnf-client/Script.pvf').read_bytes())
        paths = re.findall(rb'(?m)^\s*(\d+)\s+\x60([^\x60]+)\x60', archive.read('quest/quest.lst'))
        excluded=set()
        covered=set()
        for key,raw in paths:
            src=archive.read('quest/'+raw.decode('cp949').lower()).decode('cp949')
            fields={tag:data.split() for tag,data in re.findall(r'(?ms)^\[([^/\]\r\n][^\]\r\n]*)\](.*?)(?=^\[|\Z)',src)}
            if fields.get('exposed by npc')==['0'] or fields.get('event')==['1']:
                excluded.add(int(key))
            elif ('creature kind' in fields or 'mail time' in fields
                    or fields.get('sub type')==['4'] and '[condition under clear]' in src
                    or '[clear map]' in src and len(fields.get('int data',[]))==2):
                covered.add(int(key))
        self.assertEqual((len(covered),len(excluded)),(24,537))
        result=subprocess.run(['cargo','run','--offline','--quiet','-p','dnf-pvf','--example','quest_catalog','--','--missing'],
                              cwd=ROOT,check=True,capture_output=True,text=True)
        self.assertEqual(result.stdout.strip(),'')
        self.assertIn(f'NPC {len(paths)-len(excluded)}',result.stderr)


class QuestSession(unittest.TestCase):
    """每个用例使用独占测试角色和数据库。"""
    setUp,tearDown = test_equipment.EquipmentSession.setUp,test_equipment.EquipmentSession.tearDown
    start,stop = test_equipment.EquipmentSession.start,test_equipment.EquipmentSession.stop
    peer,seed = test_equipment.EquipmentSession.peer,test_equipment.EquipmentSession.seed
    create = test_dungeon_battle.DungeonBattle.create

    def loading_peer(self,**kwargs):
        """从已接取 102 的记录进入洛兰，附带只在另一地下城计数的任务。"""
        peer,values=test_dungeon_battle.DungeonBattle.loading_peer(self,**kwargs)
        with closing(mysql_database.Session(self.root/'characters.json')) as db,db:
            db.executemany("INSERT INTO character_quests SELECT character_id,?,? FROM characters WHERE name=?",[(102,1,'加载校验'),(103,12,'加载校验')])
        return peer,values

    def test_clear(self):
        """复用完整过门、击杀、领主确认、重复结算回放，核对真实频道进度。"""
        test_dungeon_battle.DungeonBattle.settlement(self,None,10)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT quest_id,progress FROM character_quests ORDER BY quest_id').fetchall(),[(102,0),(103,12)])

    def test_coin(self):
        """检查实际死亡、余额不足、成功顺序和重复请求。"""
        p,values=self.loading_peer(inventory=True)
        p.send(40,values)
        self.assertEqual(p.receive(),(0,30,b''))
        target=struct.pack('<H',self.dungeon_actor)
        p.send(44,target)
        self.assertEqual(p.receive(),(1,44,bytes([0,19])))
        p.send(43,bytes(4))
        self.assertEqual(p.receive(),(0,32,target+b'\0'))
        with closing(mysql_database.Session(self.root/'characters.json')) as db,db:
            db.execute('UPDATE character_progress SET revival_coins=0')
        p.send(44,target)
        self.assertEqual(p.receive(),(1,44,bytes([0,19])))
        with closing(mysql_database.Session(self.root/'characters.json')) as db,db:
            db.execute('UPDATE character_progress SET revival_coins=2')
        p.send(44,target)
        self.assertEqual(p.receive(),(0,32,target+b'\1'))
        self.assertEqual(p.receive(),(1,44,b'\1'+target))
        self.assertEqual(p.receive()[:2],(0,14))
        p.send(44,target)
        self.assertEqual(p.receive(),(1,44,bytes([0,19])))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT revival_coins FROM character_progress').fetchone(),(1,))

    def test_letters(self):
        """同一任务二次交付不重复寄信，检查原始附件记录与正文。"""
        self.seed([]).close()
        path=self.root/'characters.json'
        with closing(mysql_database.Session(path)) as db,db:
            db.execute('UPDATE characters SET level=60')
            db.executemany('INSERT INTO character_quests SELECT character_id,?,0 FROM characters',[(3917,),(4106,)])
        p=self.peer()
        p.roster()
        test_town_presence.TownPresence.select(self,p,0)
        for q in [3917,4106]:
            for expected in [1,0]:
                p.send(36,struct.pack('<HHH',q,0,1))
                kind,op,body=p.receive()
                self.assertEqual((kind,op,body[0]),(1,36,expected))
                if expected:
                    for _ in range(20):
                        if p.receive()[:2]==(0,21):
                            break
                    else:
                        self.fail('缺少通知 21')
                    self.assertEqual(p.receive(),(0,99,struct.pack('<h',1)))
        with closing(mysql_database.Session(path)) as db:
            letters=db.execute('SELECT quest_id,attachment,amount,sender,title,body FROM quest_letters JOIN character_mail ON mail_id=id ORDER BY quest_id').fetchall()
        strings=dict(line.split('>',1) for line in (ROOT/'dnf-client/Strings/quest.txt').read_text(encoding='gbk').splitlines() if '>' in line)
        self.assertEqual(letters,[(q,item,n,*(strings[f'mail_{field}_{group}'] for field in ['sender','title','contents'])) for q,item,n,group in [(3917,4395,1,4),(4106,0,0,5)]])

    def test_creature_switch(self):
        """从宠物背包穿脱同种宠物，确认实例与绑定任务不会随装备槽转移。"""
        p=self.seed([(7,0,63003,1,0,b'',0),(7,1,63003,1,0,b'',0),(0,105,4105,10,0,b'',0)])
        test_town_presence.TownPresence.select(self,p,0)
        path=self.root/'characters.json'
        from reference_dungeon_exe import DungeonMachine, loading_data
        currency,_=loading_data(self.root,'装扮甲')
        check=DungeonMachine().inventory(currency,[],[(105,4105,10,None,0)],0x2345)
        def equip(slot,old):
            """交换第 19 槽，消费背包、角色资料与可接任务通知。"""
            p.send(19,struct.pack('<BHIIBHII',7,slot,63003,1,3,19,old,check))
            self.assertEqual(p.receive(),(1,19,struct.pack('<BBHIBH',1,7,slot,1,3,19)))
            for op in (14,2,2,21):
                self.assertEqual(p.receive()[:2],(0,op))
            with closing(mysql_database.Session(path)) as db:
                return db.execute('SELECT creature_uid FROM character_items WHERE space=3 AND slot=19').fetchone()[0]
        first=equip(0,0)
        with closing(mysql_database.Session(path)) as db,db:
            db.execute('UPDATE character_creatures SET level=15,experience=171')
        key=struct.pack('<H',2105)
        p.send(33,key)
        self.assertEqual(p.receive()[2][:3],b'\1'+key)
        second=equip(1,63003)
        self.assertNotEqual(first,second)
        with closing(mysql_database.Session(path)) as db,db:
            db.execute('UPDATE character_creatures SET level=15,experience=171')
            self.assertEqual(db.execute('SELECT creature_uid FROM creature_quests').fetchall(),[(first,)])
        p.send(35,key+b'\0')
        denied=p.receive()
        self.assertEqual((denied[:2],denied[2][0]),((1,35),0))
        self.assertEqual(equip(1,63003),first)
        p.send(35,key+b'\0')
        self.assertEqual(p.receive(),(1,35,b'\1'+key+bytes(4)))

    def test_evolution(self):
        """验证未达等级、实例绑定、交付回包和进化材料的原子扣除。"""
        self.seed([(3,19,63003,1,0,b'',0),(0,105,4105,10,0,b'',0)]).close()
        path=self.root/'characters.json'
        p=self.peer()
        p.roster()
        test_town_presence.TownPresence.select(self,p,0)
        key=struct.pack('<H',2105)
        p.send(33,key)
        self.assertEqual(p.receive()[:2],(1,33))
        with closing(mysql_database.Session(path)) as db,db:
            self.assertEqual(db.execute('SELECT item_key,level FROM character_creatures').fetchone(),(63003,1))
            self.assertEqual(db.execute('SELECT count(*) FROM character_quests').fetchone(),(0,))
            db.execute('UPDATE character_creatures SET level=15,experience=171')
        p.send(33,key)
        self.assertEqual(p.receive()[2][:3],b'\1'+key)
        p.send(35,key+b'\0')
        self.assertEqual(p.receive(),(1,35,b'\1'+key+bytes(4)))
        with closing(mysql_database.Session(path)) as db,db:
            db.execute('UPDATE character_creatures SET level=14')
        p.send(36,key+struct.pack('<HH',0,1))
        self.assertEqual(p.receive(),(1,36,bytes([0,22])))
        with closing(mysql_database.Session(path)) as db,db:
            self.assertEqual(db.execute('SELECT additional FROM character_items WHERE item_id=4105').fetchone(),(10,))
            db.execute('UPDATE character_creatures SET level=15')
        p.send(36,key+struct.pack('<HH',0,1))
        kind,op,body=p.receive()
        self.assertEqual((kind,op,body[:3],body[-1]),(1,36,b'\1'+key,10))
        with closing(mysql_database.Session(path)) as db:
            self.assertEqual(db.execute('SELECT item_key,level,item_id FROM character_creatures JOIN character_items USING(creature_uid)').fetchall(),[(63004,15,63004)])
            self.assertFalse(db.execute('SELECT * FROM creature_quests').fetchall())
            self.assertFalse(db.execute('SELECT * FROM character_items WHERE item_id=4105').fetchall())

    def test_daily(self):
        """前一游戏日的日常完成位应清除，非日常和已接的剩余数量应保留。"""
        self.seed([]).close()
        path=self.root/'characters.json'
        with closing(mysql_database.Session(path)) as db,db:
            db.execute('INSERT INTO character_daily_refresh SELECT character_id,0 FROM characters')
            db.executemany('INSERT INTO character_completed_quests SELECT character_id,? FROM characters',[(3700,),(101,)])
            db.execute('INSERT INTO character_quests SELECT character_id,103,9 FROM characters')
        p=self.peer()
        p.roster()
        test_town_presence.TownPresence.select(self,p,0)
        with closing(mysql_database.Session(path)) as db:
            self.assertEqual(db.execute('SELECT quest_id FROM character_completed_quests').fetchall(),[(101,)])
            self.assertEqual(db.execute('SELECT quest_id,progress FROM character_quests').fetchall(),[(103,9)])
            self.assertGreater(db.execute('SELECT quest_day FROM character_daily_refresh').fetchone()[0],0)

    def test_hell_challenge(self):
        """资格横幅走普通物品格式，显示经验为零，实际经验和完成位经事务写入。"""
        self.seed([]).close()
        path=self.root/'characters.json'
        with closing(mysql_database.Session(path)) as db,db:
            db.execute('UPDATE characters SET level=27')
            db.execute('INSERT INTO character_quests SELECT character_id,2601,0 FROM characters')
        p=self.peer()
        p.roster()
        test_town_presence.TownPresence.select(self,p,0)
        p.send(36,struct.pack('<HHH',2601,0,1))
        kind,op,body=p.receive()
        self.assertEqual((kind,op,body[:3],body[4:]),(1,36,struct.pack('<BH',1,2601),bytes(6)))
        progress=None
        for _ in range(20):
            kind,op,body=p.receive()
            self.assertEqual(kind,0)
            if op==37:
                progress=struct.unpack_from('<I',body,1)[0]
            if op==21:
                self.assertIn(2604,[k for k, in struct.iter_unpack('<H',body[3:])])
                break
        else:
            self.fail('缺少可接任务通知')
        self.assertGreater(progress,0)
        with closing(mysql_database.Session(path)) as db:
            self.assertEqual(db.execute('SELECT experience FROM character_progress').fetchone(),(progress,))
            self.assertEqual(db.execute('SELECT quest_id FROM character_completed_quests').fetchall(),[(2601,)])
        p.send(33,struct.pack('<H',2604))
        self.assertEqual(p.receive()[2][:3],struct.pack('<BH',1,2604))
        p.send(35,struct.pack('<HB',2604,0))
        self.assertEqual(p.receive(),(1,35,bytes([0,0x16])))

    def test_career(self):
        """转职只重置已达到等级的 SP，觉醒保留原槽并追加被动。"""
        self.seed([]).close()
        path=self.root/'characters.json'
        archive=Archive((ROOT/'dnf-client/Script.pvf').read_bytes())
        thresholds=list(map(int,archive.read('character/exptable.tbl').split()))
        points=dict(tuple(map(int,line.split())) for line in (ROOT/'config/sp_table.etc').read_text('utf8').splitlines() if line[:1].isdigit())
        with closing(mysql_database.Session(path)) as db,db:
            db.execute('UPDATE characters SET level=48')
            db.execute('INSERT IGNORE INTO character_progress(character_id) SELECT character_id FROM characters')
            # 48 级经验过半，确保转职重置不会提前发放 49 级的部分 SP。
            initial=(thresholds[46]+thresholds[47])//2
            self.assertEqual(db.execute('UPDATE character_progress SET experience=?,skill_points=3,sp_awarded_level=48',(initial,)).rowcount,1)
            db.executemany('INSERT INTO character_completed_quests SELECT character_id,? FROM characters',[(802,),(983,)])
        p=self.peer()
        p.roster()
        test_town_presence.TownPresence.select(self,p,0)
        for key,growth,award in [(803,2,b'\x01\x02'),(984,18,b'\x02\x01')]:
            for op,tail in [(33,b''),(35,b'\0'),(36,struct.pack('<HH',0,1))]:
                p.send(op,struct.pack('<H',key)+tail)
                kind,code,body=p.receive()
                self.assertEqual((kind,code,body[0]),(1,op,1),(key,body))
            start=8 if key==984 else 16
            self.assertEqual(body[start:start+2],award)
            self.assertEqual(len(body),start+4+3*body[start+2])
            codes=[]
            for _ in range(20):
                kind,code,msg=p.receive()
                self.assertEqual(kind,0)
                codes.append(code)
                if code==21:
                    break
            self.assertTrue({2,19,21,37}<=set(codes),codes)
            with closing(mysql_database.Session(path)) as db:
                self.assertEqual(db.execute('SELECT grow_type FROM characters').fetchone(),(growth,))
                total,sp=db.execute('SELECT experience,skill_points FROM character_progress').fetchone()
                self.assertGreaterEqual(total,initial)
                self.assertLess(total,thresholds[47])
                self.assertEqual(sp,sum(points[n] for n in range(2,49)))
                skills=dict(db.execute('SELECT skill_id,slot_index FROM character_skill_slots'))
                if key==803:
                    self.assertEqual(sorted(skills),[5,8,20,25,29,35,46,48,65,93,169,170,173,179,181,182,184,187])
                    original=skills
                else:
                    self.assertGreaterEqual(skills.pop(89),6)
                    self.assertEqual(skills,original)
                p.send(36,struct.pack('<HHH',key,0,1))
                self.assertEqual(p.receive(),(1,36,bytes([0,0x16])))
        p.send(7,b'')
        self.assertEqual(p.receive(),(1,7,b'\1\0'))
        p.roster()
        test_town_presence.TownPresence.select(self,p,0)

    def test_supplies_choices_and_repeats(self):
        """重接补差、可选物品越界回滚、多次提交扣料和进度校验。"""
        self.seed([(0,73,3183,20,0,b'',0),(0,74,3015,30,0,b'',0)]).close()
        path=self.root/'characters.json'
        with closing(mysql_database.Session(path)) as db,db:
            db.execute('UPDATE characters SET level=60')
            db.executemany('INSERT INTO character_completed_quests SELECT character_id,? FROM characters',[(37,),(354,),(406,),(102,)])
        p=self.peer()
        p.roster()
        test_town_presence.TownPresence.select(self,p,0)

        def send(op,key,tail=b'',ok=True):
            """要求成功提交和放弃后收到完整的通知 21。"""
            p.send(op,struct.pack('<H',key)+tail)
            kind,code,body=p.receive()
            self.assertEqual((kind,code,body[0]),(1,op,int(ok)),(key,body))
            if ok and op in (34,36):
                for _ in range(20):
                    kind,code,msg=p.receive()
                    self.assertEqual(kind,0)
                    if code==21:
                        break
                else:
                    self.fail('缺少可接任务通知')
            return body

        self.assertEqual(send(33,355)[10:],struct.pack('<II',4069,1))
        send(34,355)
        self.assertEqual(send(33,355)[7:],bytes(1))
        send(35,355,b'\x00')
        send(36,355,struct.pack('<HH',0,1))
        send(33,38)
        send(35,38,b'\x00')
        send(36,38,struct.pack('<HH',5,1),False)
        send(36,38,struct.pack('<HH',1,2),False)
        send(36,38,struct.pack('<HH',1,1))
        send(33,407)
        send(35,407,b'\x00')
        send(36,407,struct.pack('<HH',0,3),False)
        send(36,407,struct.pack('<HH',0,2))
        # 神秘的晶体 1，先选第二项交两份，剩余十根手骨直接交一份。
        for choice,count in [(1,2),(0,1)]:
            send(33,1228)
            send(35,1228,b'\x00')
            send(36,1228,struct.pack('<HH',choice,count))
            with closing(mysql_database.Session(path)) as db:
                items=dict(db.execute('SELECT item_id,SUM(additional) FROM character_items WHERE item_id IN(3015,3037,3035,3034) GROUP BY item_id'))
                self.assertEqual(items,{3015:10,3037:20,3034:14} if count==2 else {3037:30,3034:14,3035:7})
        self.assertEqual(send(33,103)[3:7],struct.pack('<I',12))
        send(35,103,b'\x00',False)
        send(35,103,b'\x01',False)
        with closing(mysql_database.Session(path)) as db:
            self.assertEqual(db.execute('SELECT quest_id,progress FROM character_quests').fetchall(),[(103,12)])
            self.assertEqual(db.execute('SELECT quest_id FROM character_completed_quests WHERE quest_id IN(38,355,407) ORDER BY quest_id').fetchall(),[(38,),(355,)])
            self.assertEqual(db.execute('SELECT item_id FROM character_items WHERE item_id IN(3183,4069,7586,14071,14459) ORDER BY item_id').fetchall(),[(7586,),(14459,)])
            self.assertEqual(db.execute('SELECT SUM(additional) FROM character_items WHERE item_id=7038').fetchone(),(2,))

    def test_equipment_turn_in_and_pet_reward(self):
        """锁定装备不能上交，解锁后按件移除，宠物装备通过通知 14 写入空间 7。"""
        self.seed([(0, 9, 22005, 0, 0, b'', 0), (0, 73, 3015, 5, 0, b'', 0),
                   (0, 74, 3012, 5, 0, b'', 0)]).close()
        path = self.root / 'characters.json'
        with closing(mysql_database.Session(path)) as db, db:
            db.execute('UPDATE characters SET level=10')
            db.execute('INSERT INTO character_completed_quests SELECT character_id,211 FROM characters')
        p = self.peer()
        p.roster()
        test_town_presence.TownPresence.select(self, p, 0)
        for key in (212, 2352):
            index = struct.pack('<H', key)
            p.send(33, index)
            self.assertEqual(p.receive()[2][:3], b'\1' + index)
            if key == 212:
                with closing(mysql_database.Session(path)) as db, db:
                    db.execute('INSERT INTO character_item_locks SELECT character_id,0,9,0 FROM characters')
                p.send(35, index + b'\0')
                self.assertEqual(p.receive(), (1, 35, b'\0\x16'))
                with closing(mysql_database.Session(path)) as db, db:
                    db.execute('DELETE FROM character_item_locks WHERE item_space=0 AND slot_index=9')
            p.send(35, index + b'\0')
            self.assertEqual(p.receive(), (1, 35, b'\1' + index + bytes(4)))
            p.send(36, index + struct.pack('<HH', 0, 1))
            kind, op, body = p.receive()
            self.assertEqual((kind, op, body[:3]), (1, 36, b'\1' + index))
            if key == 212:
                self.assertEqual(struct.unpack_from('<BBHI', body, 8), (1, 0, 9, 1))
            else:
                self.assertEqual(struct.unpack_from('<BBHI', body, 23), (0, 1, 140, 63520))
            spaces = []
            for _ in range(20):
                kind, op, body = p.receive()
                self.assertEqual(kind, 0)
                if op == 14:
                    spaces.append(body[0])
                if op == 21:
                    break
            self.assertEqual(op, 21)
            self.assertIn(0, spaces)
            if key == 2352:
                self.assertIn(7, spaces)
        with closing(mysql_database.Session(path)) as db:
            self.assertEqual(db.execute('SELECT space,slot,item_id FROM character_items').fetchall(),
                             [(7, 140, 63520)])

    def test_unmapped_login(self):
        """真实选角时未映射的勇者任务仍须开放两个分支，且不可再接前置。"""
        self.seed([]).close()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60,job=4,grow_type=1')
            db.executemany('INSERT INTO character_completed_quests SELECT character_id,? FROM characters',
                           [(5197,), (5271,)])
        p = self.peer()
        p.roster()
        p.send(4, b'\0')
        self.assertEqual(p.receive()[:2], (1, 4))
        p.read_player_sync()
        kind, op, body = p.receive()
        self.assertEqual((kind, op, body[0]), (0, 21, 60))
        ids = {k for k, in struct.iter_unpack('<H', body[3:])}
        self.assertEqual(ids & set(range(5271, 5283)), {5272, 5273})

    def test_meet_item(self):
        """任务 91 的等级下限、拜访、发放两组固定物品和重复结算检查。"""
        self.seed([]).close()
        path = self.root/'characters.json'
        with closing(mysql_database.Session(path)) as db,db:
            db.execute('UPDATE characters SET level=5')
        p=self.peer()
        p.roster()
        test_town_presence.TownPresence.select(self,p,0)
        for op,key,tail,ok in [(33,206,b'',0),(33,91,b'',1),(33,91,b'',0),(35,91,b'\x00',1),
                               (36,91,struct.pack('<HH',0,1),1)]:
            p.send(op,struct.pack('<H',key)+tail)
            kind,code,body=p.receive()
            self.assertEqual((kind,code,body[0]),(1,op,ok),(key,body))
        self.assertEqual(body[3],4)
        self.assertEqual(body[8:10],bytes([0,2]))
        self.assertEqual({(key,count) for _,key,count,_,_ in struct.iter_unpack('<HIIBH',body[10:])},{(1065,3),(1001,3)})
        for _ in range(16):
            kind,code,body=p.receive()
            self.assertEqual(kind,0)
            if code==21:
                self.assertNotIn(91,[v[0] for v in struct.iter_unpack('<H',body[3:])])
                break
        else:
            self.fail('缺少通知 21')
        p.send(36,struct.pack('<HHH',91,0,1))
        self.assertEqual(p.receive(),(1,36,bytes([0,0x16])))
        with closing(mysql_database.Session(path)) as db:
            self.assertEqual(db.execute('SELECT quest_id FROM character_completed_quests').fetchall(),[(91,)])
            self.assertEqual(db.execute('SELECT item_id,additional FROM character_items WHERE item_id IN(1001,1065) ORDER BY item_id').fetchall(),[(1001,3),(1065,3)])
