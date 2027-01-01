"""用独占 MySQL 测试库、真实频道与原版 PVF 核对宠物实例和物品消费。"""
from contextlib import closing
import csv
import re
import struct
import unittest

import mysql_database
import test_equipment
import test_dungeon_session
import test_town_presence
from reference_dungeon_exe import DungeonMachine, loading_data
from reference_pvf import Archive
from test_pvf import ROOT, decode


def pets(body):
    """独立解析 43359C 的可变长记录，禁止重复编号和尾部剩余字段。"""
    records = {}
    at = 1
    for _ in range(body[0]):
        uid, stomach, exp, level, size = struct.unpack_from('<IBIBI', body, at)
        at += 14
        name = body[at:at+size].decode('gbk')
        at += size
        assert uid and uid not in records and level and body[at] <= 1
        records[uid] = (stomach, exp, level, name, body[at])
        at += 1
    assert len(body) == at
    return records


def eggs():
    """从原档已注册 EQU 的子类型与产物字段读取全部宠物蛋。"""
    archive = Archive((ROOT/'dnf-client/Script.pvf').read_bytes())
    result = {}
    with (ROOT/'docs/pvf-script/items/files.tsv').open(encoding='utf-8') as stream:
        for row in csv.DictReader(stream, delimiter='\t'):
            if row['type'] != '[creature]' or row['family'] != 'equ' or not row['ids']:
                continue
            text = decode(archive.read(row['path']))[1]
            if re.search(r'\[sub type\]\s+1\s', text):
                result[int(row['ids'])] = int(re.search(r'\[output index\]\s+(\d+)', text)[1])
    return result


