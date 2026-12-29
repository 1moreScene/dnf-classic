"""用固定 EXE、真实 PVF、临时数据库和离屏客户端验证个人附魔及孔位触发。"""
from contextlib import closing
import mysql_database
import struct
import subprocess
import sys
import unittest
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EAX, UC_X86_REG_EBP
import test_equipment as equipment
import test_system_messages as system
from test_pvf import ROOT
from test_skill_quickslot import ENTER, pointer
from test_skill_info import checkpoint
from test_item_hover import click
from reference_dungeon_exe import DungeonMachine


class EnchantSources(unittest.TestCase):
    """原指令与 Rust 运行时分别核对版本、来源和数值。"""

    def test_enchant_color(self):
        """从已查到的卡片能力开始，执行原装备详情传参和公共属性颜色选择。"""
        m = DungeonMachine()
        m.cpu.reg_write(UC_X86_REG_EAX, m.vector)
        m.run(0x9CA22E, 0x9C3EE6)
        frame = m.cpu.reg_read(UC_X86_REG_EBP)
        self.assertEqual(m.read_i(frame + 0xC), m.vector)
        self.assertEqual(m.read_i(frame + 0x1C), 0x17)
        for offset in (0x10, -0x24):
            self.assertEqual(bytes(m.cpu.mem_read(frame + offset, 4)), bytes.fromhex('68 ed a1 ff'))

    def test_archive(self):
        """独立重放脚本扫描、范围指纹及 179 跳表。"""
        subprocess.run([sys.executable, '-X', 'utf8', '-B', 'tools/enchant_evidence.py', '--check'],
                       cwd=ROOT, check=True)

    def test_request(self):
        """原 A356F0 经 B3CB00 写出实际个人装备位置，不运行外部网络。"""
        m = DungeonMachine()
        m.parts = []
        m.cpu.mem_write(m.bp - 0x2000, struct.pack('<6I', 0, 0, 2600157, 1, 0, 9))
        m.run(0xA356F0, 0xA3578F)
        self.assertEqual(struct.unpack_from('<H', m.parts[0], 1)[0], 179)
        self.assertEqual(b''.join(m.parts[1:]), struct.pack('<BIBBH', 0, 2600157, 1, 0, 9))

    def test_rate(self):
        """执行 56F3B0 的经验上界和 A394B0 的有符号等级差查表。"""
        m = DungeonMachine()
        for start, end, offset, stride, keys, cases in [
            (0x56F3B0, 0x56F3F8, 4, 12, [224, 449, 674], [(0, 1), (224, 1), (225, 2), (674, 3), (675, 3)]),
            (0xA394B0, 0xA394EE, 0x58, 16, [-2, -1, 0, 1, 2], [(-6, 0), (-1, 1), (0, 2), (2, 4), (5, 4)])]:
            m.write_i(m.owner + offset, m.vector)
            m.write_i(m.owner + offset + 4, m.vector + stride * len(keys))
            for i, value in enumerate(keys):
                m.write_i(m.vector + stride * i, value)
            for arg, index in cases:
                m.cpu.reg_write(UC_X86_REG_ECX, m.owner)
                m.write_i(m.bp - 0x2000 + 4, arg)
                stop = 0x56F3F0 if stride == 12 and arg <= keys[-1] else end
                m.run(start, stop)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX), index if stride == 12 else m.vector + stride * index)

    def test_runtime(self):
        """调用真实装备目录、攻击副本、角色资源及对端处理，禁止空筛选通过。"""
        result = subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game',
                                 '--lib', 'equipment_enchant'], cwd=ROOT, capture_output=True,
                                encoding='utf8', errors='replace')
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        for name in ('cards', 'jewels'):
            self.assertIn('::equipment_enchant_' + name + ' ... ok', result.stdout)


