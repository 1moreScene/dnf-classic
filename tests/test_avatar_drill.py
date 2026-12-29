"""隔离原指令、真实频道、MySQL 与离屏客户端验证镶孔生成器。"""
from contextlib import closing
import mysql_database
import struct
import unittest

from unicorn.x86_const import UC_X86_REG_ECX

import test_equipment as equipment
from reference_dungeon_exe import DungeonMachine
from test_emblem import WAIT, check_icon_pixels, inventory, open_window, sockets, state
from test_item_hover import click
from test_npc import click as left
from test_skill_info import checkpoint
from test_skill_quickslot import ENTER, drag, key, pointer
import test_town_presence

DRILL = 7421
COAT = sockets((16, 0), (4, 0), (4, 0))
CAP = sockets((1, 0), (1, 0))
USE = [dict(type='key', key='I'), click('inventory:page:1')] + equipment.right_click(348, 220)
QUICK = [key('Digit1', True), key('Digit1', False)]


class NativeDrill(unittest.TestCase):
    """固定版本原版 159 确认函数和 219 回包。"""

    def test_select(self):
        """执行 952980 和原 45A3D0 向量检查，验证等级与非空孔位都会改变分派。"""
        m = DungeonMachine()
        m.write_i(m.owner, m.owner_table)
        m.write_i(m.owner_table + 0x18, m.code + 0x400)
        m.write_i(m.owner_table + 0x1C, m.code + 0x420)
        m.write_i(m.owner_table + 0xCC, 0x45A3D0)
        m.write_i(m.owner_table + 0x120, m.code + 0x440)
        m.cpu.mem_write(m.code + 0x400, bytes.fromhex('8b c1 c3'))
        m.cpu.mem_write(m.code + 0x420, bytes.fromhex('b8 01000000 c20400'))
        m.cpu.mem_write(m.code + 0x440, b'\xb8' + struct.pack('<I', m.vector) + b'\xc3')
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.cpu.mem_write(0xB2EB90, b'\xc3')
        m.cpu.mem_write(0x951100, bytes.fromhex('8b442404 c20c00'))
        for grade, count, popup in [(1, 0, 43), (2, 0, 43), (3, 1, 43), (3, 0, 159)]:
            m.write_i(m.owner + 0x1C, grade)
            m.write_i(m.vector + 4, m.table)
            m.write_i(m.vector + 8, m.table + 24 * count)
            m.write_i(m.owner + 0x19A0, 0x21)
            m.cpu.reg_write(UC_X86_REG_ECX, m.owner)
            self.assertEqual(m.integer(0x952980, m.owner, 1), popup)
            self.assertEqual(m.read_i(m.owner + 0x19A0), 0 if popup == 159 else 0x21)

    def test_request(self):
        """替代查槽和占用状态，保留 9A1470 的实参和 B3CB00。"""
        m = DungeonMachine()
        m.parts = []
        m.write_i(0x108C700, m.table)
        m.write_i(0x108C6F4, m.table)
        m.write_i(m.table + 0x28, 0)
        m.write_i(m.owner + 0xE8, m.owner)
        m.write_i(m.owner, m.owner_table)
        m.write_i(m.owner_table + 0x18, m.code + 0x400)
        m.write_i(m.owner + 8, 40681)
        m.cpu.mem_write(m.code + 0x400, bytes.fromhex('8b c1 c3'))
        m.cpu.mem_write(0x486430, bytes.fromhex('b8 04000000 c20400'))
        m.cpu.mem_write(0x486370, bytes.fromhex('b8 29000000 c20400'))
        m.cpu.mem_write(0x422A50, bytes.fromhex('c20400'))
        m.cpu.reg_write(UC_X86_REG_ECX, m.owner)
        m.run(0x9A1470, 0x9A1566)
        self.assertEqual(struct.unpack_from('<H', m.parts[0], 1)[0], 219)
        self.assertEqual(b''.join(m.parts[1:]), struct.pack('<HIH', 4, 40681, 41))

    def test_reply(self):
        """执行 415313 的减一、末件移除、结果窗及四个失败分支，拦截外部对象调用。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        m = DungeonMachine()
        m.write_i(0x108C6F4, m.owner)
        m.write_i(0x108C700, m.owner)
        m.write_i(0x108C6F0, m.owner)
        m.write_i(m.owner, m.owner_table)
        m.write_i(0x107F5AC, m.code + 0x480)
        subtract = m.code + 0x440
        m.write_i(m.owner_table + 0x18, m.code + 0x420)
        m.write_i(m.owner_table + 0x34, m.code + 0x400)
        m.write_i(m.owner_table + 0x3C, subtract)
        calls = []

        def record(cpu, address, size, data):
            """保留原分派函数的首参数。"""
            calls.append((address, m.read_i(cpu.reg_read(UC_X86_REG_ESP) + 4)))

        for address in (0x421590, 0x4498C0, 0xB2EB90, m.code + 0x480, m.code + 0x420):
            m.cpu.mem_write(address, b'\xc3')
        m.cpu.mem_write(0x404320, b'\xb8' + struct.pack('<I', m.owner) + bytes.fromhex('c20400'))
        m.cpu.mem_write(m.code + 0x400, b'\xa1' + struct.pack('<I', m.vector + 0x100) + b'\xc3')
        for address in (0x486D80, subtract):
            m.cpu.mem_write(address, bytes.fromhex('c20400'))
        m.cpu.mem_write(0x951100, bytes.fromhex('c20c00'))
        for address in (0x404320, 0x486D80, subtract, 0x951100, 0xB2EB90):
            m.cpu.hook_add(UC_HOOK_CODE, record, begin=address, end=address)
        m.write_i(m.bp + 12, 1)
        for count, consume in [(2, (subtract, 1)), (1, (0x486D80, 41))]:
            calls.clear()
            m.write_i(m.vector + 0x100, count)
            m.packet(struct.pack('<HH', 4, 41), [(0x415313, 0x41FFD5, 0)])
            self.assertEqual(calls, [(0x404320, 41), consume, (0x404320, 4), (0x951100, 160)])
        m.write_i(m.bp + 12, 0)
        for code, message in [(17, 42082), (4, 42083), (22, 42084), (19, 42085)]:
            calls.clear()
            m.packet(bytes([code]), [(0x415313, 0x41FFD5, 0)])
            self.assertEqual(calls, [(0xB2EB90, message), (0x951100, 43)])


class DrillSession(unittest.TestCase):
    """只连接独立测试角色和临时端口。"""
    setUp = equipment.EquipmentSession.setUp
    start = equipment.EquipmentSession.start
    stop = equipment.EquipmentSession.stop
    tearDown = equipment.EquipmentSession.tearDown
    peer = equipment.EquipmentSession.peer
    ui = equipment.EquipmentSession.ui
    seed = equipment.EquipmentSession.seed

    def test_windows(self):
        """过去的截止日、无效选择、取消、开孔、关闭、继续 214、重登。"""
        self.seed([(1, 0, 40681, 0, 0, b'', 0), (1, 1, 39000, 0, 0, b'', 0),
                   (3, 0, 39028, 0, 0, b'', 0),
                   (0, 41, DRILL, 2, 0, b'', 1244473200), (0, 169, 2056, 1, 0, b'', 0)]).close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=30')
        events = ENTER + USE + [pointer(80, 80), checkpoint('select')]
        for step in range(10):
            events += [pointer(358, 285), checkpoint(f'hover{step}'), dict(type='tick', milliseconds=100)]
        events += left(520, 123) + [checkpoint('worn'), click('dialog-ok')]
        events += left(388, 285) + [checkpoint('invalid'), click('dialog-ok')]
        # 968880 交回 953DCE 取消模式，必须重新使用生成器才能继续选择。
        events += equipment.right_click(358, 285) + [checkpoint('right'), click('inventory:kind:0')]
        events += equipment.right_click(348, 220)
        events += left(358, 285)[:2] + [checkpoint('press'), dict(type='mouse', down=False),
                                      checkpoint('confirm'), click('drill:cancel'), checkpoint('cancel')]
        events += [click('inventory:kind:0')] + equipment.right_click(348, 220) + left(358, 285)
        result, bag_image = self.root/'result.png', self.root/'bag.png'
        events += [click('drill:accept'), WAIT, pointer(80, 80),
                   dict(type='checkpoint', name='result', screenshot=str(result)), click('drill:ok'), pointer(80, 80),
                   dict(type='checkpoint', name='bag', screenshot=str(bag_image))]
        events += open_window() + drag((358, 285), (96, 292)) + [click('jewel:accept'), WAIT]
        report, _ = self.ui(events, 'drill')
        points = report['checkpoints']
        frames = {k: v['ui']['cursor']['frame'] for k, v in points.items()}
        self.assertIn(frames['select'], range(267, 271))
        self.assertEqual(frames['right'], 62)
        self.assertEqual(inventory(points['right'])['0']['41']['additional'], 2)
        sequence = [267, 267, 267, 267, 267, 268, 269, 270, 269, 268]
        self.assertIn([frames[f'hover{i}'] for i in range(10)],
                      [sequence[i:] + sequence[:i] for i in range(10)])
        self.assertEqual(frames['press'], 270)
        for k in ('confirm', 'cancel', 'result', 'bag'):
            self.assertEqual(frames[k], 62)
        self.assertIn('穿戴中的装扮', points['worn']['flow']['modal']['message'])
        self.assertIn('没有徽章镶孔', points['invalid']['flow']['modal']['message'])
        self.assertEqual(state(points['confirm'], 'drill:accept')['position'], [261, 299])
        self.assertEqual(state(points['confirm'], 'drill:icon:1')['position'], [219, 257])
        for k in ('right', 'press'):
            self.assertNotIn('drill:accept', points[k]['control_names'])
        for k in ('worn', 'invalid', 'confirm', 'cancel'):
            self.assertEqual(inventory(points[k])['0']['41']['additional'], 2)
            self.assertEqual(bytes(inventory(points[k])['1']['0']['avatar_sockets']), bytes(30))
        self.assertNotIn('drill:accept', points['cancel']['control_names'])
        self.assertEqual(state(points['result'], 'drill:ok')['position'], [300, 266])
        self.assertEqual(bytes(inventory(points['result'])['1']['0']['avatar_sockets']), COAT)
        for point, path, control in [('result', result, 'drill:icon:0'),
                                     ('bag', bag_image, 'inventory:avatar-item:0')]:
            check_icon_pixels(self, equipment.png(path)[2], state(points[point], control)['position'],
                              [(16, 0), (4, 0), (4, 0)])
        for point in (report, self.ui(ENTER, 'relogin')[0]):
            bag = inventory(point)
            self.assertEqual(bag['0']['41']['additional'], 1)
            self.assertNotIn('169', bag['0'])
            self.assertEqual(bytes(bag['1']['0']['avatar_sockets']), sockets((16, 0), (4, 2056), (4, 0)))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT expires_at FROM character_items WHERE item_id=7421').fetchone(), (0,))

    def test_clone(self):
        """快捷栏的末件用于稀有克隆，取消和成功后不遗留模态或重复消费。"""
        self.seed([(1, 0, 42601, 0, 0, bytes(30), 0), (0, 3, DRILL, 1, 0, b'', 0)]).close()
        events = ENTER + QUICK + left(358, 285) + [dict(type='key', key='Escape'), checkpoint('esc')]
        events += QUICK + left(358, 285) + [click('drill:accept'), WAIT, click('drill:close')]
        report, _ = self.ui(events, 'clone')
        before = report['checkpoints']['esc']
        self.assertEqual(before['ui']['cursor']['frame'], 62)
        self.assertNotIn('drill:accept', before['control_names'])
        self.assertEqual(inventory(before)['0']['3']['additional'], 1)
        self.assertNotIn('drill:ok', report['control_names'])
        for point in (report, self.ui(ENTER, 'after')[0]):
            self.assertNotIn('3', inventory(point)['0'])
            self.assertEqual(bytes(inventory(point)['1']['0']['avatar_sockets']), CAP)

    def test_entry(self):
        """同一频道开孔后直接进图，校验快照和末件扣除一致。"""
        from test_dungeon_session import gate_events
        self.seed([(1, 0, 39028, 0, 0, b'', 0), (0, 3, DRILL, 1, 0, b'', 0)]).close()
        events = gate_events()
        events[3:3] = QUICK + left(358, 285) + [click('drill:accept'), WAIT, click('drill:ok'),
                                                checkpoint('done'), dict(type='key', key='Escape')]
        events += [click('worldmap-dungeon-0'), WAIT, dict(type='tick', milliseconds=1000),
                   WAIT, dict(type='tick', milliseconds=2400)]
        report, _ = self.ui(events, 'entry')
        self.assertNotIn('3', inventory(report['checkpoints']['done'])['0'])
        self.assertEqual(report['flow']['page'], 'dungeon')

    def test_channel(self):
        """真实领取、替换编号、重复开孔、锁定、写入失败回滚和通知顺序。"""
        p = self.seed([(1, 0, 39028, 0, 0, bytes(30), 0), (1, 1, 39000, 0, 0, b'', 0),
                       (0, 42, 15, 1, 0, b'', 0)])
        test_town_presence.TownPresence.select(self, p, 0)
        for _ in range(2):
            p.send(0xfffd, struct.pack('<I', DRILL))
            self.assertEqual(p.receive(), (1, 0xfffd, b'\1'))
            self.assertEqual(struct.unpack_from('<BHHI', p.receive()[2]), (0, 1, 41, DRILL))

        def send(slot=0, avatar=39028, tool=41):
            """命令只携带两个槽和装扮编号。"""
            p.send(219, struct.pack('<HIH', slot, avatar, tool))
            return p.receive()

        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            def rows():
                """同时比对媒介数量、过期日和装扮实例。"""
                return db.execute('SELECT item_id,additional,expires_at,avatar_sockets FROM character_items '
                                  'WHERE item_id IN (7421,39028) ORDER BY item_id').fetchall()

            old = rows()
            self.assertEqual(old[0][:3], (DRILL, 2, 0))
            p.send(219, struct.pack('<HIHB', 0, 39028, 41, 1))
            self.assertEqual(p.receive(), (1, 219, bytes([0, 17])))
            self.assertEqual(send(1, 39000), (1, 219, bytes([0, 17])))
            self.assertEqual(send(0, 39000), (1, 219, bytes([0, 4])))
            self.assertEqual(send(tool=72), (1, 219, bytes([0, 22])))
            self.assertEqual(send(tool=42), (1, 219, bytes([0, 4])))
            for space, slot in [(0, 41), (1, 0)]:
                db.execute('INSERT INTO character_item_locks SELECT character_id,?,?,0 FROM characters', (space, slot))
                self.assertEqual(send(), (1, 219, bytes([0, 17])))
                db.execute('DELETE FROM character_item_locks')
            mysql_database.ddl(self.root/'characters.json',
                               "CREATE TRIGGER refuse BEFORE UPDATE ON character_items FOR EACH ROW "
                               "BEGIN IF OLD.slot=41 THEN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='test rollback'; END IF; END")
            self.assertEqual(send(), (1, 219, bytes([0, 17])))
            self.assertEqual(rows(), old)
            mysql_database.ddl(self.root/'characters.json', 'DROP TRIGGER refuse')
            kind, op, data = send()
            self.assertEqual((kind, op, data[0], data[-30:]), (0, 14, 1, CAP))
            self.assertEqual(p.receive(), (1, 219, struct.pack('<BHH', 1, 0, 41)))
            self.assertEqual(send(), (1, 219, bytes([0, 19])))
            self.assertEqual(rows()[0][1], 1)
            self.assertEqual(rows()[1][-1], CAP)

