'''六职业公共技能、原客户端表、制作和分解机的回环测试。'''
from contextlib import closing
import hashlib
import json
import re
import mysql_database
import struct
import unittest

from exe_disasm import load_pe
from reference_pvf import Archive
from test_pvf import ROOT
import test_equipment as equipment
import test_town_presence


class CommonSources(unittest.TestCase):
    '''独立读取原始文件，不依赖 Rust 解析结果。'''

    def test_window_sources(self):
        """逐地址核对制作、任务、公会和分解窗口编码，逐包校验精简 IMG。"""
        raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        client = ROOT / 'dnf-client'
        for address, expected in {
            0xA338DA: '8b45f0', 0xA3396E: '6a01',
            0x9BC5D0: '6a13', 0x9BB570: '83c127', 0x9BB573: '83fb06',
            0x9F807C: '83c731', 0x9F80EE: '6a68',
            0x9F8095: '8b86d8000000', 0x9F80A1: 'e88a37f3ff',
            0x97E9DE: '8b86dc000000', 0x97CD9F: '8b86dc000000', 0x97E24A: '8b86dc000000',
            0xA742F0: '8a450c84c0', 0xA743B9: 'e802559dff',
            0x98720B: '68ddc58dff', 0x98721E: '83c03c', 0x987C20: '6890000000',
            0x987D41: '6a0a', 0x987FA2: 'c7862801000001000000', 0x98666C: '8b8618010000',
            0xA0FCA7: '8b8e18010000', 0xA0FC11: 'ff2485c8fea000', 0xA184BD: '8b9e60020000',
            0xA18A20: '83f801', 0x9153C4: '898688000000',
            0xA11491: '68e9030000', 0xA11695: '688074eb00', 0xA1184E: 'c7865802000030000000',
            0x98121E: '68d21d0000', 0x986D1C: '83c013',
            0xA16267: '685876eb00', 0xA1629E: '684876eb00', 0xA162D5: '683876eb00',
            0xA13DCA: '83c11c', 0xA13DE8: '83c10c', 0xA13E06: '83c12c',
            0xA11A80: '6bc01e03c1', 0xA11A88: '3d80380100', 0xA11A9A: '3d90010000',
            0xA18C5F: 'e87c68ffff', 0xA18CEC: 'e86fa31a00', 0xBC2181: 'e804940900',
            0xA11EF3: 'c7876402000005000000', 0xA11F0D: 'c7876402000003000000',
            0xA121DE: 'bf28000000', 0xA1222B: '81c1e0010000', 0xA18D90: '68f4010000',
            0xA0E615: '8d8c38b6010000', 0xA0E6F7: '8d4f13', 0xA0E81E: '81c76b010000',
            0xA18353: '68dc7beb00', 0xA1837A: '68b87beb00', 0xA18410: 'c686b502000000',
            0x981AA3: '6a01566a6b', 0xA18947: '83ff01',
            0xA17502: '83c220', 0xA17560: '83c158', 0xE8E79C: '0a000000',
            0x9DE5C0: '6a1b6a14', 0x9E1535: '83c31383f808',
            0x9E6C14: 'b80c3dd300', 0x9E6C1A: '68331a0000',
            0x9E74A6: '3db80b0000', 0x9E7F7E: '68b1030000',
            0x97EC3B: '6a09', 0x97EC81: '6a0b', 0x97E9A7: '83ef1f',
            0xA32C38: '6812ac0000', 0xA32C51: '8d570a',
        }.items():
            with self.subTest(address=hex(address)):
                start = offset(address)
                self.assertEqual(raw[start:start + len(expected)//2].hex(), expected)
        page = json.loads((client / 'npc-dialog-audio.json').read_bytes())
        self.assertEqual(set(page['roots']), {'OTHER_PAGE', 'NEXT_PAGE_BUTTON'})
        self.assertEqual({name for pack in page['packages'] for name in pack['entries']},
                         {'sounds/dialog/other_page.wav', 'sounds/dialog/next_page_button.wav'})
        for pack in page['packages']:
            self.assertEqual(hashlib.sha256((client / pack['path']).read_bytes()).hexdigest(),
                             pack['sha256'])
        names = set()
        for manifest in ['common-window', 'compound', 'quest-dialog', 'quest-slot','quest-selection']:
            data = json.loads((client / (manifest + '-resources.json')).read_text('utf8'))
            self.assertEqual(hashlib.sha256(raw).hexdigest(), data['exe_sha256'])
            for package in data['packages']:
                packed = (client / package['output']).read_bytes()
                self.assertEqual(hashlib.sha256(packed).hexdigest(), package['sha256'])
                names.update(row['path'] for row in package['entries'])
        self.assertEqual(names, {
            'sprite/interface/itemselect.img',
            'sprite/interface/questwindow.img', 'sprite/interface/questreward.img', 'sprite/interface/apcdialogface.img',
            'sprite/interface/monsterdialogface.img',
            'sprite/interface/compound.img', 'sprite/interface/guildwindow_addition.img',
            'sprite/interface/expertjob/expertproducewindow.img',
            'sprite/interface/expertjob/privatedisjointshop.img',
            'sprite/interface/quest/quest_tag.img', 'sprite/interface/quest/reformquestwindow.img',
            'sprite/common/etc/getgold.img',
        })

    def test_profession_dialog_sources(self):
        """直接按八份 QST 读取发言段，核实分支前提与离屏回放段数。"""
        client = ROOT / 'dnf-client'
        pvf = Archive((client / 'Script.pvf').read_bytes())
        paths = dict(re.findall(rb'(\d+)\s+\x60([^\x60]+)\x60', pvf.read('quest/quest.lst')))
        strings = dict(line.split('>', 1) for line in
                       (client / 'Strings/quest.txt').read_bytes().decode('gbk').splitlines()
                       if '>' in line and not line.startswith('//'))
        count = {'depend': 0, 'solve': 0}
        for index in (2701, 2702, 2707, 2708, 2709, 2710, 2711, 2712):
            path = paths[str(index).encode()].decode('cp949').lower()
            raw = pvf.read('quest/' + path).decode('cp949')
            self.assertRegex(raw, r'\[job change quest\]\s+20\s')
            self.assertRegex(raw, r'\[reward selection int data\]\s*\[/reward selection int data\]')
            for kind in count:
                match = re.search(r'\[' + kind + r' message\]\s+<11::([^>]+)>', raw)
                self.assertIsNotNone(match, index)
                value = strings[match[1]]
                self.assertNotIn('<', value, index)
                count[kind] += sum(bool(line) for line in value.split('\\n'))
        self.assertEqual(count, {'depend': 22, 'solve': 18})

    def test_common_table(self):
        '''逐职业核对共用编号和施法查询顺序，校验精简包。'''
        client = ROOT / 'dnf-client'
        raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        manifest = json.loads((client / 'common-skill-resources.json').read_text('utf8'))
        self.assertEqual(hashlib.sha256(raw).hexdigest(), manifest['exe_sha256'])
        self.assertEqual(struct.unpack_from('<3I', raw, offset(0xFCD974)), (176, 175, 180))
        shops=json.loads((client/'disjoint-shop-resources.json').read_text('utf8'))
        self.assertEqual({e['path'] for p in shops['packages'] for e in p['entries']},
                         {'sprite/interface/expertjob/disjointshop.img','sprite/character/common/privatestore/donkey/store.img'})
        for package in manifest['packages']+shops['packages']:
            self.assertEqual(hashlib.sha256((client / package['output']).read_bytes()).hexdigest(),
                             package['sha256'])
        self.assertEqual(raw[offset(0x9F8452):offset(0x9F8457)],struct.pack('<BI',0x68,4000))
        audio=json.loads((client/'expert-production-audio.json').read_text('utf8'))
        self.assertEqual(set(audio['roots']), {'DOLL_PRODUCTION','POTION_PRODUCTION'})
        for package in audio['packages']:
            self.assertEqual(hashlib.sha256((client/package['path']).read_bytes()).hexdigest(),package['sha256'])
        pvf = Archive((client / 'Script.pvf').read_bytes())

        def read_list(path):
            '''技能注册表中的路径相对 skill 目录。'''
            return {int(i): p.lower() for i, p in re.findall(
                r'(\d+)\s+' + chr(96) + '([^' + chr(96) + ']+)' + chr(96),
                pvf.read('skill/' + path).decode('cp949', 'replace'))}
        jobs = read_list('skilllist.lst')
        self.assertEqual(len(jobs), 6)
        ids = [*range(169, 195), 200, 201]
        tables = [read_list(p) for p in jobs.values()]
        for n in ids:
            self.assertEqual(len({row[n].split('/')[-1] for row in tables}), 1, n)
            for row in tables:
                self.assertIn(b'[name]', pvf.read('skill/' + row[n]))


class ProductionSession(unittest.TestCase):
    '''真实频道与临时数据库，角色和材料仅存在于测试目录。'''
    setUp = equipment.EquipmentSession.setUp
    start = equipment.EquipmentSession.start
    stop = equipment.EquipmentSession.stop
    tearDown = equipment.EquipmentSession.tearDown
    peer = equipment.EquipmentSession.peer
    seed = equipment.EquipmentSession.seed

    def enter(self, job, skill, items, notice):
        '''准备职业、技能和个人分解机，检查选角时的完整职业消息。'''
        self.seed(items).close()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE character_progress SET gold=150000')
            db.execute('INSERT INTO character_expert_jobs SELECT character_id,?,? FROM characters',
                       (job, {2: 224, 3: 225}.get(job, 0)))
            db.execute('INSERT INTO character_skills SELECT character_id,?,1 FROM characters', (skill,))
            if job == 3:
                db.execute('UPDATE characters SET level=60')
                db.execute('INSERT INTO character_disjoint_machines SELECT character_id,1,299 FROM characters')
                db.execute('INSERT INTO character_completed_quests SELECT character_id,2709 FROM characters')
        p = self.peer()
        p.roster()
        receive = p.receive
        seen = []

        def read():
            '''从选角消息流提取额外通知，保留原有检查。'''
            packet = receive()
            if packet[:2] == (0, 219):
                seen.append(packet[2])
                packet = receive()
            return packet
        p.receive = read
        test_town_presence.TownPresence.select(self, p, 0)
        p.receive = receive
        self.assertEqual(seen, [notice])
        return p

    def test_guild(self):
        """核名后直接登记，模拟已完成的疲劳累积，验证升级、技能槽和余额。"""
        p = self.seed([])
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE character_progress SET gold=700000')
        test_town_presence.TownPresence.select(self, p, 0)
        p.send(168, b'')
        name = b'Citris'
        p.send(166, struct.pack('<I', len(name)) + name)
        self.assertEqual(p.receive(), (1, 166, bytes([1])))
        p.send(71, b'')
        self.assertEqual(p.receive(), (1, 71, bytes([1])))
        self.assertEqual(p.receive()[:2], (0, 71))
        self.assertEqual(p.receive()[:2], (0, 14))
        self.assertEqual(p.receive()[:2], (0, 2))
        self.assertEqual(p.receive(), (0, 139, bytes([1])))
        self.assertEqual(p.receive()[:2], (0, 70))
        self.assertEqual(p.receive()[:2], (1, 70))
        p.send(31, bytes([200]))
        self.assertEqual(p.receive(), (1, 31, bytes([0, 0x5c])))
        p.send(76, b'')
        self.assertEqual(p.receive(), (1, 76, bytes([0, 84])))
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE guild_state SET experience=1350')
        p.send(76, b'')
        self.assertEqual(p.receive(), (1, 76, bytes([1])))
        self.assertEqual(p.receive()[:2], (0, 14))
        self.assertEqual(p.receive()[:2], (0, 2))
        self.assertEqual(p.receive(), (0, 139, bytes([1])))
        self.assertEqual(p.receive()[:2], (0, 70))
        self.assertEqual(p.receive()[:2], (1, 70))
        p.send(31, bytes([200]))
        kind, op, data = p.receive()
        self.assertEqual((kind, op, data[-3:]), (1, 31, bytes([255, 200, 1])))
        self.assertEqual(p.receive()[:2], (0, 14))
        self.assertEqual(p.receive(), (0, 139, bytes([1])))
        self.assertEqual(p.receive()[:2], (0, 70))
        self.assertEqual(p.receive()[:2], (1, 70))
        p.send(31, bytes([201]))
        self.assertEqual(p.receive(), (1, 31, bytes([0, 0x16])))
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            self.assertEqual(db.execute('SELECT gold FROM character_progress').fetchone(), (0,))
            self.assertEqual(db.execute('SELECT skill_id,skill_level FROM guild_skills').fetchall(), [(200, 1)])
            self.assertEqual(db.execute('SELECT level,skill_points FROM guild_state').fetchone(), (1, 0))

    def profession_chain(self, first, job, skill, materials):
        '''从空职业开始，检查提前交付、放弃重接、重复结算和跨职业互斥。'''
        p = self.seed([(0, (137 if key in (3629, 3630) else 73)+i, key, n, 0, b'', 0) for i, (key, n) in enumerate(materials)])
        path = self.root / 'characters.json'
        with closing(mysql_database.Session(path)) as db, db:
            db.execute('UPDATE characters SET level=60')
        p.close()
        p = self.peer()
        p.roster()
        test_town_presence.TownPresence.select(self, p, 0)

        def request(op, key, tail=b'', success=True):
            '''只消费请求自己的响应，错误码不能混入通知。'''
            p.send(op, struct.pack('<H', key) + tail)
            kind, code, body = p.receive()
            self.assertEqual((kind, code, body[0]), (1, op, int(success)), body)
            if success:
                self.assertEqual(struct.unpack_from('<H',body,1)[0], key)
            return body

        def changes():
            '''21 是完成或放弃后最后下发的可接取任务表。'''
            result = {}
            for _ in range(12):
                kind, code, data = p.receive()
                self.assertEqual(kind, 0)
                result[code] = data
                if code == 21:
                    return result
            self.fail('未收到可接任务表')

        request(33, first+1, success=False)
        request(33, first)
        request(34, first)
        changes()
        for key in [first, first+1]:
            request(33, key)
            request(33, key, success=False)
            order = struct.pack('<HH', 0, 1)
            request(36, key, order, False)
            self.assertEqual(request(35, key, bytes([0]))[3:], bytes(4))
            reward = request(36, key, order)
            messages = changes()
            if key == first:
                self.assertEqual(reward[3], 4)
                self.assertIn(struct.pack('<H', first+1), messages[21][3:])
            else:
                self.assertEqual(reward[3], 0)
                self.assertEqual(messages[219][1], job)
                # 已就职只排除四条副职业链。普通委托 1701 仍须出现在可接表中。
                level, count = struct.unpack_from('<BH', messages[21])
                ids = struct.unpack_from(f'<{count}H', messages[21], 3)
                self.assertEqual((level, len(messages[21])), (60, 3 + count * 2))
                self.assertTrue(set(ids).isdisjoint({2701,2702,2707,2708,2709,2710,2711,2712}))
                self.assertIn(1701, ids)
                self.assertIn(bytes([skill,1]), messages[19])
            request(36, key, order, False)
        request(33, 2707 if job != 2 else 2709, success=False)
        with closing(mysql_database.Session(path)) as db:
            self.assertEqual(db.execute('SELECT job,experience FROM character_expert_jobs').fetchall(), [(job,0)])
            self.assertEqual(db.execute('SELECT quest_id FROM character_completed_quests ORDER BY quest_id').fetchall(), [(first,), (first+1,)])
            self.assertEqual(db.execute('SELECT count(*) FROM character_quests').fetchone(), (0,))
            self.assertEqual(db.execute('SELECT gold FROM character_progress').fetchone(), (7380,))
            self.assertEqual(db.execute('SELECT count(*) FROM character_items WHERE slot>=73').fetchone(), (0,))
            if job == 3:
                self.assertEqual(db.execute('SELECT level,endurance FROM character_disjoint_machines').fetchone(), (1,300))

    def test_alchemist_quests(self):
        '''炼金术师的两阶段任务。'''
        self.profession_chain(2707, 2, 193, [(k,3) for k in range(3038,3043)])

    def test_disjointer_quests(self):
        '''分解师交付时创建个人机器。'''
        self.profession_chain(2709, 3, 194, [(k,2) for k in range(3038,3042)]+[(3167,100),(3243,4)])

    def test_enchanter_quests(self):
        '''附魔师交付七种材料。'''
        self.profession_chain(2701, 1, 191, [(k,2) for k in range(3038,3042)]+[(3167,100),(3629,2),(3630,2)])

    def test_doll_quests(self):
        '''控偶师交付六种材料。'''
        self.profession_chain(2711, 4, 192, [(k,2) for k in range(3038,3042)]+[(3221,100),(3260,2)])

    def test_guild_members(self):
        '''两条 TLS 会话分别看到本人等级，验证越权、会长移交和退会撤销。'''
        a=self.peer()
        a.roster()
        a.create('会长甲')
        a.create('成员乙')
        b=self.peer()
        b.roster()
        with closing(mysql_database.Session(self.root/'characters.json')) as db,db:
            db.execute('UPDATE character_progress SET gold=700000')
        for i,peer in enumerate([a,b]):
            test_town_presence.TownPresence.select(self,peer,i)

        def text(s):
            '''频道字符串长度是编码后的字节数。'''
            v=s.encode('gbk')
            return struct.pack('<I',len(v))+v

        def receive(p):
            """公会标识刷新会产生其他角色的公开身份和活动状态，不得误当作公会私有通知。"""
            while True:
                kind, op, data = p.receive()
                if kind == 0 and op == 2 and data[0] == 0:
                    self.assertIn(struct.unpack_from('<H',data,3)[0], (a.actor,b.actor))
                elif kind == 0 and op == 3:
                    self.assertIn(data, (a.activity,b.activity))
                else:
                    return kind, op, data

        def send(p,op,data,answer=bytes([1])):
            '''命令与推送严格区分，即使编号相同也不混收。'''
            p.send(op,data)
            self.assertEqual(receive(p),(1,op,answer))

        def roster(p,count,all_members=False):
            """主动同步的名册有独立命令类型，只有首屏包含公会名称、积分和总数。"""
            k, op, body=receive(p)
            self.assertEqual((k,op),(1,150 if all_members else 70))
            self.assertEqual(body[:5],bytes([1,1,0,0,0]))
            self.assertEqual(body[5:5+len(title)],title)
            self.assertEqual(struct.unpack_from('<HB',body,len(title)+9),(count,count))
            return body

        def snapshot(p,grade,count,all_members=False):
            '''同步等级、成员数和会长位。'''
            self.assertEqual(receive(p),(0,139,bytes([grade])))
            kind,op,body=receive(p)
            self.assertEqual((kind,op),(0,70))
            self.assertEqual(body[len(title)],int(grade==1))
            roster(p,count,all_members)
            return body

        title=text('Citris')
        a.send(168,b'')
        send(a,166,title)
        send(a,71,b'')
        self.assertEqual(receive(a)[:2],(0,71))
        self.assertEqual(receive(a)[:2],(0,14))
        snapshot(a,1,1)
        send(a,161,text('成员乙'))
        self.assertEqual(receive(b),(0,159,title+text('会长甲')))
        send(a,161,text('成员乙'),bytes([0,35]))
        send(b,162,bytes([1]))
        snapshot(b,0,2)
        self.assertEqual(receive(a),(0,160,bytes([1])+text('成员乙')))
        self.assertEqual(receive(a),(0,139,bytes([1])))
        roster(a,2)
        send(b,136,text('会长甲')+bytes([2]),bytes([0,36]))
        send(a,136,text('成员乙')+bytes([2]),bytes([1,0])+text('成员乙')+bytes([2]))
        self.assertEqual(receive(a),(0,139,bytes([1])))
        roster(a,2)
        self.assertEqual(receive(b),(0,152,bytes([2])))
        self.assertEqual(receive(b),(0,139,bytes([2])))
        roster(b,2)
        # 真实购买 201。副会长操作，会长付款，两人同步技能，个人 SP 保持不变。
        with closing(mysql_database.Session(self.root/'characters.json')) as db,db:
            db.execute('UPDATE guild_state SET experience=1350')
        send(a,76,b'')
        self.assertEqual(receive(a)[:2],(0,14))
        snapshot(a,1,2)
        snapshot(b,2,2)
        b.send(31,bytes([201]))
        kind,op,body=receive(b)
        self.assertEqual((kind,op,body[-3:]),(1,31,bytes([255,201,1])))
        member=snapshot(b,2,2)
        self.assertEqual(receive(a)[:2],(0,14))
        k,op,skills=receive(a)
        self.assertEqual((k,op),(0,19))
        self.assertIn(bytes([201,1]),skills)
        master=snapshot(a,1,2)
        for info in (member,master):
            self.assertIn(struct.pack('<IB',201,1),info)
        # 0 级新进成员能看公会技能，个人技能通知中没有 201，重新任命后恢复。
        for grade in (0,2):
            row = text('成员乙') + bytes([grade])
            send(a,136,row,b'\1\0'+row)
            self.assertEqual(receive(a),(0,139,b'\1'))
            roster(a,2)
            self.assertEqual(receive(b),(0,152,bytes([grade])))
            k,op,data = receive(b)
            self.assertEqual((k,op),(0,19))
            skills = list(struct.iter_unpack('<BBB',data[3:3+3*data[2]]))
            self.assertEqual(any(row[1:]==(201,1) for row in skills),grade != 0)
            self.assertEqual(receive(b),(0,139,bytes([grade])))
            roster(b,2)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT gold FROM character_progress ORDER BY character_id').fetchall(),[(0,),(700000,)])
        a.send(150,b'')
        kind,op,body=receive(a)
        self.assertEqual((kind,op),(1,150))
        self.assertIn(text('成员乙'),body)
        self.assertIn(text('会长甲'),body)
        send(a,165,text('成员乙'))
        self.assertEqual(receive(a),(0,161,text('成员乙')))
        snapshot(a,3,2,True)
        self.assertEqual(receive(b),(0,161,text('成员乙')))
        self.assertEqual(receive(b),(0,162,b''))
        snapshot(b,1,2)
        send(b,163,text(''),bytes([0,87]))
        send(a,163,text(''),bytes([1,1])+title+text('会长甲'))
        notice=struct.pack('<IIB',1,1,1)+title+text('会长甲')
        for peer in (a,b):
            self.assertEqual(receive(peer),(0,59,notice))
        self.assertEqual(receive(a)[:2],(0,19))
        self.assertEqual(receive(a),(0,139,bytes([5])))
        self.assertEqual(receive(b),(0,139,bytes([1])))
        roster(b,1)
        send(b,163,text(''),bytes([1,1])+title+text('成员乙'))
        self.assertEqual(receive(b),(0,61,b''))
        self.assertEqual(receive(b)[:2],(0,19))
        self.assertEqual(receive(b),(0,139,bytes([5])))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT count(*) FROM guilds').fetchone(),(0,))

    def test_disjoint_store(self):
        '''同一街道的两条会话核对摊位广播、费用转移、机器耐久、产物与重复请求。'''
        a=self.peer()
        a.roster()
        a.create('店主')
        a.create('客人')
        b=self.peer()
        b.roster()
        with closing(mysql_database.Session(self.root/'characters.json')) as db,db:
            db.execute('UPDATE character_progress SET gold=5000')
            db.execute("INSERT INTO character_expert_jobs SELECT character_id,3,0 FROM characters WHERE name='店主'")
            db.execute("INSERT INTO character_skills SELECT character_id,194,1 FROM characters WHERE name='店主'")
            db.execute("INSERT INTO character_disjoint_machines SELECT character_id,1,300 FROM characters WHERE name='店主'")
            db.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) SELECT character_id,0,9,27000,123,25 FROM characters WHERE name='客人'")
        receive=a.receive

        def read():
            '''选角时跳过店主的机器信息。'''
            frame=receive()
            return receive() if frame[:2]==(0,219) else frame
        a.receive=read
        test_town_presence.TownPresence.select(self,a,0)
        a.receive=receive
        test_town_presence.TownPresence.select(self,b,1)
        street=test_town_presence.position(474,326,2)
        cross=test_town_presence.TownPresence.cross
        area=cross(self,a,street,0,785,158)
        cross(self,b,street,0,785,158,[(a,area)])
        title=struct.pack('<I',4)+b'test'
        a.send(248,title+struct.pack('<IHH',10001,785,158))
        self.assertEqual(a.receive(),(1,248,bytes([0,10])))
        a.send(248,title+struct.pack('<IHH',500,785,158))
        self.assertEqual(a.receive(),(1,248,bytes([1])))
        owner=struct.pack('<H',a.actor)
        for p in (a,b):
            self.assertEqual(p.receive(),(0,220,owner+title+struct.pack('<BBHH',1,0,785,158)))
        b.send(255,owner)
        self.assertEqual(b.receive(),(1,255,struct.pack('<BBII',1,1,500,300)))
        req=owner+struct.pack('<HB',9,0)
        b.send(249,req)
        kind,op,body=b.receive()
        self.assertEqual((kind,op,body[:5]),(1,249,bytes([1,9,0,0,1])))
        self.assertEqual(struct.unpack_from('<I',body,7)[0],3037)
        gold,left=struct.unpack('<II',body[-8:])
        self.assertEqual(gold,4500)
        self.assertTrue(297<=left<=299)
        self.assertEqual(b.receive()[:2],(0,14))
        self.assertEqual(a.receive(),(0,217,struct.pack('<BII',1,5500,left)))
        self.assertEqual(a.receive()[:2],(0,14))
        self.assertEqual(a.receive()[:2],(0,2))
        self.assertEqual(a.receive(),(0,219,struct.pack('<BBII',0,3,1,left)))
        b.send(249,req)
        self.assertEqual(b.receive()[:2],(1,249))
        a.send(256,b'')
        for p in (a,b):
            self.assertEqual(p.receive(),(0,230,owner))
        b.send(255,owner)
        self.assertEqual(b.receive()[2][0],0)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT gold FROM character_progress ORDER BY character_id').fetchall(),[(5500,),(4500,)])
            self.assertEqual(db.execute('SELECT item_id FROM character_items').fetchall(),[(3037,)])
            self.assertEqual(db.execute('SELECT endurance FROM character_disjoint_machines').fetchone(),(left,))

    def test_machine(self):
        '''先修理一点，再升级、拒绝越级、放弃并核对关联记录。'''
        p = self.enter(3, 194, [], struct.pack('<BBII', 0, 3, 1, 299))
        for op, gold, value, level in [(250, 149966, 300, 1), (254, 119966, 2, 2)]:
            p.send(op, b'')
            self.assertEqual(p.receive(), (1, op, struct.pack('<BII', 1, gold, value)))
            self.assertEqual(p.receive()[:2], (0, 2))
            self.assertEqual(p.receive(), (0, 219, struct.pack('<BBII', 0, 3, level, 300)))
            self.assertEqual(p.receive()[:2], (0, 14))
        p.send(254, b'')
        self.assertEqual(p.receive(), (1, 254, bytes([0, 19])))
        p.send(253, b'')
        self.assertEqual(p.receive(), (1, 253, struct.pack('<BIB', 1, 19966, 1)))
        self.assertEqual(p.receive()[:2], (0, 2))
        self.assertEqual(p.receive(), (0, 219, bytes([1, 0])))
        self.assertEqual(p.receive()[:2], (0, 19))
        self.assertEqual(p.receive()[:2], (0, 14))
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            for table in ['expert_jobs', 'disjoint_machines', 'completed_quests', 'skills WHERE skill_id=194']:
                self.assertEqual(db.execute('SELECT * FROM character_' + table).fetchall(), [])
            self.assertEqual(db.execute('SELECT gold FROM character_progress').fetchone(), (19966,))

        # 仍在原选角会话，撤销完成记录后可以立即重新领取。
        p.send(33,struct.pack('<H',2709))
        kind,op,body=p.receive()
        self.assertEqual((kind,op,body[:3]),(1,33,struct.pack('<BH',1,2709)))

    def test_production_batch(self):
        """同一份已学配方连续制作三次。回应需给出对应的成功和失败次数。"""
        recipe = 2600149
        p = self.enter(2, 193, [(0, 41, recipe, 1, 0, b'', 0), (0, 137, 2610001, 6, 0, b'', 0),
                                (0, 138, 2610002, 6, 0, b'', 0)], bytes([0, 2, 0]))
        p.send(265, struct.pack('<IH', recipe, 41))
        self.assertEqual([p.receive()[:2] for _ in range(3)], [(1,265),(0,219),(0,14)])
        p.send(252, struct.pack('<IB', recipe, 3))
        kind, op, result = p.receive()
        self.assertEqual((kind, op, result[:2]), (1,252,bytes([1,1])))
        self.assertEqual(struct.unpack_from('<II',result,10),(3,0))
        self.assertEqual([p.receive()[:2] for _ in range(4)],[(0,14),(0,2),(0,219),(0,19)])
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            self.assertEqual(db.execute('SELECT item_id,additional FROM character_items WHERE space=0 AND slot>=41').fetchall(),[(1110,3)])

    def test_compound(self):
        '''学习炼金术师配方消耗唯一图纸，随后按已学记录生产，重复请求无材料。'''
        recipe = 2600149
        p = self.enter(2, 193, [(0, 41, recipe, 1, 0, b'', 0), (0, 137, 2610001, 2, 0, b'', 0),
                                (0, 138, 2610002, 2, 0, b'', 0)], bytes([0, 2, 0]))
        order = struct.pack('<IB', recipe, 1)
        p.send(252, order)
        self.assertEqual(p.receive()[:2], (1, 252))
        p.send(265, struct.pack('<IH', recipe, 41))
        self.assertEqual(p.receive(), (1, 265, bytes([1, 41, 0])))
        self.assertEqual(p.receive(), (0, 219, struct.pack('<BBBI', 0, 2, 1, recipe)))
        self.assertEqual(p.receive()[:2], (0, 14))
        p.send(252, order)
        kind, op, result = p.receive()
        self.assertEqual((kind, op, result[0]), (1, 252, 1))
        self.assertEqual(p.receive()[:2], (0, 14))
        self.assertEqual(p.receive()[:2], (0, 2))
        self.assertEqual(p.receive(), (0, 219, struct.pack('<BBBI', 0, 2, 1, recipe)))
        self.assertEqual(p.receive()[:2], (0, 19))
        p.send(252, order)
        self.assertEqual(p.receive()[2][0], 0)
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            self.assertEqual(db.execute('SELECT item_id,additional FROM character_items WHERE space=0 AND slot>=41').fetchall(), [(1110, 1)])
            self.assertIn(db.execute('SELECT experience FROM character_expert_jobs').fetchone()[0], (225, 226))
            self.assertEqual(db.execute('SELECT level FROM character_skills WHERE skill_id=193').fetchone(), (2,))
