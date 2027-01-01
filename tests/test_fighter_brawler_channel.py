"""双重投掷。用独立原指令计算选槽与主背包校验，真实频道和临时 MySQL 检查每次确认。"""
from contextlib import closing
from collections import Counter
import json
import os
import re
import mysql_database
import struct
import time
import unittest
from unittest.mock import patch

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EIP,
                               UC_X86_REG_ESP, UC_X86_REG_ESI, UC_X86_REG_EDI)

from reference_dungeon_exe import DungeonMachine, loading_data
import test_dungeon_session as dungeon
from test_fighter_brawler import Archive, CLIENT, OUT, TARGET, cargo

SERVER = (dungeon.characters.SERVER if os.getenv('DNF_TEST_SERVER') else
          TARGET / 'debug' / ('dnf-server.exe' if os.name == 'nt' else 'dnf-server'))
DENIED = (1, 47, bytes([0, 19, 0]))


def inventory(currency, rows, item):
    """原 936050 计算本次 47 所需背包值，随后在同一张背包表执行 4ED602、6E2DF6 共用的 486370。"""
    m = DungeonMachine()
    value = m.inventory(currency, [], [(*r, None, 0) for r in rows], 0x5566)
    sp = m.bp - 0x2000
    m.cpu.mem_write(sp, struct.pack('<II', m.stop, item))
    m.cpu.reg_write(UC_X86_REG_ECX, m.read_i(0x108C6F4))
    m.cpu.reg_write(UC_X86_REG_ESP, sp)
    m.cpu.emu_start(0x486370, m.stop, count=30000)
    assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
    return value, m.cpu.reg_read(UC_X86_REG_EAX)


class NativeThrow(unittest.TestCase):
    """在本地 DNF.exe 私有映像中仅替换外部数据接口。"""

    def test_throw_catalog(self):
        """读取全目录复查手抛与放置的时长、速度来源、冷却、持久标记和零物件。"""
        pvf = Archive.open(CLIENT / 'Script.pvf')
        rows = []
        for key, path in re.findall(rb'(\d+)\s+\x60([^\x60]+)\x60', pvf.read('stackable/stackable.lst')):
            script = pvf.read('stackable/' + path.decode().lower()).decode('cp949', 'replace').replace('\r', '')
            kind = re.search(r'^\[stackable type\]\s+\x60\[(throw|set)\]\x60', script, re.M)
            if not kind:
                continue
            fields = {k: v.split() for k, v in re.findall(r'^\[([^/\]]+)\]([^\[]*)', script, re.M)}
            values = list(map(int, fields['int data']))
            self.assertEqual(values[2:], [0, 450, 0, 100])
            self.assertNotIn('cooltime maintenance', fields)
            self.assertNotIn('cooltime group', fields)
            rows.append(dict(id=int(key), kind=kind[1], values=values, cd=int(fields.get('cool time', [0])[0])))
        self.assertEqual(Counter(r['kind'] for r in rows), {'throw': 46, 'set': 5})
        disks = [r for r in rows if r['kind'] == 'throw']
        self.assertEqual([r['id'] for r in disks if r['values'][0] == 0 or not r['cd']], [6049])
        self.assertEqual(Counter(r['cd'] for r in disks),
                         {0: 1, 500: 12, 1000: 8, 1500: 3, 2000: 11, 3000: 10, 5000: 1})
        OUT.mkdir(parents=True, exist_ok=True)
        (OUT / 'throw-items.json').write_text(json.dumps(rows, indent=2), encoding='utf8')

    def test_pending(self):
        """联合执行原上限、重查首堆、数量和队列判定，不执行实际发包或转站立。"""
        samples = []
        for old, count, pending, expected in [
                (0, 2, [], True), (0, 2, [8], False), (10, 1, [8], False),
                (10, 2, [8], True), (10, 2, [7], False), (10, 3, [8, 8], False)]:
            m = DungeonMachine()
            m.inventory([1, 2, 3], [], [(41, 6001, 3, None, 0), (3, 6001, count, None, 0)], 0x5566)
            bag = m.read_i(0x108C6F4)
            m.write_i(m.owner + 0x2fe0, bag)
            m.write_i(m.owner + 0x2cfc, 6001)
            m.write_i(m.bp - 0x10, old)
            m.run(0x4e8d69, 0x4e8d7b)
            limit = m.read_i(m.owner + 0x2d68)
            self.assertEqual(limit, 2 if old == 10 else 1)
            m.write_i(bag + 0x28, m.vector)
            m.write_i(bag + 0x2c, m.vector + 4 * len(pending))
            for i, value in enumerate(pending):
                m.write_i(m.vector + 4 * i, value)

            def stop(cpu, address, size, data):
                """到达实际分支止点，保留寄存器和栈参数。"""
                cpu.emu_stop()

            for address in (0x4ed65f, 0x4ed640, 0x4890f4, 0x489118):
                m.cpu.hook_add(UC_HOOK_CODE, stop, begin=address, end=address)
            m.cpu.emu_start(0x4ed5f0, m.stop, count=30000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EDI), 3)
            branch = m.cpu.reg_read(UC_X86_REG_EIP)
            self.assertIn(branch, (0x4ed640, 0x4ed65f))
            if branch == 0x4ed640:
                sp = m.cpu.reg_read(UC_X86_REG_ESP)
                self.assertEqual([m.read_i(sp), m.read_i(sp + 4)], [3, limit])
                m.write_i(m.bp + 12, limit)
                m.cpu.reg_write(UC_X86_REG_ESI, bag)
                m.cpu.emu_start(0x4890aa, m.stop, count=100)
                branch = m.cpu.reg_read(UC_X86_REG_EIP)
                self.assertIn(branch, (0x4890f4, 0x489118))
            self.assertEqual(branch == 0x4890f4, expected)
            samples.append(dict(old=old, count=count, pending=pending, limit=limit, stop=hex(branch)))
        OUT.mkdir(parents=True, exist_ok=True)
        (OUT / 'throw-pending.json').write_text(json.dumps(samples, indent=2), encoding='utf8')

    def test_speed(self):
        """执行 58B5DD 选择除武器攻速或 4C9520 的施放速度，再乘百分数。"""
        for kind, percent, expected in [(0, 100, 1031), (0, 95, 979), (1, 95, 1140)]:
            m = DungeonMachine()
            m.write_i(m.owner, m.owner_table)
            m.write_i(m.owner_table + 0x4c8, m.code)
            m.write_i(m.owner_table + 0x368, m.code + 16)
            m.cpu.mem_write(m.code, b'\xb8' + struct.pack('<I', 1031) + bytes.fromhex('c20400'))
            m.cpu.mem_write(m.code + 16, b'\xb8' + struct.pack('<I', m.owner) + bytes.fromhex('c20400'))
            m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
            m.cpu.mem_write(0x438b60, bytes.fromhex('d901 c3'))
            m.write_i(m.owner + 0x248, 1000)
            m.cpu.mem_write(m.owner + 0x250, struct.pack('<f', 1.2))
            m.write_i(m.obj + 0x7c, m.vector)
            m.write_i(m.obj + 0x80, m.vector + 24)
            m.write_i(m.vector + 16, kind)
            m.write_i(m.vector + 20, percent)
            m.run(0x58b5dd, 0x58b654, edi=m.owner, esi=m.obj)
            self.assertEqual(m.read_i(m.bp + 16), expected)


