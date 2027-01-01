"""隔离原指令、真实回环频道、离屏输入和临时库存检查。"""
from contextlib import closing
import csv
import mysql_database
import struct
import subprocess
import sys
import unittest

from test_pvf import ROOT
import test_equipment
from test_equipment import right_click
from test_item_hover import OPEN, click
from test_skill_info import checkpoint, press
from test_skill_quickslot import pointer
import test_town_presence


class NativeBooster(unittest.TestCase):
    """只替代外部字段读写，不替代跳表、数量乘法和发包。"""

    def test_request(self):
        """直接执行 EXE 命令构造和 STK 权重乘法。"""
        from reference_dungeon_exe import DungeonMachine
        from unicorn.x86_const import UC_X86_REG_ECX
        m = DungeonMachine()
        m.parts = []
        m.run(0x58A580, 0x58A5A4, esi=41)
        self.assertEqual(struct.unpack_from('<H', m.parts[0], 1)[0], 170)
        self.assertEqual(b''.join(m.parts[1:]), struct.pack('<H', 41))
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.write_i(m.vector + 0x4c, 20)
        m.write_i(m.vector + 0xe8, 1000)
        m.cpu.reg_write(UC_X86_REG_ECX, m.vector)
        self.assertEqual(m.integer(0x48bf10), 20000)
        for kind, expected in [(13, 0), (14, 0), (15, 2), (16, 2)]:
            m.write_i(m.vector + 0xf4, kind)
            m.cpu.reg_write(UC_X86_REG_ECX, m.vector)
            self.assertEqual(m.integer(0x47d840), expected)

    def test_weight_branch(self):
        """执行原版有符号比较，覆盖等于、相差一克的两侧。"""
        from reference_dungeon_exe import DungeonMachine
        m = DungeonMachine()
        m.cpu.mem_write(0x402180, bytes.fromhex('b8409c0000 c3'))
        m.cpu.mem_write(0xa6c8a0, b'\xa1' + struct.pack('<I', m.vector) + b'\xc3')
        for limit, stop in [(39999, 0x58A4C8), (40000, 0x58A4C8), (40001, 0x58A50A)]:
            m.write_i(m.vector, limit)
            m.run(0x58A4B3, stop)

    def test_weight_limit(self):
        """执行角色上限 getter 的整数转浮点、乘法与截断，只替代外部属性地址和解包。"""
        from reference_dungeon_exe import DungeonMachine
        from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_FPCW
        m = DungeonMachine()
        m.cpu.reg_write(UC_X86_REG_FPCW, 0x027f)
        m.write_i(0x10dc134, m.owner)
        m.write_i(m.owner, m.owner_table)
        m.write_i(m.owner_table + 0x368, m.code)
        m.cpu.mem_write(m.code, b'\xb8' + struct.pack('<I', m.vector) + bytes.fromhex('c20400'))
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.cpu.mem_write(0x438b60, bytes.fromhex('d901 c3'))
        for base, multiplier, expected in [(40000, 1.0, 40000), (43000, 1.0, 43000),
                                           (43003, 1.25, 53753), (16777217, 1.0, 16777216)]:
            m.write_i(m.vector + 0x1f8, base)
            m.cpu.mem_write(m.vector + 0x200, struct.pack('<f', multiplier))
            m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
            self.assertEqual(m.integer(0x486cb0), expected)

    def test_sound(self):
        """独立复读两个 NPK，核对唯一导出项与原始 WAV 完全一致。"""
        from reference_npk import filename_key, read_index
        from consumable_research import load_sources
        key = filename_key(ROOT/'raw-exe/DNF.exe')
        samples = []
        for folder, name in [(load_sources()['client'], 'sounds_effect.npk'),
                             (ROOT/'dnf-client', 'booster_sounds_effect.npk')]:
            path = folder/'SoundPacks'/name
            with path.open('rb') as stream:
                entries = read_index(stream, path.stat().st_size, key)
                if samples:
                    self.assertEqual(len(entries), 1)
                entry, = [e for e in entries if e['path'] == 'sounds/effect/gift_open.wav']
                stream.seek(entry['offset'])
                samples.append(stream.read(entry['bytes']))
        self.assertEqual(samples[0], samples[1])

    def test_evidence(self):
        """独立解析注册清单并逐组对照 Rust 规则和证据。"""
        subprocess.run([sys.executable, 'tools/booster_evidence.py', '--check'], cwd=ROOT, check=True)


