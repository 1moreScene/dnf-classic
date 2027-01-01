"""隔离验证宠物装备原版读取精度，并运行物品发放、穿脱及重登用例。"""
from contextlib import closing
from pathlib import Path
import struct
import subprocess
import unittest

from unicorn.x86_const import (
    UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI,
    UC_X86_REG_ESP, UC_X86_REG_FPCW,
)
import mysql_database
import test_creature
from reference_equipment_parser_exe import OriginalEquipmentParser

ROOT = Path(__file__).resolve().parents[1]


class CreatureEquipmentParser(OriginalEquipmentParser):
    """复用原保护对象夹具，8DBE81 到 8DC106 的脚本对象由 EDI 指定。"""

    def __init__(self):
        """声明足够容纳原 EQU +7A0 保护字段的缓冲区。"""
        super().__init__()
        self.output = self.allocate(0x800)

    def read_field(self, tag, start, offset, number, floating):
        """标签匹配和输入数字由夹具提供，保留原参数、舍入函数和保护值写入。"""
        self.tag, self.parameters, self.readers = tag, [number], []
        address = self.read_i(start + 4)
        label = (tag + '\0').encode('utf-16le')
        if self.cpu.mem_read(address, len(label)) != label:
            raise AssertionError('参数分支比较的原标签不符')
        stackable = start == 0x8D8DDE
        raw = stackable or offset == 0x7A8
        if not raw:
            self.protect(self.output + offset, 0)
        esi, edi = (self.output, self.actor) if stackable else (self.actor, self.output)
        end = 0x8D9E06 if stackable else 0x8DE501
        frame = 0x200E000
        for register, value in ((UC_X86_REG_EBP, frame), (UC_X86_REG_ESP, frame - 0x300),
                                (UC_X86_REG_ESI, esi), (UC_X86_REG_EBX, 0),
                                (UC_X86_REG_EDI, edi), (UC_X86_REG_FPCW, 0x27F)):
            self.cpu.reg_write(register, value)
        self.cpu.emu_start(start, end, count=10000)
        if self.cpu.reg_read(UC_X86_REG_EIP) != end:
            raise AssertionError('未到达原脚本读取成功出口')
        if self.readers != ([0x899E60, 0x899610] if floating else [0x899580]) or self.parameters:
            raise AssertionError('原读取函数或参数个数不符')
        if raw:
            return self.read_i(self.output + offset)
        bits = self.call(0x402180, [], receiver=self.output + offset)
        if floating:
            return struct.unpack('<f', struct.pack('<I', bits & 0xffffffff))[0]
        return bits


class CreatureInventory(unittest.TestCase):
    """分别核对脚本读取、公共消费者和频道事务。"""

    def test_native_fields(self):
        """整数走 899580，四个百分比与两个暴击、命中修正走不同精度的 899E60。"""
        exe = CreatureEquipmentParser()
        for tag, start, offset in [
            ('[creature species]', 0x8DBE81, 0x700),
            ('[creature minimum level]', 0x8DBEB6, 0x750),
            ('[creature minimum level]', 0x8D8DDE, 0xEC),
            ('[creature physical attack]', 0x8DBEEB, 0x758),
            ('[creature magical attack]', 0x8DBF20, 0x760),
            ('[creature piercing]', 0x8DC0D6, 0x7A0),
            ('[output index]', 0x8DC10B, 0x7A8),
        ]:
            with self.subTest(tag=tag, start=hex(start)):
                self.assertEqual(exe.read_field(tag, start, offset, 29, False), 29)
        for tag, start, offset in [
            ('[creature skill consume mp rate]', 0x8DBF55, 0x768),
            ('[creature skill charge time rate]', 0x8DBF8C, 0x770),
            ('[creature skill over charge time rate]', 0x8DBFC3, 0x778),
            ('[creature experience amount rate]', 0x8DBFFA, 0x780),
            ('[creature physical critical hit]', 0x8DC031, 0x788),
            ('[creature magical critical hit]', 0x8DC068, 0x790),
            ('[creature stuck]', 0x8DC09F, 0x798),
        ]:
            with self.subTest(tag=tag, start=hex(start)):
                self.assertAlmostEqual(exe.read_field(tag, start, offset, -10, True),
                                       -9.9 if offset < 0x788 else -9., places=5)
                self.assertAlmostEqual(exe.read_field(tag, start, offset, 5.35, True),
                                       5.3 if offset < 0x788 else 5., places=5)

    def test_catalog(self):
        """全量登记物品、槽段边界、装备生效及出战属性。"""
        subprocess.run(['cargo', 'test', '--offline', '-p', 'dnf-game', '--lib',
                        'creature_inventory'], cwd=ROOT, check=True)

    def test_database(self):
        """独立 MySQL 夹具核对同种宠物、穿脱、过期和重登。"""
        subprocess.run(['cargo', 'test', '--offline', '-p', 'dnf-server', '--bin',
                        'dnf-server', 'creature_inventory'], cwd=ROOT, check=True)