class DoubleThrowChannel(unittest.TestCase):
    """沿用真实注册、登录、建角、选角与首房。只替换测试服路径和新角色的职业存档。"""

    for method in ('start', 'stop', 'tearDown', 'peer', 'loading_peer'):
        locals()[method] = getattr(dungeon.DungeonSession, method)

    @classmethod
    def setUpClass(cls):
        """构建本次工作区的独立频道，不连接常用数据库和正在运行的其他频道。"""
        if not os.getenv('DNF_TEST_SERVER'):
            cargo('build', '--profile', 'test', '--locked', '--offline', '-p', 'dnf-server')
        assert SERVER.exists(), SERVER

    def setUp(self):
        """在登录前固定本用例的测试角色，保留正式频道的技能槽分配与物品加载。"""
        self.enterContext(patch.object(dungeon.characters, 'SERVER', SERVER))
        self.learned = True
        case = self

        class FighterPeer(dungeon.characters.Peer):
            """只设置进图前的职业、技能和装备。收发均走正常协议。"""

            def receive(self):
                """并行编译期间允许本地临时频道完成登录。"""
                self.sock.settimeout(30)
                return super().receive()

            def create(self, name, job=1):
                """由频道创建格斗家，随后在临时库设置转职及真实已学技能。"""
                result = super().create(name, job)
                with closing(mysql_database.Session(case.root / 'characters.json')) as db, db:
                    db.execute('UPDATE characters SET grow_type=3 WHERE name=?', (name,))
                    if case.learned:
                        db.execute('INSERT INTO character_skills SELECT character_id,43,1 FROM characters WHERE name=?',
                                   (name,))
                return result

        self.enterContext(patch.object(dungeon.characters, 'Peer', FighterPeer))
        dungeon.DungeonSession.setUp(self)
        self.events = []

    def bag(self):
        """用独立 MySQL 连接读取已提交行，也检查物品是否落错空间。"""
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            return db.execute('SELECT slot,item_id,additional FROM character_items '
                              'WHERE space=0 AND slot>=3 ORDER BY slot').fetchall()

    def begin(self, rows):
        """准备地下城，校验未加载时上报技能和消耗物品均不能授予额外使用或扣量。"""
        self.conn, values = self.loading_peer(materials=rows, level=60)
        self.currency, skills = loading_data(self.root, '加载校验')
        self.assertEqual(any(s[1:] == (43, 1) for s in skills), self.learned)
        self.assertEqual(self.bag(), sorted(rows))
        self.report()
        self.use(6001, False)
        self.conn.send(40, values)
        self.assertEqual(self.conn.receive(), (0, 30, b''))

    def report(self):
        """按 4EF0DC 的单向格式发送，静态一级冷却由 SKL 与运行时回归独立断言。"""
        self.conn.send(0x29, struct.pack('<BHH', 43, 30000, 0x111))

    def use(self, item, allow, slot=None, stale=None):
        """逐次检查频道回复、14 余量和数据库。拒绝时不接收任何额外库存通知。"""
        before = self.bag()
        check, first = inventory(self.currency, before, item)
        if slot is None:
            slot = first
        self.assertLess(slot, 0xffff)
        self.conn.send(47, struct.pack('<HBI', slot, 0, check if stale is None else stale))
        frame = self.conn.receive()
        self.assertEqual(frame, (1, 47, struct.pack('<BHB', 1, slot, 0)) if allow else DENIED)
        expected = list(before)
        if allow:
            row = next(r for r in before if r[:2] == (slot, item))
            expected.remove(row)
            kind, op, body = self.conn.receive()
            self.assertEqual((kind, op, body[:3]), (0, 14, bytes([0, 1, 0])))
            self.assertEqual(struct.unpack_from('<HI', body, 3), (slot, item if row[2] > 1 else 0xffffffff))
            if row[2] > 1:
                self.assertEqual(struct.unpack_from('<I', body, 9)[0], row[2] - 1)
                expected.append((slot, item, row[2] - 1))
        after = self.bag()
        self.assertEqual(after, sorted(expected))
        self.events.append(dict(item=item, slot=slot, native_first=first, stale=stale is not None,
                                accepted=allow, before=before, after=after))
        return check

    def save(self, name):
        """只保存本次校验过的匿名物品行和选槽信息。"""
        OUT.mkdir(parents=True, exist_ok=True)
        (OUT / f'channel-{name}.json').write_text(json.dumps(self.events, indent=2), encoding='utf8')

    def test_actual_debit(self):
        """原参考用例的两堆飞盘在隔离 MySQL 逐笔核对，未学双重投掷时同编号共用三秒冷却。"""
        self.learned = False
        self.begin([(3, 6001, 1), (41, 6001, 2)])
        self.use(6001, False, stale=inventory(self.currency, [(3, 6001, 2), (41, 6001, 2)], 6001)[0])
        self.use(6001, True, slot=3)
        self.use(6001, False, slot=41)
        self.assertEqual(self.bag(), [(41, 6001, 2)])
        time.sleep(3)
        self.use(6001, True, slot=41)
        self.assertEqual(self.bag(), [(41, 6001, 1)])
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            self.assertEqual(db.execute('SELECT COUNT(*) FROM character_timed_items').fetchone()[0], 0)

    def test_split_and_replay(self):
        """第一堆末件删除，第二次必须重查剩余槽。无效请求不能花掉额度，第三件仍受冷却限制。"""
        self.begin([(41, 6001, 2), (3, 6001, 1)])
        self.report()
        self.use(6001, False, slot=42)
        time.sleep(.6)
        self.assertEqual(inventory(self.currency, self.bag(), 6001)[1], 3)
        old = self.use(6001, True)
        self.use(6001, False, slot=3)
        self.use(6001, False, stale=old)
        # 用独立连接修改堆叠，拒绝时不可扣除剩余的双重投掷次数。
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            db.execute('UPDATE character_items SET additional=3 WHERE slot=41 AND item_id=6001')
            self.use(6001, False)
            db.execute('UPDATE character_items SET additional=2 WHERE slot=41 AND item_id=6001')
        self.use(6001, True)
        self.report()
        self.use(6001, False)
        self.assertEqual(self.bag(), [(41, 6001, 1)])
        self.save('split')

    def test_loading_and_requested_slot(self):
        """加载中上报无效。频道按请求槽核销，首堆的查找属于客户端。"""
        self.begin([(3, 6001, 1), (41, 6001, 2)])
        time.sleep(.6)
        self.use(6001, True, slot=41)
        self.use(6001, False)
        self.assertEqual(self.bag(), [(3, 6001, 1), (41, 6001, 1)])
        self.save('requested')

    def test_same_stack_and_last_item(self):
        """同堆两次各扣一件，末件删除后原版查找返回负一。"""
        self.begin([(3, 6001, 2)])
        self.report()
        self.use(6001, False, slot=41)
        time.sleep(.6)
        self.use(6001, True)
        self.use(6001, True)
        self.assertEqual(self.bag(), [])
        self.assertEqual(inventory(self.currency, self.bag(), 6001)[1], 0xffffffff)
        self.use(6001, False, slot=3)
        self.save('last')

    def test_expiry_and_recast(self):
        """一级增益自然结束后，重报技能不能越过原 30 秒冷却。"""
        self.begin([(3, 6001, 3)])
        self.report()
        self.use(6001, False, slot=41)
        time.sleep(10.6)
        self.report()
        self.use(6001, False, slot=41)
        time.sleep(.6)
        self.use(6001, True)
        self.use(6001, False)
        self.save('expired')

    def test_unlearned(self):
        """单向报告不能给未学习者生成第二次使用权。"""
        self.learned = False
        self.begin([(3, 6001, 2)])
        self.report()
        time.sleep(.6)
        self.use(6001, True)
        self.use(6001, False)
        self.save('unlearned')


if __name__ == '__main__':
    unittest.main()
