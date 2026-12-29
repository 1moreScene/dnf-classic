"""全量核对 EQU，独立注入脚本、归档及穿戴错误，实测选角与城镇外观。"""
from viewport import HEIGHT, INSET, WIDTH
from contextlib import closing
import json
from pathlib import Path
import re
import mysql_database
import struct
import subprocess
import tempfile
import unittest

import test_characters as characters
from reference_attributes_exe import OriginalAttributes
from reference_pvf import Archive, fixture
from reference_characters import Reference, region
from reference_npk import filename_key, read_index, parse_img
from test_ui_runtime import png
from test_pvf import ROOT, call, BINARY

PVF = ROOT / 'dnf-client/Script.pvf'


def right_click(x, y):
    """以真实指针和右键按下、释放经过命中检测及窗口分派。"""
    return [dict(type='pointer', x=x, y=y), dict(type='right_mouse', down=True),
            dict(type='right_mouse', down=False), dict(type='wait_server')]


class OriginalItemDrag(unittest.TestCase):
    """只替换鼠标坐标读取，调用固定版本的三个原窗口函数。"""
    def test_native_hits(self):
        """比较穿戴格与穿戴区域、拾取和释放边界以及两页独立滚动值。"""
        from reference_dungeon_exe import DungeonMachine
        from unicorn.x86_const import UC_X86_REG_ECX
        m = DungeonMachine()
        m.write_i(m.owner + 4, m.table)
        m.write_i(m.table + 0x14, 334)
        m.write_i(m.table + 0x18, 40)
        m.write_i(m.owner + 0x110, 28)
        m.write_i(m.owner + 0x108, 0)
        m.write_i(m.owner + 0x10c, 5)
        for i,addr in enumerate((0xBCF120,0xBCF130)):
            m.cpu.mem_write(addr, bytes.fromhex('a1') + struct.pack('<I',m.vector + 4*i) + bytes.fromhex('c3'))

        def hit(function,x,y,*args):
            """每次注入同一窗口与新的鼠标位置，保留原始半开区间判定。"""
            m.write_i(m.vector,x)
            m.write_i(m.vector+4,y)
            m.cpu.reg_write(UC_X86_REG_ECX,m.owner)
            return m.integer(function,*args)

        for x,y,slot in [(487,192,7),(505,115,23),(566,205,5),(567,205,23)]:
            self.assertEqual(hit(0x968780,x,y),slot)
            self.assertEqual(hit(0x968480,x,y)&255,int(x!=567))
        for x,y,strict,drop in [(342,269,-1,0),(371,298,0,0),(372,299,-1,0),
                                (373,300,-1,0),(374,301,8,8),(402,285,-1,1),
                                (538,375,27,27),(554,391,-1,-1)]:
            for mode, expected in enumerate([drop,strict]):
                self.assertEqual(hit(0x9686a0,x,y,mode),expected & 0xffffffff)
        m.write_i(m.owner+0x104,1)
        self.assertEqual(hit(0x9686a0,538,375,0),62)