class CreatureSession(unittest.TestCase):
    """所有请求经过频道入口，数据库只用于构造初值与核对最终持久化结果。"""
    setUp, tearDown = test_equipment.EquipmentSession.setUp, test_equipment.EquipmentSession.tearDown
    start, stop = test_equipment.EquipmentSession.start, test_equipment.EquipmentSession.stop
    peer, seed = test_equipment.EquipmentSession.peer, test_equipment.EquipmentSession.seed

    create = test_dungeon_session.DungeonSession.create

    def test_hunger_revival(self):
        """空闲副本连接由频道推进饱食度，饥饿后喂食应恢复出战并消耗末件。"""
        p, loading = test_dungeon_session.DungeonSession.loading_peer(self, creature=True, creature_food=True)
        self.p = p
        uid, = pets(p.creature_list)
        p.send(40, loading)
        # 进图即开始消耗，首个整数变化可能早于 30，也可能在加载完成之后到达。
        first = p.receive()
        if first[:2] == (0, 103):
            self.assertEqual(first[2], struct.pack('<II', uid, 99))
            first = p.receive()
        self.assertEqual(first, (0, 30, b''))
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE character_creatures SET stomach=0.5 WHERE creature_uid=?', (uid,))
        while True:
            instance, stomach = struct.unpack('<II', self.recv(103))
            self.assertEqual(instance, uid)
            if not stomach:
                break
            self.assertEqual(stomach, 99)
        actor = struct.pack('<H', self.dungeon_actor)
        self.assertEqual(self.recv(100), actor)
        self.assertEqual([self.recv(2)[0], self.recv(2)[0]], [0, 1])
        p.send(47, struct.pack('<HB', 189, 7) + loading[:4])
        self.assertEqual(p.receive(), (1, 47, struct.pack('<BHB', 1, 189, 7)))
        self.assertEqual(self.recv(107), actor)
        self.assertEqual(self.recv(103), struct.pack('<II', uid, 30))
        self.assertEqual([self.recv(2)[0], self.recv(2)[0]], [0, 1])
        self.recv(185)
        self.recv(188)
        self.changed(189, 0xffffffff)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT COUNT(*) FROM character_items WHERE item_id=24').fetchone(), (0,))
            value, = db.execute('SELECT stomach FROM character_creatures WHERE creature_uid=?', (uid,)).fetchone()
            self.assertTrue(30 <= value < 30.5)

    def setup_items(self, rows):
        """按各栏实际槽号放入物品，领取角色库存校验值。"""
        self.p = self.seed([(7, slot, item, amount, 0, b'', 0) for slot, item, amount in rows])
        test_town_presence.TownPresence.select(self, self.p, 0)
        currency, _ = loading_data(self.root, '装扮甲')
        self.check = DungeonMachine().inventory(currency, [], [], 0x2345)

    def recv(self, opcode):
        """只能读取预期类型的通知。"""
        kind, op, body = self.p.receive()
        self.assertEqual((kind, op), (0, opcode))
        return body

    def changed(self, slot, item):
        """核对单格 14 更新并返回宠物 UID 或堆叠余量。"""
        body = self.recv(14)
        self.assertEqual(struct.unpack_from('<BHHI', body), (7, 1, slot, item))
        return struct.unpack_from('<I', body, 9)[0]

    def hatch(self, slot, target=None):
        """原位孵化必须先登记 UID 再下发带 UID 的 EQU。"""
        self.p.send(105, struct.pack('<BH', 7, slot))
        if target is None:
            self.assertEqual(self.p.receive(), (1, 105, b'\0\x15'))
            return
        self.assertEqual(self.p.receive(), (1, 105, b'\1'))
        records = pets(self.recv(105))
        uid = self.changed(slot, target)
        self.assertIn(uid, records)
        self.assertEqual(records[uid][0], 100)
        return uid

    def test_all_eggs(self):
        """覆盖全部蛋、重复孵化、胶囊与错误栏位，核对原槽、物品号、实例唯一性。"""
        mapping = eggs()
        self.assertEqual(len(mapping), 29)
        self.setup_items([(i, k, 1) for i, k in enumerate(mapping)] + [(139, 63005, 1)])
        self.assertIsNone(self.p.creature_list)
        self.hatch(139)
        self.hatch(140)
        expected = []
        for slot, (egg, target) in enumerate(mapping.items()):
            with self.subTest(egg=egg, target=target):
                uid = self.hatch(slot, target)
                self.hatch(slot)
                expected.append((slot, target, uid, 1, 0))
        self.assertEqual(len({row[2] for row in expected}), len(mapping))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT slot,item_id,creature_uid,additional,sealed FROM character_items '
                                        'WHERE space=7 AND slot<139 ORDER BY slot').fetchall(), expected)
            self.assertEqual(db.execute('SELECT COUNT(*) FROM character_creatures').fetchone()[0], len(mapping))

    def test_consumption(self):
        """锁定、孵化、穿戴、错误改名卡、改名、喂食和重复请求均不混淆同种实例。"""
        self.setup_items([(0, 63007, 1), (1, 63003, 1), (189, 24, 2), (190, 25, 1), (191, 26, 1)])
        path = self.root/'characters.json'
        other, = pets(self.p.creature_list)
        with closing(mysql_database.Session(path)) as db, db:
            db.execute('INSERT INTO character_item_locks SELECT character_id,7,0,0 FROM characters')
        self.hatch(0)
        with closing(mysql_database.Session(path)) as db, db:
            db.execute('DELETE FROM character_item_locks')
        uid = self.hatch(0, 63003)
        self.assertNotEqual(uid, other)
        with closing(mysql_database.Session(path)) as db, db:
            db.execute('UPDATE character_creatures SET stomach=50 WHERE creature_uid=?', (uid,))
        p = self.p
        feed = struct.pack('<HBI', 189, 7, self.check)
        p.send(47, feed)
        self.assertEqual(p.receive(), (1, 47, bytes([0, 19, 7])))
        p.send(19, struct.pack('<BHIIBHII', 7, 0, 63003, 1, 3, 19, 0, self.check))
        self.assertEqual(p.receive(), (1, 19, struct.pack('<BBHIBH', 1, 7, 0, 1, 3, 19)))
        for op in (14, 2, 2, 21):
            self.recv(op)
        name = '小布丁'.encode('gbk')
        for slot, content, error in [(191, name, 19), (190, b'a'*13, 159), (190, b'', 159),
                                     (190, '鬼剑士'.encode('gbk'), 159), (190, b'Ase xZ', 159),
                                     (190, name, None)]:
            p.send(103, struct.pack('<HBI', slot, 7, len(content)) + content)
            if error:
                self.assertEqual(p.receive(), (1, 103, bytes([0, error])))
        self.assertEqual(p.receive(), (1, 103, struct.pack('<BHB', 1, 190, 7)))
        self.assertEqual(self.recv(101), struct.pack('<HI', p.actor, len(name)) + name)
        records = pets(self.recv(105))
        self.assertEqual(records[uid], (50, 0, 1, '小布丁', 0))
        self.assertEqual(records[other], (100, 0, 1, '', 0))
        self.assertIn(name, self.recv(2))
        self.changed(190, 0xffffffff)
        p.send(47, feed)
        self.assertEqual(p.receive(), (1, 47, struct.pack('<BHB', 1, 189, 7)))
        self.assertEqual(self.recv(103), struct.pack('<II', uid, 80))
        for op in (185, 188):
            self.assertIn(struct.pack('<I', 24), self.recv(op))
        self.assertEqual(self.changed(189, 24), 1)
        p.send(47, feed)
        self.assertEqual(p.receive(), (1, 47, bytes([0, 19, 7])))
        with closing(mysql_database.Session(path)) as db:
            self.assertEqual(db.execute('SELECT slot,item_id,additional FROM character_items WHERE space=7 '
                                        'ORDER BY slot').fetchall(), [(1, 63003, 1), (189, 24, 1), (191, 26, 1)])
            self.assertEqual(db.execute('SELECT creature_uid,item_id,charge_rate FROM creature_feed_effects')
                             .fetchall(), [(uid, 24, -20)])
            self.assertEqual(db.execute('SELECT name,FLOOR(stomach) FROM character_creatures WHERE creature_uid=?',
                                        (uid,)).fetchone(), ('小布丁', 80))
        p.send(7)
        self.assertEqual(p.receive(), (1, 7, bytes([1, 0])))
        p.roster()
        p.send(4, bytes([0]))
        self.assertEqual(p.receive()[:2], (1, 4))
        p.read_player_sync()
        self.assertEqual(pets(p.creature_list), {other: (100, 0, 1, '', 0), uid: (80, 0, 1, '小布丁', 0)})
        frame = p.receive()
        if frame[:2] == (0, 185):
            frame = p.receive()
        self.assertEqual(frame[:2], (0, 188))
        count, item, left = struct.unpack('<BII', frame[2])
        self.assertEqual((count, item), (1, 24))
        self.assertTrue(0 < left <= 300)