class BoosterSession(unittest.TestCase):
    """测试进程只写独立临时数据库。"""
    setUp = test_equipment.EquipmentSession.setUp
    start = test_equipment.EquipmentSession.start
    stop = test_equipment.EquipmentSession.stop
    tearDown = test_equipment.EquipmentSession.tearDown
    peer = test_equipment.EquipmentSession.peer
    ui = test_equipment.EquipmentSession.ui
    seed = test_equipment.EquipmentSession.seed

    def enter(self, rows):
        """以初始库存完成选角和进城，保留对应数据库供事务断言。"""
        self.path = self.root / 'characters.json'
        peer = self.seed([(0, slot, item, amount, 0, b'', 0) for slot, item, amount in rows])
        test_town_presence.TownPresence.select(self, peer, 0)
        return peer

    def test_all_registered(self):
        """对全部注册礼包各发送一次真实请求。每批放回选角后才重置临时角色的库存。"""
        from booster_evidence import Archive, parse_groups
        archive = Archive((ROOT/'dnf-client/Script.pvf').read_bytes())
        with (ROOT/'docs/pvf-script/items/boosters.tsv').open(encoding='utf8') as stream:
            rows = list(csv.DictReader(stream, delimiter='\t'))
        available = {int(r['编号']) for r in rows if r['状态'] == '开放'}
        self.assertEqual((len(rows), len(available)), (137, 131))
        self.assertTrue({160, 760, 792, 7339, 7523, 7528, 100000003} <= available)
        self.assertTrue(set(range(7280, 7285)) | set(range(7385, 7390)) <= available)
        self.assertEqual(available.intersection(range(100000017, 100000046)),
                         set(range(100000017, 100000046)) - {100000033})
        peer = self.seed([])
        batches, batch, draws = [], [], 0
        for entry in rows:
            size = int(entry['抽取次数']) if entry['状态'] == '开放' else 1
            if draws + size > 24:
                batches.append(batch)
                batch, draws = [], 0
            batch.append(entry)
            draws += size
        for batch in batches+[batch]:
            with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
                db.execute('DELETE FROM character_items')
                db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                               'SELECT character_id,0,?,?,1 FROM characters',
                               [(slot, int(e['编号'])) for slot, e in enumerate(batch, 41)])
            test_town_presence.TownPresence.select(self, peer, 0)
            for slot, entry in enumerate(batch, 41):
                source = entry['编号']
                peer.send(170, struct.pack('<H', slot))
                kind, code, body = peer.receive()
                self.assertEqual((kind, code), (1, 170), source)
                if entry['状态'] == '禁用':
                    self.assertEqual(body, b'\0\x11', source)
                    continue
                groups = parse_groups(archive.read(entry['路径']))['groups']
                options = []
                for group in groups:
                    choices, prev = set(), 0
                    for c in group['choices']:
                        if c['cumulative'] > prev:
                            choices.add((c['item'], c['count']))
                        prev = c['cumulative']
                    options.extend([choices] * group['draws'])
                self.assertEqual(body[:9], struct.pack('<BHIH', 1, slot, 0, len(options)), source)
                rewards = list(struct.iter_unpack('<II', body[9:]))
                for reward, allowed in zip(rewards, options, strict=True):
                    self.assertIn(reward, allowed, source)
                if any((110, 1) in choices for choices in options):
                    self.assertEqual(peer.receive(), (0, 66, struct.pack('<HH', 7, 40)), source)
                    kind, code, body = peer.receive()
                    self.assertEqual((kind, code, body[:3]), (0, 14, struct.pack('<BH', 1, 4)), source)
                coupons = sum(qty for item, qty in rewards if item in (137, 193))
                service_notices = []
                while True:
                    kind, code, body = peer.receive()
                    if (kind, code) == (0, 66):
                        subtype, service, seconds = struct.unpack('<HBI', body)
                        self.assertEqual(subtype, 2)
                        self.assertIn(service, (22, 27, 29, 33))
                        self.assertGreater(seconds, 0)
                        if service == 29:
                            service_notices.append(seconds)
                        continue
                    self.assertEqual((kind, code), (0, 14), source)
                    if body[0] == 0:
                        break
                # 760 中的优惠券是固定奖，其他随机礼包按实际抽出的道具核查通知。
                self.assertEqual(bool(service_notices), bool(coupons), source)
                if source == '760':
                    self.assertEqual((coupons, service_notices), (1, [30*86400]))
            peer.send(7)
            self.assertEqual(peer.receive(), (1, 7, b'\1\0'))

    def test_open(self):
        """兑换资料不二次扣料，第二次合入已有奖励堆。错误类型、未支持的任一奖励均整包拒绝。"""
        p = self.enter([(41, 100000000, 2), (42, 100000033, 1), (43, 160, 1), (44, 8, 1),
                        (45, 74, 1), (46, 63, 1), (47, 8050, 1), (48, 10014791, 1)])
        for body in [b'', b'\1', b')\0'+bytes(15), b')\0'+bytes(13)+b'\1',
                     *(struct.pack('<H', i) for i in range(42, 50) if i != 43)]:
            p.send(170, body)
            self.assertEqual(p.receive(), (1, 170, b'\0\x11'))
        for left in [1, 0]:
            p.send(170, struct.pack('<H', 41)+bytes(14*left))
            self.assertEqual(p.receive(), (1, 170, struct.pack('<BHIHII', 1, 41, left, 1, 15, 1)))
            kind, code, body = p.receive()
            self.assertEqual((kind, code), (0, 14))
            self.assertIn(struct.pack('<HII', 49, 15, 2-left), body)
        with closing(mysql_database.Session(self.path)) as db:
            self.assertEqual(db.execute('SELECT slot FROM character_items WHERE item_id=100000000').fetchall(), [])
            self.assertEqual(db.execute('SELECT count(*) FROM character_items WHERE slot between 42 and 48').fetchone(), (7,))
        # 随机扭蛋只发一枚蛋。未孵化时没有 UID，来源物品的扣除通知最后到达。
        p.send(170, struct.pack('<H', 43))
        kind, code, body = p.receive()
        self.assertEqual((kind, code), (1, 170))
        ok, slot, left, groups, egg, qty = struct.unpack('<BHIHII', body)
        self.assertEqual((ok, slot, left, groups, qty), (1, 43, 0, 1, 1))
        self.assertIn(egg, [63006, 63007, 63013, 63014, 63015, 63016, 63017, 63018, 63022, 63024, 63028, 63031])
        for space in (7, 0):
            kind, code, body = p.receive()
            self.assertEqual((kind, code, body[0]), (0, 14, space))
        with closing(mysql_database.Session(self.path)) as db:
            self.assertEqual(db.execute('SELECT slot,item_id,additional,creature_uid FROM character_items '
                                        'WHERE space=7').fetchall(), [(0, egg, 1, 0)])

    def test_avatar_periods(self):
        """限时装扮、未写使用期限的 51546 和唯一属性的 [etc] 组都进入装扮栏。"""
        peer = self.enter([(41, 7280, 1), (42, 7388, 1), (43, 100000023, 1)])
        for slot, days, count in [(41, 15, 2), (42, 30, 2), (43, 30, 8)]:
            peer.send(170, struct.pack('<H', slot))
            kind, op, body = peer.receive()
            self.assertEqual((kind, op, body[0]), (1, 170, 1))
            # 7280 另发十枚复活币和五十件雷米，均不占装扮栏。
            awards = [i for i, _ in struct.iter_unpack('<II', body[9:]) if i not in (1, 8)]
            self.assertEqual(len(awards), count)
            if slot == 42:
                self.assertIn(51546, awards)
            kind, op, body = peer.receive()
            self.assertEqual((kind, op, struct.unpack_from('<BH', body)), (0, 14, (1, count)))
            self.assertEqual(peer.receive()[:2], (0, 14))
            with closing(mysql_database.Session(self.path)) as db:
                items = db.execute('SELECT item_id,expires_at-acquired_at,durability,avatar_sockets '
                                   'FROM character_items WHERE space=1 ORDER BY slot DESC LIMIT ?', (count,)).fetchall()
            self.assertCountEqual([row[0] for row in items], awards)
            for _, duration, option, sockets in items:
                self.assertIn(duration, range(days*86400-2, days*86400+1))
                self.assertEqual((option, sockets), (0, bytes(30)))

    def test_avatar_full(self):
        """只剩一格时第二件装扮入库失败，回滚前一件和来源礼包。"""
        peer = self.seed([(0, 41, 7388, 1, 0, b'', 0)] +
                         [(1, slot, 39000, 1, 1, bytes(30), 0) for slot in range(104)])
        test_town_presence.TownPresence.select(self, peer, 0)
        peer.send(170, struct.pack('<H', 41))
        self.assertEqual(peer.receive(), (1, 170, b'\0\4'))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT item_id,count(*) FROM character_items '
                                        'GROUP BY item_id ORDER BY item_id').fetchall(), [(7388, 1), (39000, 104)])

    def test_multi(self):
        """完整七组按脚本顺序显示，尾件释放的槽与快捷栏现有堆叠同时使用。"""
        p = self.enter([(41, 7268, 1), (3, 15, 1)])
        p.send(170, b')\0')
        rewards = [(7256, 1), (7257, 1), (7258, 1), (7259, 1), (7260, 3), (15, 2), (36, 2)]
        self.assertEqual(p.receive(), (1, 170, struct.pack('<BHIH', 1, 41, 0, 7) +
                                      b''.join(struct.pack('<II', *r) for r in rewards)))
        kind, opcode, body = p.receive()
        self.assertEqual((kind, opcode, struct.unpack_from('<BH', body)), (0, 14, (0, 7)))
        self.assertIn(struct.pack('<HII', 41, 7256, 1), body)
        self.assertIn(struct.pack('<HII', 3, 15, 3), body)

    def test_full(self):
        """只有一个空位时后续组无法入库，先前写入及扣除必须全部回滚。"""
        p = self.enter([(41, 7268, 1)] + [(i, 15, 1) for i in range(42, 73)])
        p.send(170, b')\0')
        self.assertEqual(p.receive(), (1, 170, b'\0\4'))
        with closing(mysql_database.Session(self.path)) as db:
            self.assertEqual(db.execute('SELECT item_id,additional FROM character_items WHERE slot=41').fetchone(), (7268, 1))
            self.assertEqual(db.execute('SELECT count(*) FROM character_items WHERE item_id=15').fetchone(), (31,))

    def test_weight(self):
        """单堆超过六千克仍按全重计算，绕过客户端直接请求也应拒绝。"""
        p = self.enter([(41, 761, 1), (73, 3017, 10000)])
        p.send(170, b')\0')
        self.assertEqual(p.receive(), (1, 170, b'\0\x11'))

    def test_equipment_and_pet_bag(self):
        """称号进入装备栏，宠物消耗品进入空间七，来源槽只发送一次最终值。"""
        p = self.enter([(41, 100000002, 1), (42, 7499, 1), (43, 7493, 1)])
        p.send(170, struct.pack('<H', 41))
        kind, code, body = p.receive()
        ok, slot, left, size, title, count = struct.unpack('<BHIHII', body)
        self.assertEqual((kind, code, ok, slot, left, size, count), (1, 170, 1, 41, 0, 1, 1))
        self.assertIn(struct.pack('<HI', 9, title), p.receive()[2])
        p.send(170, struct.pack('<H', 42))
        self.assertEqual(p.receive(), (1, 170, struct.pack('<BHIHIIII', 1, 42, 0, 2, 24, 200, 25, 2)))
        for space in (7, 0):
            kind, code, body = p.receive()
            self.assertEqual((kind, code, body[0]), (0, 14, space))
        p.send(170, struct.pack('<H', 43))
        kind, code, body = p.receive()
        self.assertEqual((kind, code, body[:9], len(body)), (1, 170, struct.pack('<BHIH', 1, 43, 0, 3), 33))
        self.assertEqual(p.receive()[:2], (0, 14))
        with closing(mysql_database.Session(self.path)) as db:
            self.assertEqual(db.execute('SELECT item_id,additional FROM character_items WHERE space=7 ORDER BY slot').fetchall(),
                             [(24, 200), (25, 2)])
            item, seed = db.execute('SELECT item_id,additional FROM character_items WHERE space=0 AND slot=9').fetchone()
            self.assertEqual(item, title)
            self.assertTrue(0 <= seed <= 0x7fffffff)

    def test_coins(self):
        """复活币发到余额，不生成普通复活币物品。"""
        p = self.enter([(41, 761, 1)])
        with closing(mysql_database.Session(self.path)) as db:
            before, = db.execute('SELECT revival_coins FROM character_progress').fetchone()
            p.send(170, b')\0')
            self.assertEqual(p.receive(), (1, 170, struct.pack('<BHIHIIII', 1, 41, 0, 2, 1, 30, 8, 150)))
            self.assertIn(struct.pack('<HII', 1, 1, before+30), p.receive()[2])
            self.assertEqual(db.execute('SELECT revival_coins FROM character_progress').fetchone(), (before+30,))
            self.assertEqual(db.execute('SELECT slot,item_id,additional FROM character_items').fetchall(), [(41, 8, 150)])

    def test_weight_boundary(self):
        """角色等级一上限 40000 克。穿戴 3100 克、材料 36900 克正好达到上限。"""
        self.seed([(3, 9, 27000, 123, 35, b'', 0), (0, 73, 3017, 3690, 0, b'', 0),
                   (0, 41, 761, 1, 0, b'', 0)]).close()
        events = OPEN+[click('inventory:page:1')]+right_click(348, 220)
        events += [pointer(400, 339), checkpoint('limit')]
        result, _ = self.ui(events, 'limit')
        point = result['checkpoints']['limit']
        self.assertIn('40.000/40.000 kg', point['ui']['help']['text'])
        self.assertEqual(point['game_ui']['data']['inventory']['spaces']['0']['41']['id'], 761)
        self.assertNotIn('trade-result:accept', point['control_names'])

    def test_belt(self):
        """腰带自重也参与求和，客户端与频道同时应用穿戴上限加成。"""
        self.seed([(3, 15, 16000, 0, 18, b'', 0), (0, 73, 3017, 4000, 0, b'', 0),
                   (0, 41, 761, 1, 0, b'', 0)]).close()
        events = OPEN+[click('inventory:page:1'), pointer(400, 339), checkpoint('belt')]
        events += right_click(348, 220)+[checkpoint('result'), click('trade-result:accept')]
        result, _ = self.ui(events, 'belt')
        points = result['checkpoints']
        self.assertIn('40.550/43.000 kg', points['belt']['ui']['help']['text'])
        self.assertIn('trade-result:accept', points['result']['control_names'])

    def test_window(self):
        """右键优先查快捷格，七行结果翻页后确认，再从快捷键开末件。"""
        self.seed([(0, 3, 7268, 2, 0, b'', 0), (0, 41, 7268, 1, 0, b'', 0),
                   (0, 9, 27000, 8192, 35, b'', 0), (0, 73, 3017, 123, 0, b'', 0),
                   (7, 189, 24, 20, 0, b'', 0), (2, 1, 3017, 100, 0, b'', 0)]).close()
        events = OPEN+[click('inventory:page:1'), pointer(400, 339), checkpoint('weight')]
        events += right_click(348, 220)+[checkpoint('result'), pointer(310, 210), dict(type='wheel', lines=-3), checkpoint('scroll'), click('trade-result:accept')]
        events += press('Digit1') + [dict(type='wait_server'), checkpoint('second'), click('trade-result:accept')]
        result, _ = self.ui(events, 'booster')
        points = result['checkpoints']
        self.assertIn('4.350/', points['weight']['ui']['help']['text'])
        for label, offset, first in [('result', 0, '红色松糕'), ('scroll', 3, '青色松糕')]:
            point = points[label]
            states = dict(zip(point['control_names'], point['ui']['states']))
            self.assertEqual(states['trade-result:scroll']['value'], offset)
            self.assertEqual(states['trade-result:name:0']['text'], first)
        self.assertEqual(states['trade-result:name:2']['text'], '装备品级调整箱 x2')
        bag = points['result']['game_ui']['data']['inventory']['spaces']['0']
        self.assertEqual(bag['3']['additional'], 1)
        self.assertEqual(bag['41']['additional'], 1)
        bag = points['second']['game_ui']['data']['inventory']['spaces']['0']
        self.assertNotIn('3', bag)
        self.assertEqual(bag['41']['id'], 7268)
        self.assertEqual(sum(i['additional'] for i in bag.values() if i['id'] == 15), 4)