class EnchantSession(unittest.TestCase):
    """真实回环连接；测试库指定职业和经验，不改用户的账号、数据库或快捷键。"""
    setUp = equipment.EquipmentSession.setUp
    start = equipment.EquipmentSession.start
    stop = equipment.EquipmentSession.stop
    tearDown = equipment.EquipmentSession.tearDown
    peer = equipment.EquipmentSession.peer
    ui = equipment.EquipmentSession.ui
    seed = equipment.EquipmentSession.seed

    def setup_items(self, enough=True, job=True):
        """2600157 的材料按真实 STK 分栏，两份催化剂堆合计五个。"""
        self.seed([(0, 9, 27000, 123, 25, b'', 0), (0, 41, 2600157, 2, 0, b'', 0),
                   (0, 73, 3166, 10 if enough else 9, 0, b'', 0), (0, 137, 3639, 1, 0, b'', 0),
                   (0, 138, 3227, 2, 0, b'', 0), (0, 139, 3227, 4, 0, b'', 0)]).close()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            if job:
                db.execute('INSERT INTO character_expert_jobs SELECT character_id,1,225 FROM characters')
                db.execute('INSERT INTO character_skills SELECT character_id,191,1 FROM characters')
            db.execute('UPDATE character_items SET enchant=3600 WHERE slot=9')

    def bag(self):
        """通过独立连接复核实际提交的全部物品。"""
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            return db.execute('SELECT slot,item_id,additional,enchant FROM character_items ORDER BY slot').fetchall()

    def enter(self, expert=True):
        """严格消费个人副职业的配方列表，普通玩家仍沿用原选择通知。"""
        from test_town_presence import TownPresence
        peer = self.peer()
        peer.roster()
        receive = peer.receive
        seen = []

        def consume():
            """保留原选角夹具的顺序检查，单独核对新增的 219。"""
            message = receive()
            if message[:2] == (0, 219):
                seen.append(message[2])
                message = receive()
            return message

        peer.receive = consume
        TownPresence.select(self, peer, 0)
        peer.receive = receive
        self.assertEqual(seen, [bytes([0, 1, 0])] if expert else [])
        return peer

    def learn_body(self):
        """按 936050 独立折叠本例主背包，金币等货币均为零，使用掩码零。"""
        total = 0
        for slot, item, quantity, _ in self.bag():
            value = slot * (item + (1 + 25 if slot == 9 else quantity))
            total += (value >> 16) + (value & 65535)
        return struct.pack('<HBI', 41, 0, total)

    def test_rejections(self):
        """直接发包检查越权、错空间、多目标及未学习时拒绝，不消费卷轴。"""
        self.setup_items(job=False)
        peer = self.enter(False)
        before = self.bag()
        peer.send(47, self.learn_body())
        self.assertEqual(peer.receive(), (1, 47, bytes([0, 17, 0])))
        for count, space, slot in [(1, 0, 9), (1, 3, 9), (2, 0, 9), (1, 0, 41)]:
            peer.send(179, struct.pack('<BIBBH', 0, 2600157, count, space, slot))
            self.assertEqual(peer.receive(), (1, 179, bytes([0, 17])))
        self.assertEqual(self.bag(), before)

    def test_rollback(self):
        """技能已学习时，最后一份材料的库存冲突回滚前面所有写入，包括熟练度。"""
        self.setup_items()
        peer = self.enter()
        body = struct.pack('<BIBBH', 0, 2600157, 1, 0, 9)
        peer.send(179, body)
        self.assertEqual(peer.receive(), (1, 179, bytes([0, 17])))
        peer.send(47, self.learn_body())
        self.assertEqual(peer.receive(), (1, 47, struct.pack('<BHB', 1, 41, 0)))
        self.assertEqual(peer.receive(), (0, 219, struct.pack('<BBBI', 0, 1, 1, 2600157)))
        self.assertEqual(peer.receive()[:2], (0, 14))
        peer.send(47, self.learn_body())
        self.assertEqual(peer.receive(), (1, 47, bytes([0, 17, 0])))
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE character_items SET additional=9 WHERE slot=73')
        before = self.bag()
        peer.send(179, body)
        self.assertEqual(peer.receive(), (1, 179, bytes([0, 17])))
        self.assertEqual(self.bag(), before)
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            self.assertEqual(db.execute('SELECT experience FROM character_expert_jobs').fetchone(), (225,))

    def test_personal(self):
        """学习、重复学习、覆盖取消、确认、跨堆叠、穿脱及重新登录。"""
        self.setup_items()
        right = equipment.right_click(348, 220)
        opened = ENTER + [dict(type='key', key='I')]
        learn = [click('inventory:page:1')] + right
        choose = [click('inventory:page:3')] + right + right
        report, _ = self.ui(opened + learn + learn + choose + [checkpoint('before'), click('enchant:cancel')]
                            + choose + [click('enchant:accept'), dict(type='wait_server'), checkpoint('after')]
                            + right + [checkpoint('worn')], 'enchant')
        data = report['checkpoints']
        self.assertEqual(data['before']['game_ui']['data']['inventory']['spaces']['0']['9']['enchant'], 3600)
        self.assertEqual(data['after']['game_ui']['data']['inventory']['spaces']['0']['9']['enchant'], 3639)
        self.assertEqual(self.bag(), [(9, 27000, 123, 3639), (41, 2600157, 1, 0), (139, 3227, 1, 0)])
        again, _ = self.ui(opened + [checkpoint('again')], 'relogin')
        saved = again['checkpoints']['again']['game_ui']['data']
        self.assertEqual(saved['expert_recipes'], [2600157])
        self.assertIn(saved['current']['expert_experience'], (227, 228))
        self.assertEqual(saved['current']['expert_job'], 1)
        self.assertEqual(next(i for i in saved['details'][0]['equipment'] if i['slot'] == 9)['enchant'], 3639)

    def test_missing_material(self):
        """材料不足不出现可提交的确认，也不改变原卡片。"""
        self.setup_items(enough=False)
        right = equipment.right_click(348, 220)
        report, _ = self.ui(ENTER + [dict(type='key', key='I'), click('inventory:page:1')] + right
                            + [click('inventory:page:3')] + right + right + [checkpoint('short')], 'short')
        self.assertNotIn('enchant:accept', report['checkpoints']['short']['control_names'])
        self.assertEqual(self.bag()[0], (9, 27000, 123, 3600))
        self.assertEqual(len(self.bag()), 6)

    def test_enchant_tooltip(self):
        """同名武器分别检查背包、穿戴、无附魔及独立卡片，避免改到共用颜色。"""
        self.seed([(0, 9, 27000, 123, 25, b'', 0), (0, 10, 27000, 123, 25, b'', 0),
                   (3, 9, 27000, 123, 25, b'', 0), (0, 137, 3639, 1, 0, b'', 0)]).close()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE character_items SET enchant=CASE space WHEN 0 THEN 3639 ELSE 3600 END WHERE slot=9')
        report, _ = self.ui(ENTER + [dict(type='key', key='I'),
            pointer(334, 206), checkpoint('bag'), pointer(364, 206), checkpoint('plain'),
            pointer(509, 118), checkpoint('worn'), click('inventory:page:3'),
            pointer(334, 206), checkpoint('card')], 'enchant-color')
        entries = {k: v['ui']['item_info']['entries'] for k, v in report['checkpoints'].items()}
        tinted = {k: [r['text'] for r in rows if r['color'] == 0xffa1ed68] for k, rows in entries.items()}
        self.assertEqual(tinted['bag'], ['力量 +5'])
        self.assertEqual(tinted['plain'], [])
        self.assertEqual(tinted['card'], [])
        self.assertEqual(tinted['worn'], ['光属性攻击'])


class EnchantConsole(unittest.TestCase):
    """用独立控制台会话核对六职业共用的副职业技能准入。"""
    setUp = system.SystemMessages.setUp
    start = system.SystemMessages.start
    stop = system.SystemMessages.stop
    tearDown = system.SystemMessages.tearDown
    peer = system.SystemMessages.peer
    console = system.SystemMessages.console
    enter = EnchantSession.enter

    def test_grant(self):
        """低等级和重复授予均拒绝，入场后收到 EXJ 技能和副职业资料。"""
        peer = self.peer()
        peer.roster()
        peer.create('附魔甲')
        peer.close()
        self.console('enchanter 附魔甲', '60')
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60')
        print('enchanter 附魔甲', file=self.process.stdin, flush=True)
        self.assertEqual(self.responses.get(timeout=10), 'enchanter=附魔甲')
        self.console('enchanter 附魔甲', '已有副职业')
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            self.assertEqual(db.execute('SELECT job,experience FROM character_expert_jobs').fetchall(), [(1, 0)])
            self.assertEqual(db.execute('SELECT level FROM character_skills WHERE skill_id=191').fetchall(), [(1,)])
        self.enter()
        self.console('enchanter 附魔甲', '角色在线')


if __name__ == '__main__':
    unittest.main()