class NativeCreature(unittest.TestCase):
    """用同一份 PE 的调用点和虚表固定证据版本，独立于频道的收发断言。"""

    def test_dispatch(self):
        """核对构造、对象标识、状态收发、饱食度及主人技能的原地址。"""
        import hashlib
        raw = (ROOT/'raw-exe/DNF.exe').read_bytes()
        self.assertEqual(hashlib.sha256(raw).hexdigest(),
                         '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a')

        def u32(va):
            """该 PE 的代码和表所在区段使用相同的文件偏移。"""
            return struct.unpack_from('<I', raw, va-0x400000)[0]

        for source, target in [(0x4d9fa9, 0x897f90), (0x4e51c8, 0x897f90),
                               (0x4da044, 0x51f090), (0x4e525b, 0x51f090),
                               (0x535797, 0x535250), (0x891723, 0x534f30),
                               (0x88b77b, 0x534f30), (0x8872c1, 0x477160),
                               (0x892475, 0x8916e0), (0x892d38, 0x892760),
                               (0x88ca93, 0x88c360), (0x88cabd, 0x88c570)]:
            with self.subTest(va=hex(source)):
                self.assertEqual(raw[source-0x400000], 0xe8)
                self.assertEqual((source+5+u32(source+1)) & 0xffffffff, target)
        for op, entry in [(100, 0x4339a1), (101, 0x433c4b), (102, 0x4336e3), (103, 0x433922),
                          (105, 0x43359c), (107, 0x433b34)]:
            self.assertEqual(u32(0x438438+op*4), entry)
        for start in [0x4da03e, 0x4e5255]:
            self.assertEqual(raw[start-0x400000], 0x68)
            self.assertEqual(u32(start+1), 0x81)
        for offset, entry in [(0x238, 0x537490), (0x2a0, 0x4fc5b0), (0x2a4, 0x4fd040)]:
            self.assertEqual(u32(0xe821e4+offset), entry)
        self.assertEqual(u32(0xfd0504), 10000)
        self.assertEqual(u32(0xd2d494), 0x3eaaaaab)


if __name__ == '__main__':
    unittest.main()
