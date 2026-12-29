"""临时数据库、回环协议和实际离屏客户端验证装备锁与调级。"""
from contextlib import closing
import json
import mysql_database
import pymysql
import struct
import subprocess
import sys
import unittest

import test_equipment as equipment
from test_item_hover import OPEN, click
from test_skill_info import checkpoint
from test_skill_quickslot import drag, key, pointer
from test_pvf import ROOT, BINARY
import test_town_presence

SYNC = dict(type='wait_server')
BOX = struct.pack('<HIH', 9, 27000, 41)
SLOT = struct.pack('<BH', 0, 9)


class Sources(unittest.TestCase):
    """比对固定 EXE 区间与新包唯一条目。"""

    def test_request(self):
        """隔离执行原 489810 的命令构造，保留三次原写入，只代替背包取实例及脚本访问。"""
        from reference_dungeon_exe import DungeonMachine
        m = DungeonMachine()
        m.parts = []
        m.write_i(m.bp + 8, 9)
        m.write_i(m.bp + 12, 41)
        m.write_i(m.vector, m.table)
        m.write_i(m.table + 0x18, m.code)
        m.write_i(m.vector + 8, 27000)
        m.cpu.mem_write(0x404320, b'\xb8' + struct.pack('<I', m.vector) + bytes.fromhex('c20400'))
        m.cpu.mem_write(m.code, bytes.fromhex('8bc1 c3'))
        m.run(0x489810, 0x489874)
        self.assertEqual(struct.unpack_from('<H', m.parts[0], 1)[0], 84)
        self.assertEqual(b''.join(m.parts[1:]), BOX)

    def test_entry(self):
        """从原 58B7B0 的编号分派核对城镇、开店和非城镇路径。"""
        from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP
        from reference_dungeon_exe import DungeonMachine
        for town, shop, stop, message in [(1, 0, 0x58B9B7, 23), (0, 0, 0x58B928, 1201), (1, 10, 0x58B976, 2000)]:
            m = DungeonMachine()
            m.cpu.reg_write(UC_X86_REG_ECX, m.vector)
            m.write_i(m.vector + 0x10, 15)
            m.write_i(0x108C6F0, m.owner)
            m.write_i(m.owner + 0xD0, shop)
            m.cpu.mem_write(0x402180, b'\xb8' + struct.pack('<I', town) + b'\xc3')
            m.cpu.mem_write(0x40FE50, bytes.fromhex('31c0 c3'))
            m.run(0x58B7B0, stop)
            self.assertEqual(m.read_i(m.cpu.reg_read(UC_X86_REG_ESP)), message)

    def test_evidence(self):
        """按来源正文比较，Rust 读取器另行解码窗口及按钮。"""
        from reference_npk import read_index, filename_key
        from version_manifest import load_sources
        subprocess.run([sys.executable, 'tools/item_box_evidence.py', '--check'], cwd=ROOT, check=True)
        pack, = json.loads((ROOT/'dnf-client/item-box-resources.json').read_bytes())['packages']
        path = ROOT/'dnf-client'/pack['output']
        name = 'sprite/interface/disjointshopwindow.img'

        def read_image(source, single):
            """独立读取 NPK 的原始条目字节。"""
            with source.open('rb') as stream:
                rows = read_index(stream, source.stat().st_size, filename_key(ROOT/'raw-exe/DNF.exe'))
                if single:
                    self.assertEqual(len(rows), 1)
                entry, = [r for r in rows if r['path'].lower() == name]
                stream.seek(entry['offset'])
                return stream.read(entry['bytes'])

        self.assertEqual(read_image(load_sources()['client']/pack['source'], False), read_image(path, True))
        for frame in (44, 48, 51):
            subprocess.run([BINARY.with_name('npk-tool'+BINARY.suffix), 'frame', path, name, str(frame)],
                           capture_output=True, check=True)


