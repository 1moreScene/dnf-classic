"""角色经验书的原指令、真实频道事务和离屏输入回归。"""
from bisect import bisect_right
from contextlib import closing
import sqlite3
import struct
import unittest

import test_booster
import test_experience
import test_dungeon_session as dungeon
import test_town_presence
from reference_pvf import Archive
from test_chatting import lines
from test_equipment import right_click
from test_item_hover import OPEN, click
from test_pvf import ROOT
from test_skill_info import checkpoint, press


class NativeBooks(unittest.TestCase):
    """复用隔离 PE 和独立目录读取器，不启动来源客户端。"""

    def test_command(self):
        """四个编号进入同一构造函数，实际运行 4898D0 的命令构造及两字节写入。"""
        from reference_dungeon_exe import DungeonMachine
        from unicorn.x86_const import UC_X86_REG_ECX
        m = DungeonMachine()
        # 模式查询 402180 从独立内存读值，资格跳表和城镇分派仍执行原指令。
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.write_i(0x108bdd8, m.owner)
        for item in range(1034, 1038):
            index = m.cpu.mem_read(0x596d3c + item - 0x3fa, 1)[0]
            self.assertEqual(m.read_i(0x596d2c + 4 * index), 0x596bc7)
            m.write_i(m.vector + 0x10, item)
            m.write_i(m.vector + 0xf4, 11)
            m.cpu.reg_write(UC_X86_REG_ECX, m.vector)
            self.assertEqual(m.integer(0x47d840), 2)
            for mode, end in [(1, 0x5aad98), (3, 0x5aad32)]:
                m.write_i(m.owner + 0x18, mode)
                m.run(0x5aad1f, end, esi=m.vector)
        self.assertEqual(m.read_i(0xd360f4 + 0xc0), 0x5aacd0)
        index = m.cpu.mem_read(0x4202b8 + 31, 1)[0]
        self.assertEqual(m.read_i(0x41fff0 + index * 4), 0x415dfd)
        for slot in (3, 8, 41, 72):
            m = DungeonMachine()
            m.parts = []
            m.write_i(m.bp + 8, slot)
            m.run(0x4898d0, 0x4898f4)
            self.assertEqual(struct.unpack_from('<H', m.parts[0], 1)[0], 32)
            self.assertEqual(b''.join(m.parts[1:]), struct.pack('<H', slot))

    def test_scripts(self):
        """从两份注册表读取四个模板并逐字节比较，音效和类别取脚本声明。"""
        from consumable_research import declarations, load_sources, registry
        source = Archive.open(load_sources()['client']/'Script.pvf')
        project = Archive.open(ROOT/'dnf-client/Script.pvf')
        for archive in (source, project):
            paths = {r['id']: r['path'] for r in registry(archive, 'stackable/stackable.lst')}
            for index in range(1, 5):
                path = paths[1033 + index]
                self.assertEqual(path, f'stackable/book_exp{index}.stk')
                raw = archive.read(path)
                self.assertEqual(raw, source.read(path))
                fields = declarations(raw)
                self.assertEqual(fields['[stackable type]'], ['[etc]', '1'])
                self.assertEqual(fields['[use wav]'], ['EXPERIENCE_UP_ITEM'])

    def test_sound(self):
        """核对本次单条增量包与 Citris-60 声音原文。"""
        from version_manifest import load_sources
        from reference_npk import filename_key, read_index
        key = filename_key(ROOT/'raw-exe/DNF.exe')
        samples = []
        for root, name in [(load_sources()['client'], 'sounds_ui.npk'),
                           (ROOT/'dnf-client', 'experience_book_sounds_ui.npk')]:
            path = root/'SoundPacks'/name
            with path.open('rb') as stream:
                entries = read_index(stream, path.stat().st_size, key)
                if samples:
                    self.assertEqual(len(entries), 1)
                entry, = [e for e in entries if e['path'] == 'sounds/ui/experience_up_item.wav']
                stream.seek(entry['offset'])
                samples.append(stream.read(entry['bytes']))
        self.assertEqual(samples[0], samples[1])