class EquipmentScripts(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        """独立读取归档及编号清单。"""
        cls.archive = Archive.open(PVF)
        cls.paths = {int(i): 'equipment/' + path.lower() for i, path in re.findall(
            r'(\d+)\s+`([^`]+)`', cls.archive.read('equipment/equipment.lst').decode('utf-8-sig'))}

    def document(self, number):
        """用生产解析器读取一个注册脚本。"""
        return json.loads(call('equipment', PVF, self.paths[number]).stdout)

    def test_all_equipment(self):
        """比较 EXE 类型表、两套独立扫描和服务端只读检查。"""
        evidence = json.loads((ROOT/'docs/pvf-script/evidence/equipment-exe.json').read_text(encoding='utf-8'))
        stats = json.loads(call('equipment-verify', PVF).stdout)
        self.assertEqual(stats['equipment'], len(self.paths))
        self.assertEqual((stats['jewels'],stats['part_sets']),(507,[2,3]))
        self.assertEqual(set(stats['types']), {slot['name'] for slot in evidence['slots']})
        self.assertEqual(stats['avatars'], evidence['groups']['registered'])
        self.assertEqual(stats['unregistered_avatars'], sum(evidence['groups'].values()) - stats['avatars'])
        self.assertEqual(sum('registered' in row for row in evidence['tags'].values()), 88)
        self.assertEqual(len(evidence['tags']), 115)
        check = subprocess.run([characters.SERVER, '--verify-pvf', '--pvf', PVF],
                               capture_output=True, check=True, timeout=60)
        self.assertEqual(json.loads(check.stdout), dict(entries=len(self.archive.entries),
                          equipment=stats['equipment'], avatars=stats['avatars']))

    def test_scopes_and_rows(self):
        """选择属性允许浮点，技能、套装说明、独立层及展开动画各自保留。"""
        skin = self.document(101580113)['avatar']
        self.assertEqual(skin['select_ability'][0]['Status']['value'], 3.5)
        self.assertEqual(skin['layer_variations'], [[49, 'pinkghosthand']])
        self.assertEqual(self.document(39559)['avatar']['layers'], [])
        coat = self.document(40776)['avatar']
        self.assertEqual(coat['set_ability']['fullset_explain']['key'], 'fullset_basic_explain_40776')
        self.assertNotIn('[hp max]', coat['ability']['values'])
        self.assertEqual(coat['set_ability']['values']['[hp max]'], 150)
        self.assertEqual(coat['choices'][-1]['sockets'], ['[C socket]', '[C socket]'])
        self.assertEqual(coat['select_ability'][0]['SkillLevel']['skill'], 39)
        belt = self.document(45608)['avatar']
        self.assertIsNone(belt['variation'])
        self.assertEqual(belt['expand_ani']['variation'], [18, 0])
        self.assertEqual(len(belt['triggers'][0]['passive_objects']), 12)
        self.assertEqual(self.document(53521)['avatar']['expand_ani']['custom_wav'], ['SUPPER_01', 'R_GOURD_HIT'])
        self.assertEqual(self.document(31000)['jobs'], ['[gunner]', '[at gunner]'])

    def test_reject_corrupt_declarations(self):
        """CRC 正确的错误 EQU 不能因标签未消费而通过。"""
        body = self.archive.read(self.paths[40776])
        with tempfile.TemporaryDirectory() as root:
            path = Path(root)/'invalid.pvf'
            for raw in [body + b'\n[unknown] 3', body + b'\n[grade] 1',
                        body.replace(b'[/set ability]', b'[/then]'),
                        body.replace(b'`[C socket]`', b''),
                        body.replace(b'<include>', b'<oops>'),
                        body.replace(b'[coat avatar]', b'[unknown avatar]')]:
                self.assertNotEqual(raw, body)
                path.write_bytes(fixture([('bad.equ', raw)]))
                call('equipment', path, 'bad.equ', ok=False)
            for listing in [b'1 `bad.equ` 1 `other.equ`', b'1 `bad.equ`', b'1 `absent.equ`']:
                path.write_bytes(fixture([('equipment/equipment.lst', listing), ('equipment/bad.equ', body),
                                          ('equipment/character/swordman.lay', self.archive.read('equipment/character/swordman.lay'))]))
                call('equipment-verify', path, ok=False)

    def test_open_and_full_verification(self):
        """损坏未注册示例时正常启动仍成功，显式全检失败。损坏注册装扮在建库前失败。"""
        with tempfile.TemporaryDirectory() as root:
            path = Path(root)/'bad.pvf'
            for name in [next(k for k in self.archive.by_path if k.endswith('/equipmentsample.equ')), self.paths[39000]]:
                data = bytearray(self.archive.data)
                data[self.archive.body + self.archive.by_path[name]['offset']] ^= 1
                path.write_bytes(data)
                del data
                db = Path(root)/(Path(name).stem+'.json')
                args = [characters.SERVER, '--pvf', path, '--database', db, '--listen', '127.0.0.1:0']
                result = subprocess.run([*args, '--verify-pvf'], capture_output=True, timeout=60)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(name.encode(), result.stderr.lower())
                self.assertFalse(db.exists())
                if name == self.paths[39000]:
                    result = subprocess.run(args, capture_output=True, timeout=15)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(name.encode(), result.stderr.lower())
                    self.assertFalse(db.exists())
                else:
                    with mysql_database.database(db), subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
                        try:
                            self.assertIn('listening', json.loads(proc.stdout.readline()))
                        finally:
                            proc.terminate()

    def test_native_equipment_levels(self):
        """用原 4E2F70 对照固定技能、徽章、临时调整、上限、未学、重复安装与卸下。"""
        from reference_skill_exe import OriginalSkills
        native = OriginalSkills()
        result = subprocess.run(["cargo", "run", "--quiet", "--target-dir", str(BINARY.parent.parent),
                                 "-p", "dnf-game", "--example", "avatar_probe", "--", str(PVF), "levels"],
                                cwd=ROOT, check=True, capture_output=True, timeout=180)
        base, rates, cases = json.loads(result.stdout)
        self.assertEqual(rates, OriginalAttributes().equipment_rates(base, [(0, 0, 10, 10)] * 2))
        self.assertEqual([c[0] for c in cases], [1, 0, 19, 20, 1])
        for learned, maximum, rows, current, worn, removed in cases:
            self.assertEqual(maximum, 20)
            self.assertEqual(rows[:-1].count([0, 46, 1]), 2)
            self.assertIn([1, 5, 1], rows)
            for changes, actual in [(rows, current), (rows[:-1], worn), ([], removed)]:
                self.assertEqual((actual['learned_level'], actual['level']),
                                 native.equipped_level(learned, maximum, changes), (learned, changes))

    def test_effects(self):
        """逐件应用装扮选择项和徽章，再核对展开动画的粒子、同帧去重、声音恢复与缺失清单。"""
        audit=json.loads((ROOT/"docs/pvf-script/evidence/avatar-effects.json").read_bytes())
        result=subprocess.run(["cargo","run","--quiet","--target-dir",str(BINARY.parent.parent),"-p","dnf-game",
                               "--example","avatar_probe","--",str(PVF)],cwd=ROOT,check=True,capture_output=True,timeout=180)
        (avatars, options, jewels), records = json.loads(result.stdout)
        self.assertEqual((avatars, options, jewels), (12513, 115503, 507))
        particles = dict(records)
        self.assertEqual(set(particles),set(sum(audit["sources"].values(),[])))
        self.assertEqual({i for i,n in particles.items() if n==0},set(sum(audit["missing"].values(),[])))
        self.assertEqual(len(particles),23)
        for pack in audit["packages"]:
            probe=subprocess.run([BINARY.with_name("npk-tool"+BINARY.suffix),"list",ROOT/"dnf-client"/pack["output"]],check=True,capture_output=True)
            self.assertCountEqual([i["path"].lower() for i in json.loads(probe.stdout)],pack["entries"])

    def test_packaged_images(self):
        """由 Rust NPK 只读目录复核 Python 输出，拒绝多包重复归属。"""
        root = ROOT/'dnf-client'
        manifest = json.loads((root/'avatar-equipment-runtime.json').read_bytes())
        names = set()
        for package in manifest['packages']:
            result = subprocess.run([BINARY.with_name('npk-tool'+BINARY.suffix), 'list', root/package['output']],
                                    capture_output=True, check=True, timeout=30)
            entries = [v['path'].lower() for v in json.loads(result.stdout)]
            self.assertCountEqual(entries, package['entries'].keys())
            self.assertTrue(names.isdisjoint(entries))
            names.update(entries)
        self.assertEqual(len(names), 18821)


class EquipmentSession(unittest.TestCase):
    """临时账号与数据库，仅通过真实 TCP 会话读取。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui

    def insert(self, slot, item, look=0, sockets=b'', space=3):
        """用测试库设置一条穿戴或库存记录。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('DELETE FROM character_items')
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,look,avatar_sockets) '
                       'SELECT character_id,?,?,?,?,? FROM characters', (space,slot,item,look,sockets))

    def test_reject_invalid_items(self):
        """未注册编号、错部位、错职业、等级不足、错外观以及错长度不可下发。"""
        p = self.peer()
        p.roster()
        p.create('穿戴甲')
        self.insert(0, 27000, space=1)
        p.send(4, bytes(1))
        with self.assertRaises((EOFError, ConnectionError)):
            p.receive()
        for row in [(0, 4294967294), (1, 39000), (1, 43400), (0, 39071),
                    (0, 39000, 39400), (0, 39000, 0, b'x')]:
            self.insert(*row)
            with self.subTest(row=row), self.assertRaises((EOFError, ConnectionError)):
                self.peer().roster()
    def seed(self, rows):
        """隔离角色中植入真实的 EQU、STK 实例及各自的有效期。"""
        p=self.peer()
        p.roster()
        p.create("装扮甲")
        with closing(mysql_database.Session(self.root/"characters.json")) as db, db:
            db.executemany("INSERT INTO character_items(character_id,space,slot,item_id,additional,durability,avatar_sockets,expires_at) "
                           "SELECT character_id,?,?,?,?,?,?,? FROM characters", rows)
        return p

    def test_inlay_move(self):
        """同堆叠两次消耗、重复孔、过时请求、越界孔、换位与卸下。"""
        from test_town_presence import TownPresence
        sockets=struct.pack("<HIHI",1,0,1,0)+bytes(18)
        p=self.seed([(1,4,39000,1,1,sockets,0),(0,169,2050,2,0,b"",0)])
        TownPresence.select(self,p,0)
        for args in [(0,0),(1,2),(0,5)]:
            p.send(214,struct.pack("<HIB",4,39000,2)+b"".join(struct.pack("<HIB",169,2050,i) for i in args))
            self.assertEqual(p.receive(),(1,214,bytes([0,17])))
        p.send(214,struct.pack("<HIB",4,39000,2)+b"".join(struct.pack("<HIB",169,2050,i) for i in [0,1]))
        self.assertEqual(p.receive(),(1,214,struct.pack("<BBHI",1,1,169,0)))
        filled=struct.pack("<HIHI",1,2050,1,2050)+bytes(18)
        self.assertEqual(p.receive()[2][-30:],filled)
        # 214 直接给出最后余量；只有装扮空间发 14，下一包应当已是移动应答。
        def move(a,b):
            """按背包、数量、穿戴、校验值顺序构造正文。"""
            p.send(19,struct.pack("<BHII",*a,1)+struct.pack("<BHII",*b,0))
            return p.receive()
        for a,b in [((1,4,39001),(3,0,0)),((1,4,39000),(3,1,0)),((1,4,39000),(3,0,39000))]:
            self.assertEqual(move(a,b),(1,19,bytes([0,21,1,3])))
        for a,b in [((1,4,39000),(3,0,0)),((1,4,0),(3,0,39000))]:
            self.assertEqual(move(a,b),(1,19,struct.pack("<BBHIBH",1,1,4,1,3,0)))
            self.assertEqual(p.receive()[:2],(0,14))
            for kind in [0,1]:
                packet=p.receive()
                self.assertEqual((packet[0],packet[1],packet[2][0]),(0,2,kind))
        with closing(mysql_database.Session(self.root/"characters.json")) as db:
            self.assertEqual(db.execute("SELECT space,slot,item_id,durability,avatar_sockets FROM character_items").fetchall(),[(1,4,39000,1,filled)])

    def test_public_equipment(self):
        """另一客户端只收 USERINFO0，透明帽换位使用刚换下装扮的外观。"""
        from test_town_presence import TownPresence,position
        a=self.seed([(1,4,42600,1,0,b"",0),(3,0,39000,1,0,b"",0)])
        with closing(mysql_database.Session(self.root/"characters.json")) as db,db:
            db.execute("UPDATE characters SET level=30")
        a.create("旁观乙",1)
        b=self.peer()
        b.roster()
        TownPresence.select(self,a,0)
        TownPresence.select(self,b,1)
        street=position(474,326,2)
        row=TownPresence.cross(self,a,street,0,785,158)
        TownPresence.cross(self,b,street,0,785,158,[(a,row)])
        a.send(19,struct.pack("<BHIIBHII",1,4,42600,1,3,0,39000,1))
        self.assertEqual(a.receive()[2][0],1)
        self.assertEqual(a.receive()[:2],(0,14))
        identity=a.receive()
        self.assertEqual(identity,b.receive())
        self.assertIn(struct.pack("<I",42600),identity[2])
        self.assertIn(struct.pack("<I",39000),identity[2])
        self.assertEqual(a.receive()[:2],(0,2))
        self.assertEqual(b.receive(), (0, 3, a.activity))
        # 以有应答的命令作为队列边界，额外身份不能留给下一条业务通知。
        b.send(0xfffe, b'\x0a')
        self.assertEqual(b.receive(), (1, 0xfffe, bytes([0, 19])))
        with closing(mysql_database.Session(self.root/"characters.json")) as db:
            self.assertEqual(db.execute("SELECT space,item_id,look FROM character_items ORDER BY space").fetchall(),
                             [(1,39000,0),(3,42600,39000)])

    def test_expiry(self):
        """绝对过期、限时到期与在线卸下，保持永久装扮。"""
        from test_town_presence import TownPresence
        p=self.seed([(3,0,39000,1,0,b"",0),(1,5,39167,1,0,b"",0),(1,6,39072,1,0,b"",0)])
        with closing(mysql_database.Session(self.root/"characters.json")) as db,db:
            db.execute("UPDATE character_items SET expires_at=UNIX_TIMESTAMP()+3 WHERE space=3")
        p.sock.settimeout(12)
        TownPresence.select(self,p,0)
        self.assertIn(struct.pack("<I",39000),p.identity)
        for subtype in [0,1]:
            kind,op,body=p.receive()
            self.assertEqual((kind,op,body[0]),(0,2,subtype))
        with closing(mysql_database.Session(self.root/"characters.json")) as db:
            self.assertEqual(db.execute("SELECT item_id FROM character_items").fetchall(),[(39072,)])

    def test_dev_seed(self):
        """只在开发开关生效期间建角发放，覆盖六职业、回滚、重登及再次关闭。"""
        from test_town_presence import TownPresence
        self.seed([]).close()
        self.stop()
        self.start('--dev-seed-items')
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT count(*) FROM character_items').fetchone(), (0,))
            # 强制首堆徽章写入失败，前面的装扮和角色必须一起回滚。
            mysql_database.ddl(self.root/'characters.json',
                               "CREATE TRIGGER fail_seed BEFORE INSERT ON character_items FOR EACH ROW "
                               "BEGIN IF NEW.space=0 THEN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='test rollback'; END IF; END")
            p = self.peer()
            p.roster()
            with self.assertRaises((EOFError, ConnectionError)):
                p.create('回滚甲')
            p.close()
            mysql_database.ddl(self.root/'characters.json', 'DROP TRIGGER fail_seed')
            self.assertEqual(db.execute('SELECT count(*) FROM characters').fetchone(), (1,))
            self.assertEqual(db.execute('SELECT count(*) FROM character_items').fetchone(), (0,))
            p = self.peer()
            p.roster()
            for job, suffix in enumerate('甲乙丙丁戊己'):
                self.assertEqual(p.create('开发'+suffix, job)[0], bytes([1]))
            self.assertEqual(p.create('开发甲', 0)[0], bytes([0, 18]))
            for job, skill in enumerate([2054, 2054, 2540037, 2540050, 2540069, 2540038]):
                rows = db.execute("SELECT space,slot,item_id,additional,avatar_sockets,acquired_at "
                                  "FROM character_items JOIN characters USING(character_id) "
                                  "WHERE slot_index=? ORDER BY space,slot", (job+1,)).fetchall()
                jewels, avatars = rows[:8], rows[8:]
                self.assertEqual([r[:2] for r in jewels], [(0, n) for n in range(169, 177)])
                self.assertEqual([r[2] for r in jewels], [2050, 2051, 2052, 2053, skill, 2055, 2056, 2550000])
                self.assertEqual([r[:2] for r in avatars], [(1, n) for n in range(29 + (job >= 4))])
                self.assertEqual(avatars[-1][2], [40601, 44601, 48601, 52601, 56601, 1640001][job])
                selected = db.execute("SELECT durability FROM character_items JOIN characters USING(character_id) "
                                      "WHERE slot_index=? AND space=1 AND slot=?", (job+1, avatars[-1][1])).fetchone()
                self.assertEqual(selected, (int(job == 0),))
                self.assertTrue(all(len(r[4]) == 30 for r in avatars))
                self.assertTrue(all(r[5] > 0 for r in rows))
                holes = [m for r in avatars for m, item in struct.iter_unpack('<HI', r[4]) if not item and m]
                for row, mask in zip(jewels, [1, 2, 4, 8, 16, 3, 7, 15]):
                    self.assertGreater(row[3], 0)
                    self.assertEqual(row[3], sum(bool(m & mask) for m in holes))
                TownPresence.select(self, p, job+1)
                p.send(7)
                self.assertEqual(p.receive(), (1, 7, bytes([1, 0])))
                p.roster()
            p.close()
            # 模拟已消耗一堆徽章，重登时不能补发。
            with db:
                db.execute('DELETE FROM character_items WHERE slot=169')
            before = db.execute('SELECT * FROM character_items ORDER BY character_id,space,slot').fetchall()
            p = self.peer()
            p.roster()
            TownPresence.select(self, p, 1)
            p.close()
            self.stop()
            self.start()
            p = self.peer()
            p.roster()
            self.assertEqual(p.create('关闭甲')[0], bytes([1]))
            self.assertEqual(db.execute('SELECT * FROM character_items ORDER BY character_id,space,slot').fetchall(), before)

    def test_avatar_skill_level(self):
        """真实穿脱上衣 40601 的第二项，核对上挑等级、说明、数字像素和持久化学习表。"""
        from test_skill_quickslot import ENTER, pointer, TownReference, QuickSlotMachine
        self.seed([(1, 0, 40601, 1, 1, b'', 0)]).close()
        events = ENTER.copy()
        for name, target in [('base', None), ('worn', (358, 285)), ('removed', (520, 158))]:
            if target:
                events += [dict(type='key', key='I'), dict(type='click', control='inventory:kind:1')]
                events += right_click(*target) + [dict(type='key', key='I')]
            events += [pointer(420, 451), dict(type='checkpoint', name=name),
                       pointer(300, 200), dict(type='checkpoint', name=name+'-image',
                                               screenshot=str(self.root/(name+'.png')))]
        points = self.ui(events, 'levels')[0]['checkpoints']
        native = QuickSlotMachine()
        ref = TownReference()
        for name, expected in [('base', 1), ('worn', 2), ('removed', 1)]:
            point = points[name]
            slot = next(s for s in point['game_ui']['hud']['skill_slots']
                        if s['icon'] and s['icon']['id'] == 46)
            for data in [slot['icon'], point['ui']['skill_info']]:
                self.assertEqual((data['learned_level'], data['level']), (1, expected), name)
            label, value = native.level_label(1, expected)
            ref.canvas = bytearray(WIDTH * HEIGHT * 3)
            ref.sprite('character/swordman/effect/skillicon.img', 94, (408, 441))
            ref.sprite('interface/skillbuywindow.img', label, (417, 441))
            from reference_npk import resolve
            digit = label + 1 + value
            width = resolve(ref.images['sprite/interface/skillbuywindow.img'][1], digit)[1]['canvas_width']
            # BB6FA5 右对齐先减去宽度和 -1 间距，再绘制最右位。
            ref.sprite('interface/skillbuywindow.img', digit, (435 - (width - 1), 441))
            ref.sprite('interface/option/shortcut.img', slot['key'], (408, 441))
            actual = b''.join(png(self.root/(name+'.png'))[2])
            for y in range(441, 450):
                start = (WIDTH*y + INSET + 417)*3
                self.assertEqual(actual[start:start+54], ref.canvas[start:start+54], (name, y))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT level FROM character_skills WHERE skill_id=46').fetchall(), [(1,)])

    def test_worn_skill_dungeon(self):
        """穿上真实上衣后重新选角，校验进图、换槽、施放用到的上挑等级与学习表分离。"""
        from test_skill_quickslot import gate_events, drag, key, pointer
        from test_town_presence import TownPresence
        peer = self.seed([(3, 3, 40601, 1, 1, b'', 0)])
        TownPresence.select(self, peer, 0)
        peer.close()
        # 只在隔离库内构造临近 SKL 绝对上限的学习记录。
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            self.assertEqual(db.execute("UPDATE character_skills SET level=19 WHERE skill_id=46").rowcount, 1)
        events = gate_events()
        events[3:3] = drag((420, 452), (389, 416))
        events += [dict(type='click', control='worldmap-start'), dict(type='wait_server'),
                   dict(type='pointer_leave'), dict(type='tick', milliseconds=1000),
                   dict(type='wait_server'), dict(type='tick', milliseconds=2400),
                   dict(type='tick', milliseconds=32), pointer(389, 416),
                   dict(type='checkpoint', name='ready'), key('KeyQ', True),
                   dict(type='tick', milliseconds=32), key('KeyQ', False)]
        result, _ = self.ui(events, 'cast')
        ready = result['checkpoints']['ready']
        for point in [result['checkpoints']['gate'], ready, result]:
            slot = next(s for s in point['game_ui']['hud']['skill_slots'] if s['slot'] == 216)
            icon = slot['icon']
            self.assertEqual((icon['id'], icon['learned_level'], icon['level']), (46, 19, 20))
        # 默认 27900 的子类 2 在鬼剑士 CHR 中物理 MP 倍率为 1.1，上挑 Lv20 的 SKL 消耗为 18。
        cost = int(18 * 1.1)
        self.assertIn(f'MP {cost}', [e['text'] for e in ready['ui']['skill_info']['entries']])
        self.assertEqual(ready['dungeon']['mp'] - result['dungeon']['mp'], cost)
        self.assertTrue(result['dungeon']['z_cooling'])

    def test_avatar_window(self):
        """开发种子建角后通过真实按钮镶嵌、穿脱，比较三份同一角色属性。"""
        self.stop()
        self.start('--dev-seed-items')
        p = self.peer()
        p.roster()
        self.assertEqual(p.create('装扮甲')[0], bytes([1]))
        p.close()
        events=[dict(type="wait_server"),dict(type="key",key="Enter"),dict(type="wait_server"),
                dict(type="checkpoint",name="before"),dict(type="key",key="I")]
        events.extend([dict(type="click", control="inventory:kind:1"),
                       dict(type="key_state", key="ShiftLeft", down=True),
                       *right_click(358, 285), dict(type="key_state", key="ShiftLeft", down=False),
                       dict(type="pointer", x=358, y=285), dict(type="mouse", down=True),
                       dict(type="pointer", x=196, y=292), dict(type="mouse", down=False),
                       dict(type="click", control="jewel:accept")])
        events.extend([dict(type="wait_server"), dict(type="tick", milliseconds=800)])
        events.extend(right_click(358, 285))
        events.append(dict(type="checkpoint",name="worn"))
        events.extend(right_click(520, 124))
        result,_=self.ui(events,"avatar")
        def stats(report):
            """按角色实际属性取值，不依赖面板格式化。"""
            return report["game_ui"]["status"]["attributes"]["values"]
        before=stats(result["checkpoints"]["before"])
        worn=stats(result["checkpoints"]["worn"])
        # 普通帽子也会改变装备层的数量和顺序，检查两个独立的播放实例。
        for point in (result["checkpoints"]["worn"], result):
            states = dict(zip(point["control_names"], point["ui"]["states"]))
            for prefix in ("inventory:preview:", "appearance-"):
                frames = {v["animation"]["frame"] for k, v in states.items() if k.startswith(prefix)}
                self.assertEqual(frames, {2})
        self.assertEqual(stats(result),before)
        for tag,amount in [("[magical defense]",15),("[hp max]",100),("[mp max]",100)]:
            self.assertEqual(worn[tag]["base"],before[tag]["base"]+amount)
        original = OriginalAttributes()
        for point in (result["checkpoints"]["before"], result["checkpoints"]["worn"], result):
            status = point["game_ui"]["status"]
            maxima = tuple(stats(point)[f"[{name} max]"]["base"] for name in ("hp", "mp"))
            self.assertEqual(original.town_current(*maxima), maxima)
            self.assertEqual((status["hp"]["value"], status["mp"]["value"]), maxima)
        item=result["game_ui"]["data"]["inventory"]["spaces"]["1"]["0"]
        self.assertEqual(bytes(item["avatar_sockets"])[8:12],struct.pack("<I",2050))

    def test_swap_checksum(self):
        """用原指令核对物品移动前后校验值、掩码和非空落点，失败不提交。"""
        from reference_dungeon_exe import DungeonMachine, loading_data
        from test_town_presence import TownPresence
        p=self.seed([(0,169,2050,3,0,b'',0),(0,170,2051,1,0,b'',0),
                     (0,3,27000,43,11,b'',0),(1,4,39000,1,0,b'',0)])
        TownPresence.select(self,p,0)
        currency,_=loading_data(self.root,'装扮甲')
        machine=DungeonMachine()

        def value(slot):
            """同一个连接值，数量三的徽章按最新位置参与。"""
            return machine.inventory(currency,[],[(slot,2050,3,None,0),(170,2051,1,None,0),(3,27000,1,0,11)],0x2345)

        def move(space,a,b,check,ok=False):
            """验证应答空间、先目标后来源和同栏零数量。"""
            p.send(19,struct.pack('<BHIIBHII',space,*a,0,space,*b,check))
            if not ok:
                self.assertEqual(p.receive(),(1,19,bytes([0,21,space,space])))
                return
            self.assertEqual(p.receive(),(1,19,struct.pack('<BBHIBH',1,space,a[0],0,space,b[0])))
            kind,opcode,body=p.receive()
            self.assertEqual((kind,opcode,body[:3]),(0,14,bytes([space,2,0])))

        first=value(169)
        for a,b in [((168,0),(169,2050)),((232,0),(169,2050)),((170,0),(169,2050)),
                    ((169,2050),(169,2050)),((171,0),(169,2051))]:
            move(0,a,b,first ^ 1)
        move(0,(231,0),(169,2050),first ^ 0x80000000)
        move(0,(231,0),(169,2050),first,True)
        move(1,(5,0),(4,39000),first)
        move(1,(5,0),(4,39000),value(231)^1)
        move(1,(5,0),(4,39000),value(231),True)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT slot,item_id,additional FROM character_items ORDER BY slot').fetchall(),
                             [(3,27000,43),(5,39000,1),(170,2051,1),(231,2050,3)])

    def test_item_drag(self):
        """左键穿脱、指定空格、交换、边界、滚动、徽章换位都由真实鼠标沿触发。"""
        self.seed([(1,0,41525,1,0,b'',0), (1,1,39000,1,0,b'',0),
                   (0,169,2050,3,0,b'',0), (0,170,2051,1,0,b'',0)]).close()
        events = [dict(type='wait_server'), dict(type='key',key='Enter'),dict(type='wait_server'),
                  dict(type='key',key='I'),dict(type='click',control='inventory:kind:1')]

        def drag(start,end,name,scroll=False):
            """按住时保存悬停、提示和真实槽位，释放后等服务端完成同步。"""
            events.extend([dict(type='pointer',x=start[0],y=start[1]),dict(type='mouse',down=True)])
            if scroll:
                events.append(dict(type='wheel',lines=-100))
            held = dict(type='checkpoint',name=name+'-held')
            done = dict(type='checkpoint',name=name)
            if name in ('cancel','equip'):
                for point in (held,done):
                    point['screenshot'] = str(self.root/(point['name']+'.png'))
            events.extend([dict(type='pointer',x=end[0],y=end[1]),held,
                           dict(type='mouse',down=False),dict(type='wait_server'),done])

        events.extend([dict(type='pointer',x=358,y=285),dict(type='mouse',down=True),
                       dict(type='window_focus',value=False),dict(type='window_focus',value=True),
                       dict(type='pointer',x=505,y=115),dict(type='mouse',down=False),dict(type='wait_server')])
        drag((358,285),(401,166),'cancel')
        drag((358,285),(388,285),'swap')
        drag((388,285),(505,115),'equip')
        events.append(dict(type='click',control='inventory:avatar-page:1'))
        drag((487,192),(418,285),'off')
        drag((418,285),(566,205),'again')
        drag((487,192),(358,285),'fallback')
        drag((388,285),(418,285),'restore')
        drag((418,285),(402,285),'edge')
        drag((388,285),(358,285),'scroll',True)
        events.append(dict(type='click',control='inventory:avatar-page:1'))
        drag((358,285),(388,285),'jewel')
        drag((388,285),(538,375),'empty')
        report,_=self.ui(events,'drag')
        points=report['checkpoints']

        def slots(name,space='1'):
            """忽略显示顺序，按服务器回传的实际槽号比较。"""
            return {int(k):v['id'] for k,v in points[name]['game_ui']['data']['inventory']['spaces'][space].items() if space!='0' or int(k)>=169}

        def pixels(name, x):
            """鼠标在其他区域时比较原格，避免光标覆盖源图标。"""
            return region(b''.join(png(self.root/(name+'.png'))[2]), (x,271,28,28))

        self.assertTrue(pixels('cancel-held',344) != pixels('cancel',344))
        self.assertTrue(pixels('equip-held',374) == pixels('equip',374))
        self.assertEqual(slots('cancel'),{0:41525,1:39000})
        self.assertEqual(slots('swap'),{0:39000,1:41525})
        self.assertEqual(slots('equip-held'),slots('swap'))
        self.assertFalse(points['equip-held']['ui'].get('item_info'))
        self.assertEqual(points['equip-held']['ui']['item_hover']['slot'],7)
        self.assertEqual(slots('equip'),{0:39000})
        self.assertIn('inventory:worn:7',points['equip']['control_names'])
        self.assertEqual(slots('off'),{0:39000,2:41525})
        self.assertEqual(slots('again'),{0:39000})
        self.assertEqual(slots('fallback'),{0:39000,1:41525})
        self.assertEqual(slots('edge'),{0:39000,1:41525})
        self.assertEqual(slots('scroll'),{0:39000,77:41525})
        self.assertEqual(slots('jewel','0'),{169:2051,170:2050})
        self.assertEqual(slots('empty','0'),{169:2051,196:2050})

    def test_drag_exchange(self):
        """同部位替换和卸到占用格，确认两件装扮各自的镶嵌数据和来源不混淆。"""
        filled = struct.pack('<HIHI',1,2050,1,0) + bytes(18)
        self.seed([(3,0,39000,1,1,filled,0),(1,0,42600,1,0,b'',0)]).close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=30')
        events = [dict(type='wait_server'), dict(type='key',key='Enter'),dict(type='wait_server'),
                  dict(type='key',key='I'),dict(type='click',control='inventory:kind:1')]
        for start,end,step in [((358,285),(505,115),'clear'),((520,124),(358,285),'normal')]:
            events.extend([dict(type='pointer',x=start[0],y=start[1]),dict(type='mouse',down=True),
                           dict(type='pointer',x=end[0],y=end[1]),dict(type='mouse',down=False),
                           dict(type='wait_server'),dict(type='checkpoint',name=step)])
        report,_=self.ui(events,'exchange')
        for step,bag,worn in [('clear',39000,42600),('normal',42600,39000)]:
            state=report['checkpoints'][step]['game_ui']['data']
            item=state['inventory']['spaces']['1']['0']
            head=next(i for d in state['details'] for i in d['equipment'] if i['slot']==0)
            self.assertEqual((item['id'],head['id']),(bag,worn))
            self.assertEqual(bytes((item if bag==39000 else head)['avatar_sockets']),filled)
            self.assertEqual(head['look'],39000 if worn==42600 else 0)

    def test_avatar_swap_motion(self):
        """左键不穿脱，右键释放后展开武器和原武器都接续主体的帧内进度。"""
        self.seed([(1, 0, 41525, 1, 0, b'', 0)]).close()
        events = [dict(type='wait_server'), dict(type='key', key='Enter'), dict(type='wait_server'),
                  dict(type='tick', milliseconds=200), dict(type='key', key='I'),
                  dict(type='click', control='inventory:kind:1'), dict(type='tick', milliseconds=800)]
        for name, x, y in [('wear', 358, 285), ('off', 487, 192)]:
            events.extend([dict(type='pointer', x=x, y=y), dict(type='mouse', down=True),
                           dict(type='mouse', down=False), dict(type='wait_server'),
                           dict(type='checkpoint', name=name+'-left'),
                           dict(type='right_mouse', down=True), dict(type='checkpoint', name=name+'-down'),
                           dict(type='right_mouse', down=False), dict(type='wait_server'),
                           dict(type='checkpoint', name=name), dict(type='tick', milliseconds=100),
                           dict(type='checkpoint', name=name+'-next')])
        # 卸下时城镇刚进入第零帧，静看帧号无法发现该层是否重新计时。
        events.extend([dict(type='tick', milliseconds=450), dict(type='checkpoint', name='loop')])
        report, _ = self.ui(events, 'swap-motion')
        for step, equipped, preview, town in [
            ('wear-left', False, 2, 3), ('wear-down', False, 2, 3), ('wear', True, 2, 3),
            ('wear-next', True, 3, 0), ('off-left', True, 3, 0), ('off-down', True, 3, 0),
            ('off', False, 3, 0), ('off-next', False, 3, 0), ('loop', False, 0, 1),
        ]:
            point = report['checkpoints'][step]
            states = dict(zip(point['control_names'], point['ui']['states']))
            self.assertEqual('inventory:worn:7' in states, equipped, step)
            self.assertEqual('inventory:avatar-item:0' in states, not equipped, step)
            for prefix, expected in [('inventory:preview:', preview), ('appearance-', town)]:
                frames = [v['animation']['frame'] for k, v in states.items() if k.startswith(prefix)]
                self.assertEqual(frames, [expected] * 9, (step, prefix))

    def test_avatar_preview_and_scroll(self):
        """逐像素核对光环与休息 ANI，实际命中下箭头、滑块和两页末格。"""
        self.seed([]).close()

        def point(name):
            """保存同一场景时刻的像素与动画状态。"""
            return dict(type='checkpoint', name=name, screenshot=str(self.root/f'{name}.png'))

        def pointer(y):
            """在装扮栏滚动条中线上移动。"""
            return dict(type='pointer', x=569, y=y)

        layers = [f'inventory:preview:0-{i}' for i in range(9)]
        events = [dict(type='wait_server'), dict(type='key', key='Enter'), dict(type='wait_server'),
                  dict(type='key', key='I'), dict(type='click', control='inventory:kind:1'),
                  dict(type='pointer', x=90, y=90), point('start'),
                  dict(type='tick', milliseconds=800), point('playing')]
        for control in layers + ['inventory:circle']:
            events.append(dict(type='visible', control=control, value=False))
        events.extend([point('background'), pointer(385), dict(type='mouse', down=True),
                       dict(type='mouse', down=False), point('arrow'), dict(type='wheel', lines=100),
                       pointer(286), dict(type='mouse', down=True), pointer(366),
                       dict(type='mouse', down=False), point('bottom'),
                       dict(type='click', control='inventory:avatar-page:1'), point('jewels'),
                       pointer(385), dict(type='wheel', lines=-100), point('jewel-bottom'),
                       dict(type='click', control='inventory:avatar-page:0'), point('back')])
        report, _ = self.ui(events, 'preview')
        points = report['checkpoints']

        def states(name):
            """从检查点按控件名读取可见实例。"""
            pt = points[name]
            return dict(zip(pt['control_names'], pt['ui']['states']))

        for name, frame in [('start', 0), ('playing', 2)]:
            scene = states(name)
            self.assertEqual(scene['inventory:circle']['position'], [339, 188])
            for layer in layers:
                self.assertEqual(scene[layer]['position'], [399, 217])
                self.assertEqual(scene[layer]['animation']['frame'], frame)
                # UI 播放器由游戏时钟逐帧赋值，单独的 UI 自播标记应保持关闭。
                self.assertFalse(scene[layer]['animation']['playing'])
        for name, row, last in [('start', 0, 27), ('arrow', 1, 34), ('bottom', 11, 104),
                                ('jewels', 0, 196), ('jewel-bottom', 5, 231), ('back', 11, 104)]:
            scene = states(name)
            scroll = scene['inventory:avatar-scroll']
            self.assertEqual(scroll['size'], [9, 127])
            self.assertEqual(scroll['value'], row, name)
            self.assertIn(f'inventory:avatar-slot:{last}', scene)

        # 从没有预览的同一画面独立叠加原图和九层 Rest，不依赖城镇背景是否在播放。
        reference = Reference()
        manifest = json.loads((ROOT/'dnf-client/game-ui-resources.json').read_bytes())
        path = 'sprite/interface/newiteminventory.img'
        package = next(p for p in manifest['packages'] if any(e['path'] == path for e in p['entries']))
        source = ROOT/'dnf-client'/package['output']
        with source.open('rb') as stream:
            entry = next(e for e in read_index(stream, source.stat().st_size, filename_key(ROOT/'raw-exe/DNF.exe'))
                         if e['path'].lower() == path)
            stream.seek(entry['offset'])
            raw = stream.read(entry['bytes'])
            reference.images[path] = raw, parse_img(raw)
        reference.canvas = bytearray(b''.join(png(self.root/'background.png')[2]))
        reference.sprite(path, 18, (339, 188), effect=2)
        reference.swordman(800, position=(399, 217))
        rect = (336, 84, 130, 153)
        actual = region(b''.join(png(self.root/'playing.png')[2]), rect)
        self.assertTrue(actual == region(reference.canvas, rect), '装扮预览像素与独立组合不符')

    def test_asset_gaps(self):
        """缺图、缺动作和已消歧的重名图共存时仍能选角、入城，并保留原装备。"""
        data = json.loads((ROOT/'docs/pvf-script/evidence/avatar-assets.json').read_bytes())
        images = {i for ids in data['missing_images'].values() for i in ids}
        actions = {i for row in data['missing_ani'] for i in row['ids']}
        resolved = {i for row in data['resolved_duplicates'].values() for i in row['ids']}
        self.assertEqual((len(images | actions), len(resolved - images - actions)), (188, 38))
        self.assertIn(40241, images)
        self.assertIn(39966, actions)
        self.assertIn(102531413, resolved)
        p = self.seed([])
        p.create('重名乙', 1)
        p.close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=30')
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id) '
                           'SELECT character_id,3,?,? FROM characters WHERE job=?',
                           [(2, 39966, 0), (6, 40241, 0), (7, 102531413, 1)])
        report, _ = self.ui([dict(type='wait_server'), dict(type='key', key='Enter'),
                             dict(type='wait_server'), dict(type='key', key='M')], 'gaps')
        self.assertEqual(report['flow']['page'], 'town')
        self.assertIn(102531413, [a['item'] for a in report['flow']['characters'][1]['appearance']])
        equipped = report['game_ui']['data']['details'][0]['equipment']
        self.assertEqual({entry['id'] for entry in equipped}, {39966, 40241})

    def test_sets_and_expand(self):
        """计件、整套、展开武器与退回默认外观。"""
        self.seed([(3,slot,item,1,0,b"",0) for slot,item in zip([0,1,2,7],[39020,39452,39816,41525])]).close()
        for remove,delta in [([7,2],5),([0],15)]:
            if delta==15:
                with closing(mysql_database.Session(self.root/"characters.json")) as db,db:
                    db.execute("DELETE FROM character_items")
                    db.executemany("INSERT INTO character_items(character_id,space,slot,item_id) SELECT character_id,3,?,? FROM characters",
                                   enumerate([39081,39520,39865,40730,41129,41905,40261,41464]))
            events=[dict(type="wait_server"),dict(type="key",key="Enter"),dict(type="wait_server"),
                    dict(type="key",key="I"),dict(type="click",control="inventory:kind:1"),dict(type="checkpoint",name="equipped")]
            centers = {0: (520, 124), 2: (553, 124), 7: (487, 192)}
            for slot in remove:
                events.extend(right_click(*centers[slot]))
            result,_=self.ui(events,f"sets{delta}")
            worn=result["checkpoints"]["equipped"]["game_ui"]["status"]["attributes"]["values"]
            after=result["game_ui"]["status"]["attributes"]["values"]
            self.assertEqual(worn["[physical attack]"]["base"]-after["[physical attack]"]["base"],delta)
            if delta==5:
                self.assertAlmostEqual(worn["[attack speed]"]["multiplier"],0.98)
                self.assertAlmostEqual(after["[attack speed]"]["multiplier"],0.97)

    def test_weapon_aura(self):
        """用原 EXE 的等级选行和绘制指令合成参考图，逐像素比较武器、相邻身体和背景。"""
        from reference_upgrade_aura import WeaponReference
        reference = WeaponReference()
        self.seed([(3, 9, 27000, 0, 17, b'', 0)]).close()
        rect = (56, 54, 129, 147)
        for level, option in [(0, 0), (1, 0), (12, 0), (12, 4), (15, 0), (21, 4)]:
            with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
                db.execute('UPDATE characters SET level=60')
                db.execute('UPDATE character_items SET attribute=?, enhance_type=?, enhance_value=?',
                           (level, option, 17 if option else 0))
            events = [dict(type='wait_server')]
            times = [0, 100, 350, 500, 717] if level == 12 else [600]
            previous = 0
            for ms in times:
                events += [dict(type='tick', milliseconds=ms-previous),
                           dict(type='checkpoint', name=str(ms), screenshot=str(self.root/f'{level}-{option}-{ms}.png'))]
                previous = ms
            self.ui(events, f'aura-{level}-{option}')
            for ms in times:
                reference.sample(level, int(bool(option)), ms)
                reference.selection(ms, actor=True, equipment=[39400,40600,41000,41800,27000])
                actual = region(b''.join(png(self.root/f'{level}-{option}-{ms}.png')[2]), rect)
                self.assertTrue(actual == region(reference.canvas, rect), (level, option, ms))

    def test_weapon_aura_swap(self):
        """城镇中原地换同编号的增幅、强化与普通武器，武器层随换装应答刷新。"""
        from test_item_hover import OPEN, checkpoint
        self.seed([(space, slot, 27000, 0, 17, b'', 0) for space, slot in [(0,9),(0,10),(3,9)]]).close()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.execute('UPDATE character_items SET attribute=12,enhance_type=3,enhance_value=17 WHERE space=3')
            db.execute('UPDATE character_items SET attribute=44 WHERE space=0 AND slot=9')
        events = OPEN + [dict(type='tick', milliseconds=213), checkpoint('amp')]
        events += right_click(348, 220) + [checkpoint('upgrade')]
        events += right_click(378, 220) + [checkpoint('plain')]
        events += right_click(348, 220) + [checkpoint('back')]
        points = self.ui(events, 'aura-swap')[0]['checkpoints']
        for name, expected in [('amp', [25,25]), ('upgrade', [24,24]), ('plain', []), ('back', [25,25])]:
            states = points[name]['ui']['states']
            self.assertEqual([s['weapon_attribute'] for s in states if 'weapon_attribute' in s], expected, name)

    def test_upgrade_appearance(self):
        """实例经 MySQL 和 USERINFO1 到面板，验证独立追加及智力未重复结算。"""
        self.seed([(3,9,27000,0,17,b'',0)]).close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=30')
            db.execute('UPDATE character_items SET attribute=12, enhance_type=4, enhance_value=17')
        report, _ = self.ui([dict(type='wait_server'), dict(type='key', key='Enter'),
                             dict(type='wait_server'), dict(type='key', key='M')], 'upgrade')
        states = dict(zip(report['control_names'], report['ui']['states']))
        self.assertEqual([states[f'personal:attribute-value:{i}']['text'] for i in (3,6,7)],
                         ['98','44','54'])
        attributes = report['game_ui']['status']['attributes']
        self.assertEqual(attributes['armor_ignore_attack'], [21,25])

    def test_appearance(self):
        """真实帽子在选角和城镇加载，并按 hide equipment 与 hide layer 隐去默认头发。"""
        p = self.peer()
        p.roster()
        p.create('穿戴乙')
        p.close()
        self.insert(0, 39072)
        report, output = self.ui([dict(type='wait_server')], 'roster')
        # 独立组合原图，明确指定帽子与其余四件可见装备，不复用客户端的隐藏判断。
        reference = Reference()
        manifest = json.loads((ROOT/'dnf-client/avatar-equipment-runtime.json').read_bytes())
        for package in manifest['packages']:
            if not any('/swordman/equipment/avatar/cap/' in k for k in package['entries']):
                continue
            path = ROOT/'dnf-client'/package['output']
            with path.open('rb') as stream:
                for entry in read_index(stream, path.stat().st_size, filename_key(ROOT/'raw-exe/DNF.exe')):
                    stream.seek(entry['offset'])
                    raw = stream.read(entry['bytes'])
                    reference.images[entry['path'].lower()] = (raw, parse_img(raw))
        reference.selection(actor=True, equipment=[39072,40600,41000,41800,27900])
        rect = (56,54,129,147)
        self.assertEqual(region(b''.join(png(output)[2]), rect), region(reference.canvas, rect))
        self.assertEqual(len([n for n in report['control_names'] if n.startswith('appearance-')]), 9)
        self.assertEqual(report['flow']['characters'][0]['appearance'][0]['item'], 39072)
        report, _ = self.ui([dict(type='wait_server'), dict(type='key', key='Enter'),
                             dict(type='wait_server'), dict(type='key', key='M')], 'town')
        self.assertEqual(report['flow']['page'], 'town')
        item = report['game_ui']['data']['details'][0]['equipment'][0]
        self.assertEqual(item['id'], 39072)
        self.assertEqual(item['avatar_sockets'], [0]*30)


if __name__ == '__main__':
    unittest.main()