class ItemBox(unittest.TestCase):
    """每项只访问本次测试创建的角色与频道。"""
    setUp = equipment.EquipmentSession.setUp
    start = equipment.EquipmentSession.start
    stop = equipment.EquipmentSession.stop
    tearDown = equipment.EquipmentSession.tearDown
    peer = equipment.EquipmentSession.peer
    ui = equipment.EquipmentSession.ui
    seed = equipment.EquipmentSession.seed

    def setup_items(self):
        """同编号的两把短剑一把满耐久，一把损坏。"""
        self.seed([(0, 9, 27000, 123, 35, b'', 0), (0, 10, 27000, 0, 34, b'', 0),
                   (0, 41, 15, 2, 0, b'', 0), (0, 42, 1, 3, 0, b'', 0)]).close()
        self.path = self.root/'characters.json'
        with closing(mysql_database.Session(self.path)) as db, db:
            db.execute('UPDATE character_items SET attribute=5,enchant=3600,sealed=1 WHERE slot=9')

    def enter(self):
        """真实选角与入场后方可提交操作。"""
        self.setup_items()
        peer = self.peer()
        peer.roster()
        test_town_presence.TownPresence.select(self, peer, 0)
        return peer

    def test_commit(self):
        """拒绝错误槽、编号、材料、损坏和异常填充；合法操作保留所有其它字段。"""
        p = self.enter()
        for b in (BOX+b'\1', BOX[:6], *(struct.pack('<HIH', *row) for row in
                  [(9, 27001, 41), (9, 27000, 42), (10, 27000, 41), (9, 27000, 9)])):
            p.send(84, b)
            self.assertEqual(p.receive(), (1, 84, bytes([0, 19])))
        with closing(mysql_database.Session(self.path)) as db:
            with db:
                db.execute('UPDATE character_items SET expires_at=UNIX_TIMESTAMP()+3600 WHERE slot=9')
            p.send(84, BOX)
            self.assertEqual(p.receive(), (1, 84, bytes([0, 19])))
            with db:
                db.execute('UPDATE character_items SET expires_at=0 WHERE slot=9')
            for count in [1, 0]:
                p.send(84, BOX)
                self.assertEqual(p.receive(), (1, 84, struct.pack('<BHIH', 1, 41, count, 2)))
                kind, op, body = p.receive()
                self.assertEqual((kind, op), (0, 14))
                row = db.execute('SELECT additional,attribute,enchant,sealed,durability FROM character_items WHERE slot=9').fetchone()
                self.assertTrue(0 <= row[0] <= 0x7fffffff)
                self.assertIn(struct.pack('<HII', 9, 27000, row[0]), body)
                self.assertEqual(row[1:], (5, 3600, 1, 35))
                self.assertEqual(db.execute('SELECT additional FROM character_items WHERE slot=41').fetchall(),
                                 [(1,)] if count else [])
            p.send(84, BOX)
            self.assertEqual(p.receive(), (1, 84, bytes([0, 19])))

    def test_locks(self):
        """上锁、申请、重复申请、取消、到期与锁保护。"""
        p = self.enter()
        p.send(286, struct.pack('<BH', 0, 41))
        self.assertEqual(p.receive(), (1, 286, bytes([0, 19])))
        for op in (286, 287, 288, 287):
            p.send(op, SLOT)
            extra = struct.pack('<I', 259200) if op == 287 else b''
            self.assertEqual(p.receive(), (1, op, b'\1'+SLOT+extra))
            kind, code, body = p.receive()
            self.assertEqual((kind, code, body[:6]), (0, 270, b'\1\0'+SLOT+bytes([2 if extra else 1])))
            p.send(84, BOX)
            self.assertEqual(p.receive(), (1, 84, bytes([0, 199])))
            if extra:
                p.send(287, SLOT)
                self.assertEqual(p.receive(), (1, 287, bytes([0, 19])+bytes(4)))
        with closing(mysql_database.Session(self.path)) as db, db:
            with self.assertRaises(pymysql.MySQLError):
                db.execute('DELETE FROM character_items WHERE slot=9')
            with self.assertRaises(pymysql.MySQLError):
                db.execute('UPDATE character_items SET additional=1 WHERE slot=9')
            db.execute('UPDATE character_item_locks SET unlock_at=UNIX_TIMESTAMP()')
        for _ in range(3):
            if p.receive() == (0, 270, b'\1\0'+SLOT+b'\0'):
                break
        else:
            self.fail('到期未收到解锁')
        p.send(84, BOX)
        self.assertEqual(p.receive(), (1, 84, struct.pack('<BHIH', 1, 41, 1, 2)))

    def test_rollback(self):
        """材料被并发改动后，已经执行的装备写入也必须回滚。"""
        p = self.enter()
        with closing(mysql_database.Session(self.path)) as db:
            with db:
                db.execute('UPDATE character_items SET additional=1 WHERE slot=41')
            p.send(84, BOX)
            self.assertEqual(p.receive(), (1, 84, bytes([0, 19])))
            self.assertEqual(db.execute('SELECT additional FROM character_items WHERE slot=9').fetchone(), (123,))

    def test_window(self):
        """右键、拖入损坏装备、取消、等待边界、连续使用及最后一个箱子。"""
        self.setup_items()
        events = OPEN+[click('inventory:page:1')]+equipment.right_click(348, 220)
        events += drag((378, 220), (80, 80))+[pointer(80, 80), checkpoint('damaged'), click('dialog-ok')]
        events += drag((348, 220), (80, 80))+[click('item-box:apply'), checkpoint('confirm'),
                  click('item-confirm:cancel'), click('item-box:apply'), click('item-confirm:accept'),
                  dict(type='tick', milliseconds=999), checkpoint('early'), dict(type='tick', milliseconds=1),
                  SYNC, pointer(80, 80), checkpoint('after'), click('item-box:apply'), click('item-confirm:accept'),
                  dict(type='tick', milliseconds=1000), SYNC, checkpoint('end')]
        result, _ = self.ui(events, 'box')
        snapshots = result['checkpoints']
        bags = {name: s['game_ui']['data']['inventory']['spaces']['0'] for name,s in snapshots.items()}
        self.assertIsNone(snapshots['damaged']['ui'].get('item_info'))
        self.assertEqual(snapshots['damaged']['flow']['modal'], dict(type='notice', message='无法放入未修理的物品'))
        self.assertEqual(bags['damaged']['41']['additional'], 2)
        self.assertEqual(bags['early']['41']['additional'], 2)
        self.assertEqual(bags['after']['41']['additional'], 1)
        self.assertNotIn('41', bags['end'])
        self.assertEqual(snapshots['after']['ui']['item_info']['id'], 27000)
        with closing(mysql_database.Session(self.path)) as db:
            self.assertEqual(db.execute('SELECT additional FROM character_items WHERE slot=9').fetchone(),
                             (bags['end']['9']['additional'],))

    def test_lock_cursor_and_notice(self):
        """静止按键切换操作帧。拒绝锁定装备和消耗品后，保留先前的装备与材料。"""
        self.setup_items()
        events = OPEN + [pointer(348, 220), checkpoint('plain'), key('AltLeft', True)]
        for i in range(10):
            events += [checkpoint(f'lock{i}'), dict(type='tick', milliseconds=100)]
        events += [pointer(409, 220), checkpoint('empty'), pointer(348, 220),
                   key('AltLeft', False), checkpoint('released'), key('AltRight', True),
                   dict(type='window_focus', value=False), dict(type='window_focus', value=True),
                   pointer(348, 220), checkpoint('refocus')]
        for step in ('lock', 'unlock', 'relock'):
            events += [pointer(348, 220), key('AltRight', True), checkpoint(step),
                       dict(type='mouse', down=True), dict(type='mouse', down=False),
                       key('AltRight', False), click('item-lock:accept'), SYNC]
        events += [click('inventory:page:1')] + equipment.right_click(348, 220)
        events += drag((348, 220), (80, 80)) + [checkpoint('blocked'), dict(type='key', key='Escape')]
        events += [click('inventory:page:1')] + drag((378, 220), (80, 80))
        events += [checkpoint('stack'), click('dialog-ok'), checkpoint('dismiss')]
        result, _ = self.ui(events, 'lock-cursor')
        points = result['checkpoints']
        frames = {name: p['ui']['cursor']['frame'] for name, p in points.items()}
        for name in ('plain', 'empty', 'released', 'refocus'):
            self.assertEqual(frames[name], 62, name)
        self.assertEqual({frames[f'lock{i}'] for i in range(10)}, set(range(157, 161)))
        for step, first in (('lock', 157), ('unlock', 161), ('relock', 157)):
            self.assertIn(frames[step], range(first, first+4))
        for name, message in [('blocked', '锁定操作'), ('stack', '只能放入装备')]:
            self.assertEqual(points[name]['flow']['modal'], dict(type='notice', message=message))
        self.assertIsNone(points['dismiss']['flow']['modal'])
        bag = points['dismiss']['game_ui']['data']['inventory']['spaces']['0']
        self.assertEqual((bag['9']['additional'], bag['41']['additional'], bag['42']['additional']), (123, 2, 3))

    def test_locked_move(self):
        """锁定期间不能同栏互换，穿脱仍保留原实例的锁，不留给原槽的替换装备。"""
        self.seed([(0, 9, 27000, 123, 35, b'', 0), (0, 10, 27000, 456, 35, b'', 0)]).close()
        lock = [key('AltLeft', True), pointer(348, 220), dict(type='mouse', down=True),
                dict(type='mouse', down=False), key('AltLeft', False), click('item-lock:accept'), SYNC]
        result, _ = self.ui(OPEN+lock+drag((378, 220), (348, 220))+[checkpoint('blocked')]
                            + equipment.right_click(348, 220)+[checkpoint('worn')], 'wear')
        pts = result['checkpoints']
        self.assertEqual(pts['blocked']['game_ui']['data']['inventory']['spaces']['0']['9']['additional'], 123)
        self.assertNotIn('9', pts['worn']['game_ui']['data']['inventory']['spaces']['0'])
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT item_space,slot_index,unlock_at FROM character_item_locks').fetchall(),
                             [(3, 9, 0)])

    def test_quick(self):
        """快捷格启动时打开装备页，有多堆材料时扣真实首格，不能误扣同名礼盒。"""
        self.seed([(0, 9, 27000, 0, 35, b'', 0), (0, 3, 15, 1, 0, b'', 0),
                   (0, 41, 15, 2, 0, b'', 0), (0, 42, 100000000, 1, 0, b'', 0)]).close()
        events = OPEN[:-1]+[key('Digit1', True), key('Digit1', False)]
        events += drag((348, 220), (80, 80))+[click('item-box:apply'), click('item-confirm:accept'),
                  dict(type='tick', milliseconds=1000), SYNC, checkpoint('after')]
        report, _ = self.ui(events, 'quick')
        bag = report['checkpoints']['after']['game_ui']['data']['inventory']['spaces']['0']
        self.assertNotIn('3', bag)
        self.assertEqual(bag['41']['additional'], 2)
        self.assertEqual(bag['42']['additional'], 1)

    def test_alt(self):
        """只用物理 Alt 和鼠标输入，验证取消确认、跨登录和取消解锁。"""
        self.setup_items()
        action = [key('AltLeft', True), pointer(348, 220), dict(type='mouse', down=True),
                  dict(type='mouse', down=False), key('AltLeft', False)]
        apply = action+[click('item-lock:accept'), SYNC]
        self.ui(OPEN+action+[click('item-lock:cancel')]+apply, 'lock')
        report, _ = self.ui(OPEN+[checkpoint('again')]+apply+[checkpoint('unlock')]+apply+[checkpoint('cancel')], 'unlock')
        for name, state in [('again',1), ('unlock',2), ('cancel',1)]:
            row, = report['checkpoints'][name]['game_ui']['data']['item_locks']
            self.assertEqual((row['state'],row['slot']), (state,9))