class Books(unittest.TestCase):
    """每项只在临时角色库中准备指定槽位。"""
    setUp = test_booster.BoosterSession.setUp
    start = test_booster.BoosterSession.start
    stop = test_booster.BoosterSession.stop
    tearDown = test_booster.BoosterSession.tearDown
    peer = test_booster.BoosterSession.peer
    ui = test_booster.BoosterSession.ui
    seed = test_booster.BoosterSession.seed
    enter = test_booster.BoosterSession.enter
    progress = test_experience.Experience.progress

    @classmethod
    def setUpClass(cls):
        """每组测试只解包一次经验表，保留项目指定的 SP 配置。"""
        raw = Archive.open(ROOT/'dnf-client/Script.pvf').read('character/exptable.tbl')
        cls.thresholds = list(map(int, raw.split()))[:59]
        rows = (ROOT/'config/sp_table.etc').read_text('utf8').splitlines()
        cls.points = dict(tuple(map(int, line.split())) for line in rows if line[:1].isdigit())

    def use(self, p, slot, gained, total, padding=0):
        """按原表独立计算等级和 SP，核对命令 32、通知 37、两种身份资料和任务清单。"""
        level = 1 + bisect_right(self.thresholds, total)
        points = sum(self.points[i] for i in range(2, level + 1))
        p.send(32, struct.pack('<H', slot) + bytes(padding))
        self.assertEqual(p.receive(), (1, 32, struct.pack('<BHBIH', 1, slot, 1, gained, 0)))
        self.progress(p, level, total, points, True)
        kind, op, body = p.receive()
        self.assertEqual((kind, op, body[0]), (0, 21, level))
        self.assertEqual(len(body), 3 + 2 * struct.unpack_from('<H', body, 1)[0])

    def test_four_books(self):
        """只消费首堆，逐次核对四档及跨级结果，重登后继续使用。"""
        p = self.enter([(3, 1034, 1), (41, 1034, 2), (42, 1035, 1), (43, 1036, 1), (72, 1037, 1)])
        self.use(p, 3, 100, 100, 14)
        self.use(p, 41, 100, 200)
        self.use(p, 42, 1000, 1200)
        self.use(p, 43, 10000, 11200)
        self.use(p, 72, 100000, 111200)
        with closing(sqlite3.connect(self.path)) as db:
            self.assertEqual(db.execute('SELECT slot,item_id,additional FROM character_items').fetchall(), [(41, 1034, 1)])
        p.send(7)
        self.assertEqual(p.receive(), (1, 7, b'\1\0'))
        p.roster()
        test_town_presence.TownPresence.select(self, p, 0)
        self.use(p, 41, 100, 111300)

    def test_denied(self):
        """空槽、第二堆、其他类型、伪造参数及数据库余量失配均不能增加经验。"""
        p = self.enter([(3, 1034, 2), (41, 1034, 1), (42, 1031, 1), (43, 1121, 1), (44, 1200, 1)])
        for body in [b'', b'\3\0'+bytes(15), b'\3\0\1', b'\3\0'+bytes(13)+b'\1',
                     *(struct.pack('<H', i) for i in (0, 40, 41, 42, 43, 44, 45, 65535))]:
            p.send(32, body)
            self.assertEqual(p.receive(), (1, 32, b'\0\x13'))
        with closing(sqlite3.connect(self.path)) as db, db:
            db.execute('UPDATE character_items SET additional=1 WHERE slot=3')
        p.send(32, b'\3\0')
        self.assertEqual(p.receive(), (1, 32, b'\0\x13'))
        with closing(sqlite3.connect(self.path)) as db:
            self.assertEqual(db.execute('SELECT experience,skill_points FROM character_progress').fetchone(), (0, 0))
            self.assertEqual(db.execute('SELECT count(*) FROM character_items').fetchone(), (5,))

    def test_rollback(self):
        """SP 溢出时回滚已扣的最后一本，同一连接修复余额后可继续升级。"""
        p = self.enter([(41, 1035, 1)])
        with closing(sqlite3.connect(self.path)) as db:
            with db:
                db.execute('UPDATE character_progress SET skill_points=65535')
            p.send(32, struct.pack('<H', 41))
            self.assertEqual(p.receive(), (1, 32, b'\0\x13'))
            self.assertEqual(db.execute('SELECT level,experience,skill_points,additional FROM characters '
                                        'JOIN character_progress USING(character_id) '
                                        'JOIN character_items USING(character_id)').fetchone(), (1, 0, 65535, 1))
            with db:
                db.execute('UPDATE character_progress SET skill_points=0')
            self.use(p, 41, 1000, 1000)

    def test_cap(self):
        """封顶时回报实际增量，已满级仍按参考服消耗一本，不重复发放 SP。"""
        p = self.enter([(8, 1037, 2)])
        p.send(7)
        self.assertEqual(p.receive(), (1, 7, b'\1\0'))
        with closing(sqlite3.connect(self.path)) as db, db:
            self.assertEqual(db.execute('UPDATE character_progress SET experience=211790100').rowcount, 1)
        p.roster()
        test_town_presence.TownPresence.select(self, p, 0)
        self.use(p, 8, 1, 211790101)
        self.use(p, 8, 0, 211790101)
        p.send(32, b'\x08\0')
        self.assertEqual(p.receive(), (1, 32, b'\0\x13'))

    def test_dungeon(self):
        """加载中和首房就绪后直接提交命令都被拒绝，背包与角色经验保持不变。"""
        p, loading = dungeon.DungeonSession.loading_peer(self, materials=[(3, 1034, 2)])
        for ready in (False, True):
            if ready:
                p.send(40, loading)
                self.assertEqual(p.receive(), (0, 30, b''))
            p.send(32, struct.pack('<H', 3))
            self.assertEqual(p.receive(), (1, 32, bytes([0, 19])))
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            self.assertEqual(db.execute('SELECT experience,additional FROM character_progress '
                                        'JOIN character_items USING(character_id)').fetchone(), (0, 2))

    def test_entry(self):
        """同一客户端使用后进图，核对加载快照、地下城快捷键拒绝提示及音效。"""
        self.seed([(0, 3, 1034, 2, 0, b'', 0)]).close()
        events = dungeon.gate_events()
        use = press('Digit1') + [dict(type='wait_server')]
        events[3:3] = use
        events += [click('worldmap-dungeon-0'), dict(type='wait_server'),
                   dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                   dict(type='tick', milliseconds=2400), dict(type='tick', milliseconds=16),
                   dict(type='wait_server'), dict(type='tick', milliseconds=16)]
        report, _ = self.ui(events + use, 'entry')
        self.assertEqual(report['flow']['page'], 'dungeon')
        data = report['game_ui']['data']
        self.assertEqual(data['inventory']['spaces']['0']['3']['additional'], 1)
        self.assertEqual(data['progress']['experience'], 100)
        self.assertIn('只能在城镇内使用', lines(report))
        tags = [c['Play']['tag'] for c in report['audio']['commands'] if 'Play' in c]
        self.assertEqual(tags.count('EXPERIENCE_UP_ITEM'), 1)
        self.assertEqual(tags.count('RECIPE_NOTICE'), 1)

    def test_inputs(self):
        """背包右键优先扣快捷格，键盘清掉末件，检查使用音和单次经验提示。"""
        self.seed([(0, 3, 1035, 2, 0, b'', 0), (0, 41, 1035, 1, 0, b'', 0)]).close()
        events = OPEN + [click('inventory:page:1')] + right_click(348, 220) + [checkpoint('first')]
        events += press('Digit1') + [dict(type='wait_server'), checkpoint('last')]
        result, _ = self.ui(events, 'books')
        for label, total in [('first', 1000), ('last', 2000)]:
            data = result['checkpoints'][label]['game_ui']['data']
            bag = data['inventory']['spaces']['0']
            self.assertEqual(bag['41']['additional'], 1)
            self.assertEqual(bag.get('3', {}).get('additional', 0), int(label == 'first'))
            self.assertEqual(data['progress']['experience'], total)
            self.assertEqual(data['progress']['skill_points'], 30)
        tags = [c['Play']['tag'] for c in result['audio']['commands'] if 'Play' in c]
        self.assertEqual(tags.count('EXPERIENCE_UP_ITEM'), 2)
        self.assertEqual(tags.count('SP_GET'), 1)
        self.assertEqual([x.strip() for x in lines(result) if '经验值' in x], ['获得1000点经验值'] * 2)
