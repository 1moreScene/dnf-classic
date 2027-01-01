"""复核 Citris-60 的宠物权限书入口、试用标记和真实频道中的实例转换。"""
from contextlib import closing
from hashlib import sha256
import struct
import time
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EIP, UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_npk import filename_key, read_index, parse_img, decode_pixels
import mysql_database
import test_creature
import test_town_presence
from test_tower_item_exe import TowerIcon


class NativeAuthorization(unittest.TestCase):
    """以本地 60 的虚表与命令写入为准，区分 25 改名卡和 26 权限书。"""

    def test_trial_icon(self):
        """执行原宠物 EQU 虚方法 +B4，确认同一 UID 只在试用时叠加 DemoIcon 第 0 帧。"""
        native = OriginalGameWindows()
        cpu = native.cpu
        vtable, pet, record = 0x2020000, 0x2030000, 0x2040000
        native.write(pet, vtable)
        native.write(vtable + 0x10C, 0x2050000)
        native.write(0x10DD10C, 1)
        native.write(0x10DD108, 0x1234)
        for address, stub in ((0x2050000, 'b801000000 c3'), (0x402180, '8bc1 c3'),
                              (0x530FD0, 'b800000402 c3'), (0xBCBAF0, 'c20c00')):
            cpu.mem_write(address, bytes.fromhex(stub))
        calls = []

        def draw(emulator, address, size, user):
            """截取绘制坐标以及原图引用。"""
            stack = emulator.reg_read(UC_X86_REG_ESP)
            calls.append(tuple(native.read(stack + n) for n in (4, 8, 12)))

        cpu.hook_add(UC_HOOK_CODE, draw, begin=0xBCBAF0, end=0xBCBAF0)
        entry = native.read(0xD383FC + 0xB4)
        self.assertEqual(entry, 0x58D950)
        for flag in (0, 1, 0):
            native.write(record + 0x20, flag)
            native.call(entry, pet, 77, 88)
        self.assertEqual(calls, [(77, 88, 0x1234)])
        path = ROOT/'dnf-client/ImagePacks2/creature_demo.npk'
        with path.open('rb') as stream:
            icon, = read_index(stream, path.stat().st_size, filename_key(ROOT/'raw-exe/DNF.exe'))
            stream.seek(icon['offset'])
            data = stream.read(icon['bytes'])
        self.assertEqual(icon['path'], 'sprite/interface/demoicon.img')
        self.assertEqual(sha256(data).hexdigest(), 'cc77bf8bc9667200f478794c4c66e279a12c7ee5b3dcba82808c920e0f68cf2e')
        decode_pixels(data, parse_img(data), 0)

    def test_stackable(self):
        """检查工厂分派、原生调用方式、实际槽号、空间 7、库存校验和两塔例外。"""
        native = TowerIcon()
        parts = native.capture_stackable()
        for index, target in ((24, 0x595769), (25, 0x5958CD), (26, 0x595813)):
            case = native.cpu.mem_read(0x596D0C + index, 1)[0]
            self.assertEqual(native.read_i(0x596CF0 + 4 * case), target)
        self.assertEqual(native.read_i(0xD20D0C + 0xC4), 0x47D840)
        case = native.cpu.mem_read(0x47D9A4 + 9, 1)[0]
        self.assertEqual(native.read_i(0x47D988 + 4 * case), 0x47D8CE)
        auth = (26, 9, 0xD20D0C)
        self.assertIsNotNone(native.icon(auth, pet=True))
        self.assertIsNone(native.use(189, space=7))
        for slot in (189, 237):
            parts.clear()
            self.assertIsNone(native.icon(auth, limit=0, pet=True, mode=1))
            self.assertEqual(native.use(slot, space=7, to_command=True), 1)
            self.assertEqual(native.cpu.reg_read(UC_X86_REG_EIP), 0xB3DB10)
            self.assertEqual(parts, [47, struct.pack('<H', slot), b'\7', struct.pack('<I', 0x12345678)])

    def test_trial_strings(self):
        """固定 105 末字节的字段偏移、说明窗的 2246 和两处购买回调的物品号及词条。"""
        native = TowerIcon()
        for address, code in ((0x4336B7, '884620'), (0x9CE84F, '8a482084c9'), (0x9CE862, '68c6080000'),
                              (0xA8F455, '837e141a'), (0xA8F57C, '837e141a'),
                              (0xA8F46E, '681b0e0000'), (0xA8F596, '681b0e0000')):
            self.assertEqual(native.cpu.mem_read(address, len(code)//2), bytes.fromhex(code))


class AuthorizationSession(unittest.TestCase):
    """试用来源尚未证实，仅在专用数据库中设置标记。物品操作经真实频道完成。"""
    setUp, tearDown = test_creature.CreatureSession.setUp, test_creature.CreatureSession.tearDown
    start, stop = test_creature.CreatureSession.start, test_creature.CreatureSession.stop
    peer, seed = test_creature.CreatureSession.peer, test_creature.CreatureSession.seed
    setup_items, recv = test_creature.CreatureSession.setup_items, test_creature.CreatureSession.recv
    changed = test_creature.CreatureSession.changed

    def back(self):
        """回选角页，保证下次选角按数据库重建 105。"""
        self.p.send(7)
        self.assertEqual(self.p.receive(), (1, 7, b'\1\0'))
        self.p.roster()

    def wear(self, slot, old):
        """穿戴或换下同编号宠物，核对穿戴和公开属性刷新。"""
        self.p.send(19, struct.pack('<BHIIBHII', 7, slot, 63000, 1, 3, 19, old, self.check))
        self.assertEqual(self.p.receive(), (1, 19, struct.pack('<BBHIBH', 1, 7, slot, 1, 3, 19)))
        for op in (14, 2, 2, 21):
            self.recv(op)

    def rejected(self, slot=189):
        """权限书不满足资格，或用错物品时，应无物品更新通知。"""
        self.p.send(47, struct.pack('<HBI', slot, 7, self.check))
        self.assertEqual(self.p.receive(), (1, 47, bytes([0, 19, 7])))

    def test_authorization(self):
        """同 EQU 的普通限时和试用实例分开校验，锁、冷却、消耗、重登均按 UID 检查。"""
        self.setup_items([(0, 63000, 1), (1, 63000, 1), (189, 26, 2), (190, 25, 1)])
        path = self.root/'characters.json'
        self.back()
        deadline = int(time.time()) + 3600
        with closing(mysql_database.Session(path)) as db, db:
            (normal,), (trial,) = db.execute(
                'SELECT creature_uid FROM character_items WHERE space=7 AND item_id=63000 ORDER BY slot'
            ).fetchall()
            db.execute('UPDATE character_creatures SET no_charge=1,name=?,experience=1 WHERE creature_uid=?',
                       ('点点', trial))
            db.execute('UPDATE character_items SET expires_at=? WHERE creature_uid=?', (deadline, normal))
        p = self.p
        test_town_presence.TownPresence.select(self, p, 0)
        expected = {normal: (100, 0, 1, '', 0), trial: (100, 1, 1, '点点', 1)}
        self.assertEqual(test_creature.pets(p.creature_list), expected)
        self.rejected()
        self.wear(0, 0)
        self.rejected()
        self.wear(1, 63000)
        self.rejected(190)
        for space, slot in ((3, 19), (7, 189)):
            with closing(mysql_database.Session(path)) as db, db:
                db.execute('INSERT INTO character_item_locks SELECT character_id,?,?,0 FROM characters',
                           (space, slot))
            self.rejected()
            with closing(mysql_database.Session(path)) as db, db:
                db.execute('DELETE FROM character_item_locks')
        # 使用请求验证通过后，若库存旧数量已不匹配，试用位和冷却必须随扣料失败一同回滚。
        with closing(mysql_database.Session(path)) as db, db:
            db.execute('UPDATE character_items SET additional=1 WHERE item_id=26')
        self.rejected()
        with closing(mysql_database.Session(path)) as db, db:
            self.assertEqual(db.execute('SELECT no_charge FROM character_creatures WHERE creature_uid=?',
                                        (trial,)).fetchone(), (1,))
            self.assertEqual(db.execute('SELECT COUNT(*) FROM character_timed_items').fetchone(), (0,))
            db.execute('UPDATE character_items SET additional=2 WHERE item_id=26')
        p.send(47, struct.pack('<HBI', 189, 7, self.check))
        self.assertEqual(p.receive(), (1, 47, struct.pack('<BHB', 1, 189, 7)))
        expected[trial] = (*expected[trial][:-1], 0)
        self.assertEqual(test_creature.pets(self.recv(105)), expected)
        count, item, seconds = struct.unpack('<BII', self.recv(185))
        self.assertEqual((count, item), (1, 26))
        self.assertTrue(0 < seconds <= 10)
        self.assertEqual(self.changed(189, 26), 1)
        self.rejected()
        with closing(mysql_database.Session(path)) as db:
            self.assertEqual(db.execute('SELECT creature_uid,expires_at FROM character_items '
                                        'WHERE item_id=63000 ORDER BY space').fetchall(),
                             [(trial, 0), (normal, deadline)])
            self.assertEqual(db.execute('SELECT additional FROM character_items WHERE item_id=26').fetchone(), (1,))
            self.assertEqual(db.execute('SELECT SUM(no_charge) FROM character_creatures').fetchone(), (0,))
        self.back()
        p.send(4, b'\0')
        self.assertEqual(p.receive()[:2], (1, 4))
        p.read_player_sync()
        self.assertEqual(test_creature.pets(p.creature_list), expected)


if __name__ == '__main__':
    unittest.main()