class CreatureMove(unittest.TestCase):
    """使用正式频道检查空间 7 的命令 19 及角色实例。"""
    setUp, tearDown = test_creature.CreatureSession.setUp, test_creature.CreatureSession.tearDown
    start, stop = test_creature.CreatureSession.start, test_creature.CreatureSession.stop
    peer, seed = test_creature.CreatureSession.peer, test_creature.CreatureSession.seed
    setup_items, recv = test_creature.CreatureSession.setup_items, test_creature.CreatureSession.recv

    def test_wear(self):
        """同种宠物切换、等级、颜色和落点校验都在真实频道上进行。"""
        self.setup_items([])
        ids = set()
        for slot, item, count in [(0, 63000, 1), (1, 63000, 1), (2, 63006, 1), (3, 63001, 1),
                                  (4, 63005, 1), (140, 63501, 1), (141, 64501, 1), (189, 24, 3)]:
            body = struct.pack('<I', item)
            if count > 1:
                body += struct.pack('<HI', 0xffff, count)
            self.p.send(0xfffd, body)
            creature = item in (63000, 63001)
            if creature:
                records = test_creature.pets(self.recv(105))
            self.assertEqual(self.p.receive(), (1, 0xfffd, b'\1'))
            additional = test_creature.CreatureSession.changed(self, slot, item)
            if creature:
                self.assertNotIn(additional, ids)
                ids.add(additional)
                self.assertEqual(set(records), ids)
            elif slot < 140 or slot >= 189:
                self.assertEqual(additional, count)
        self.p.send(0xfffd, struct.pack('<IHI', 63006, 0xffff, 2))
        self.assertEqual(self.p.receive(), (1, 0xfffd, b'\0'))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            def state():
                """角色数据库中宠物与装备真实占用的槽位、编号和 UID。"""
                return {(s, i): (n, uid) for s, i, n, uid in db.execute(
                    'SELECT space,slot,item_id,creature_uid FROM character_items WHERE space IN(3,7)')}

            def swap(dst, src, success=True):
                """先写目标再写来源。同栏可交换，跨段和边界外拒绝。"""
                before = state()
                old = before.get((7, dst), (0, 0))
                item = before[7, src]
                self.p.send(19, struct.pack('<BHIIBHII', 7, dst, old[0], 0, 7, src, item[0], self.check))
                if not success:
                    self.assertEqual(self.p.receive(), (1, 19, bytes([0, 21, 7, 7])))
                    self.assertEqual(state(), before)
                    return
                self.assertEqual(self.p.receive(), (1, 19, struct.pack('<BBHIBH', 1, 7, dst, 0, 7, src)))
                self.assertEqual(struct.unpack_from('<BHHI', self.recv(14)), (7, 2, dst, item[0]))
                after = state()
                self.assertEqual(after[7, dst], item)
                self.assertEqual(after.get((7, src), (0, 0)), old)

            def move(bag, worn, success=True, fed=False):
                """按服务器快照送出穿脱请求，核对 UPDATE_ITEM_LIST 和双 USERINFO。"""
                before = state()
                item, old = (before.get(slot, (0, 0)) for slot in [(7, bag), (3, worn)])
                self.p.send(19, struct.pack('<BHIIBHII', 7, bag, item[0], 1, 3, worn, old[0], self.check))
                if not success:
                    self.assertEqual(self.p.receive(), (1, 19, bytes([0, 21, 7, 3])))
                    self.assertEqual(state(), before)
                    return
                self.assertEqual(self.p.receive(), (1, 19, struct.pack('<BBHIBH', 1, 7, bag, 1, 3, worn)))
                body = self.recv(14)
                self.assertEqual(struct.unpack_from('<BHHI', body), (7, 1, bag, old[0] or 0xffffffff))
                if old[1]:
                    self.assertEqual(struct.unpack_from('<I', body, 9)[0], old[1])
                self.recv(2)
                self.recv(2)
                if fed:
                    count, food, left = struct.unpack('<BII', self.recv(188))
                    self.assertEqual((count, food), (1, 24))
                    self.assertTrue(0 < left <= 300)
                self.recv(21)
                after = state()
                self.assertEqual(after.get((3, worn), (0, 0)), item)
                self.assertEqual(after.get((7, bag), (0, 0)), old)

            self.assertNotEqual(state()[7, 0][1], state()[7, 1][1])
            swap(140, 0, False)
            swap(189, 140, False)
            swap(238, 189, False)
            swap(0, 1)
            swap(139, 4)
            swap(188, 140)
            swap(237, 189)
            swap(140, 188)
            move(2, 19, False)
            move(139, 19, False)
            move(140, 20, False)
            move(0, 19)
            move(140, 20, False)
            move(141, 22, False)
            # 仍在冷却中换回刚喂过的同种实例，只恢复该 UID 的效果，不重复发送冷却。
            uid = state()[3, 19][1]
            db.execute('UPDATE character_creatures SET stomach=50 WHERE creature_uid=?', (uid,))
            self.p.send(47, struct.pack('<HBI', 237, 7, self.check))
            self.assertEqual(self.p.receive(), (1, 47, struct.pack('<BHB', 1, 237, 7)))
            self.assertEqual(self.recv(103), struct.pack('<II', uid, 80))
            for op in (185, 188):
                self.assertIn(struct.pack('<I', 24), self.recv(op))
            self.assertEqual(struct.unpack_from('<BHHII', self.recv(14)), (7, 1, 237, 24, 2))
            move(1, 19)
            move(1, 19, fed=True)
            move(3, 19)
            move(141, 20, False)
            move(141, 22)
            move(140, 20)
            move(0, 19)
            move(141, 22)
            move(141, 22, False)


if __name__ == '__main__':
    unittest.main()
