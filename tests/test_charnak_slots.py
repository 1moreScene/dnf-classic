"""斯顿雪域原档未自然进入的攻击。隔离原指令和房间回放分别检查。"""
import hashlib
import struct
import unittest
from pathlib import Path

from test_monster_control import OriginalMaster

ROOT = Path(__file__).resolve().parents[1]


class CharnakOriginal(unittest.TestCase):
    """保留原树选择、比较运算和状态遍历，只为变量容器和活动对象提供测试数据。"""

    def setUp(self):
        """在 542D10 使用一组真实节点布局。53DFC0 只返回对应节点的第一个操作数。"""
        self.assertEqual(hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                         '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a')
        u = self.u = OriginalMaster()
        self.node = 0x2060000
        self.ai = 0x2061000
        u.write(self.ai, u.obj)
        u.cpu.mem_write(0x53dfc0, bytes.fromhex('8bc1 c20400'))
        # 542730、542790 的返回值分别是当前值、最大值。
        for entry, address in ((0x542730, self.ai + 8), (0x542790, self.ai + 12)):
            u.cpu.mem_write(entry, b'\xd9\x05' + struct.pack('<I', address) + bytes.fromhex('c20400'))

    def node_at(self, offset, operation, variable, operand, yes, no, alternate=0):
        """+8、+C 保存两侧返回号，+10、+14 的子树优先，+44 负数表示不导入。"""
        u, p = self.u, self.node + offset
        u.write(p, 0xd2f5bc)
        u.write(p + 4, self.ai, no, yes, alternate, 0, operation, variable)
        u.cpu.mem_write(p + 0x38, struct.pack('<f', operand))
        u.write(p + 0x44, -1)

    def test_hp(self):
        """运行 542D10、542830、542BC0。利库仅在上一道门失败后才会读下一道门。"""
        u = self.u
        for i, threshold in enumerate((80, 50, 30)):
            self.node_at(i * 0x80, 10, 2, threshold, 2 + i, -1,
                         self.node + (i + 1) * 0x80 if i < 2 else 0)
        for hp in range(101):
            u.cpu.mem_write(self.ai + 8, struct.pack('<ff', hp, 100))
            for i, limit in enumerate((80, 50, 30)):
                self.assertEqual(u.call(0x542d10, self.node + i * 0x80),
                                 i + 2 if hp <= limit else 0xffffffff, hp)

    def test_active_status(self):
        """13 和 22 经不同入口共用 53A600。逐一启用 18 个槽，另测全部为空。"""
        u = self.u
        status, table = 0x2062000, 0x2063000
        u.write(u.table + 0x430, table + 0x100)
        # +430 按实参取对象指针，+8 取活动字节。原循环自行决定跳过的下标。
        u.cpu.mem_write(table + 0x100, bytes.fromhex('8b442404 8b848100010000 c20400'))
        u.write(table + 8, table + 0x200)
        u.cpu.mem_write(table + 0x200, bytes.fromhex('8a4104 c3'))
        u.write(status, table, 1)
        u.write(self.ai + 8, 0x3f800000)
        u.write(self.node + 0x48, u.obj)
        for op, variable in ((27, 13), (28, 22)):
            for active in range(-1, 18):
                u.write(u.obj + 0x100, *(status if j == active else 0 for j in range(18)))
                for selector in (2, 12, 13, 18, 19):
                    self.node_at(0, op, variable, selector, 1, 0)
                    expected = active >= 0 and (active == selector or selector == 19 or
                                                (selector == 18 and active not in (12, 13)))
                    self.assertEqual(u.call(0x542d10, self.node), expected, (op, active, selector))

    def test_stone_object(self):
        """石化和骑士反伤复用 48011。直接读取两个创建调用点的实参，固定相同的来源和伤害。"""
        from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
                                       UC_X86_REG_EDX, UC_X86_REG_ESI, UC_X86_REG_ESP)
        u, cpu = self.u, self.u.cpu

        def arguments(start, call):
            """保留完整的入栈次序，在调用 4FA3A0 之前取归属、编号、数值、坐标和保持受击动作标志。"""
            cpu.reg_write(UC_X86_REG_ESP, u.stack)
            cpu.emu_start(start, call, count=55)
            sp = cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual(sp, u.stack - 12 * 4)
            return [u.read(sp + 4 * i) for i in range(7)]

        cpu.reg_write(UC_X86_REG_EBX, self.node)
        u.write(self.node + 0x34, u.obj)
        cpu.reg_write(UC_X86_REG_EDI, 123)
        self.assertEqual(arguments(0x527fc5, 0x527fdf), [u.obj, 48011, 123, 0, 0, 0, 1])

        # 骑士分支生成的攻击编号先存进列表。这里提供相同编号的列表节点和目标的三个坐标读取器。
        cpu.emu_start(0x8123ac, 0x8123b1, count=1)
        u.write(self.node + 0xc, cpu.reg_read(UC_X86_REG_EDX))
        for i, value in enumerate((300, 190, 10)):
            entry = self.ai + 0x100 + i * 16
            u.write(u.table + 0x98 + i * 4, entry)
            cpu.mem_write(entry, b'\xb8' + struct.pack('<I', value) + b'\xc3')
        cpu.reg_write(UC_X86_REG_EDI, u.obj)
        cpu.reg_write(UC_X86_REG_ESI, u.obj)
        cpu.reg_write(UC_X86_REG_EBP, self.ai + 0x400)
        u.write(self.ai + 0x400 - 0x18, 123)
        self.assertEqual(arguments(0x81251c, 0x812550), [u.obj, 48011, 123, 300, 190, 10, 1])

    def test_attack_number(self):
        """对照状态 8 的动作序号与 546354 传给 5427F0 的攻击技能。后者经真实变量 39 比较。"""
        from unicorn.x86_const import UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP
        u = self.u
        cpu = u.cpu
        u.write(self.ai, u.obj)
        # 原 4C1523 使用 EDI=-1 初始化，4CA328 等正常状态转换也传入 -1。
        u.call(0x4bbca0, u.obj, -1)
        for motion, requested in ((6, 6), (0, 0), (1, 1)):
            u.write(u.obj + 0x20dc, motion)
            cpu.reg_write(UC_X86_REG_EDI, self.ai)
            cpu.reg_write(UC_X86_REG_ESI, self.node)
            cpu.reg_write(UC_X86_REG_ESP, u.stack)
            cpu.emu_start(0x546354, 0x546366, count=20)
            self.assertEqual(u.read(u.stack - 12), 39)
            val = u.read(u.stack - 8)
            self.assertEqual(val, 0xbf800000)
            self.node_at(0, 4, 39, requested, 1, 0)
            u.write(self.ai + 8, val)
            self.assertEqual(u.call(0x542d10, self.node), 0)
            u.cpu.mem_write(self.ai + 8, struct.pack('<f', requested))
            self.assertEqual(u.call(0x542d10, self.node), 1)

    def test_skill_writers(self):
        """复查 4BBCA0 的直接调用和 +4D4 间接调用。普通状态切换的实参是负一。"""
        import re
        from exe_disasm import load_pe
        raw, base, sections, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        _, _, rva, size, start = next(s for s in sections if s[0].rstrip(b'\0') == b'.text')
        code = raw[start:start + size]
        calls = {base + rva + m.start() for m in re.finditer(rb'[\xe8\xe9](?=....)', code, re.S)
                 if base + rva + m.start() + 5 + struct.unpack_from('<i', code, m.start() + 1)[0] == 0x4bbca0}
        ordinary = {addr for addr in calls if 0x4ca000 <= addr < 0x4cc000}
        self.assertEqual(len(ordinary), 13)
        self.assertEqual(calls - ordinary, {0x4d9ad7, 0x4e9dd1})
        for va in ordinary:
            end = offset(va)
            self.assertRegex(raw[end-12:end], rb'\x6a\xff\x8b\xce(?:\xc6\x45[\x10\x14]\x00){0,2}\Z')
        indirect = {base + rva + m.start() for m in re.finditer(
            rb'\xff[\x90-\x97\xa0-\xa7]\xd4\x04\x00\x00', code)}
        self.assertEqual(indirect, {0x46e477, 0x945c54})

    def test_slot_bounds(self):
        """7AC45B 检查 0x60 字节一项的表，负返回值不能落入第零项。"""
        u = self.u
        for size in (3, 5, 6, 7, 8, 9, 12, 27):
            u.write(u.obj + 0x2610, self.ai, self.ai + 0x60 * size)
            for slot in range(-3, size + 1):
                self.assertEqual(u.call(0x7abbc0, u.obj, slot) & 0xff, 0 <= slot < size)

    def test_cast_completion(self):
        """布万加 7 在当前 ACT 读条。模拟等于和不等于两种指针，核对 +184 是否被调用。"""
        from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_ESP
        u = self.u
        u.write(self.node + 0x7c, u.obj)
        u.write(u.table + 0x110, self.ai + 0x80)
        u.write(u.table + 0x184, self.ai + 0x100)
        u.cpu.mem_write(self.ai + 0x80, bytes.fromhex('8b811c010000 c3'))
        u.cpu.mem_write(self.ai + 0x100, bytes.fromhex('ff4120 c21000'))
        for current in (self.node, self.node + 0x400):
            u.write(u.obj + 0x11c, current)
            u.write(u.obj + 0x20, 0)
            u.cpu.reg_write(UC_X86_REG_ESI, self.node)
            u.cpu.reg_write(UC_X86_REG_ESP, u.stack)
            u.cpu.emu_start(0xae7aad, 0xae7add, count=60)
            self.assertEqual(u.read(u.obj + 0x20), current != self.node)

    def test_death_sound(self):
        """保留原 BEB950 的权重选择和 BEA140 的查空结果。缺第三项不重抽。"""
        from audit_charnak import load_sources, registered_tags
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EIP,
                                       UC_X86_REG_ESI, UC_X86_REG_ESP)
        db = registered_tags((load_sources()['client'] / 'audio.xml').read_bytes())
        group = db['R_SLOTUR_DIE']
        self.assertEqual([child.attrib['TAG'] in db for child in group], [True, True, False])
        self.assertEqual(db['ESIL_DIE'].attrib['FILE'].split('\\')[-1], 'empty_sound')
        for key in ('R_RIKU_ATK', 'SKASA_MEET', 'WINDSHIELD', 'TREBUCHET', 'R_BOMB_HITT', 'R_STICK_HIT'):
            self.assertNotIn(key, db)
        u, cpu = self.u, self.u.cpu
        u.write(self.node + 0x3c, self.ai, self.ai + len(group) * 4)
        u.write(self.ai, *(int(child.attrib['PROB']) for child in group))
        cpu.mem_write(0xc5d24c, b'\xa1' + struct.pack('<I', self.ai + 0x40) + b'\xc3')
        for roll in range(100):
            u.write(self.ai + 0x40, roll)
            cpu.reg_write(UC_X86_REG_ECX, self.node)
            cpu.reg_write(UC_X86_REG_ESP, u.stack)
            cpu.emu_start(0xbeb950, 0xbeb9dc, count=300)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0xbeb9dc)
            self.assertEqual(cpu.reg_read(UC_X86_REG_ESI), int(roll >= 34) + int(roll >= 67))
        cpu.reg_write(UC_X86_REG_EAX, 0)
        cpu.emu_start(0xbea13e, 0xbea1c7, count=2)
        self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0xbea1c7)


class CharnakSlotRecords(unittest.TestCase):
    """原虚表、原槽、脚本边与合并后的记录逐一对应。"""

    def test_coverage(self):
        """重跑 7C22C0 和登记表读取。分片变更时同时核查普通与任务两种房型。"""
        import csv
        from audit_charnak_slots import check, conclusions, TABLE, EVIDENCE
        parts = sorted(EVIDENCE.glob('charnak-*-slots.tsv'))
        self.assertEqual(conclusions(parts), conclusions([TABLE]))
        self.assertEqual(check(), {'已验证': 71, '原版未使用': 45})
        with TABLE.open(encoding='utf8') as table:
            rows = list(csv.DictReader(table, delimiter='\t'))
        # 这些槽虽然有引用，但调用条件矛盾、缺主动画、技能号不符或前置动作不可达。
        indirect = {(61705, 3), (61705, 4), (61705, 6), (61705, 7), (56701, 1),
                    (56702, 1), (56702, 2), (56452, 8), (61806, 8), (61456, 22), (61456, 23)}
        self.assertEqual({(int(row['编号']), int(row['原槽'])) for row in rows
                          if row['结论'] == '原版未使用' and row['RTTI'] == 'CNAIMonster'
                          and row['AI与ACT直接来源'] != '无'}, indirect)
        self.assertEqual({(int(row['编号']), int(row['原槽'])) for row in rows
                          if row['结论'] == '已验证' and row['初始启用'] == '否'}, {(1013, 3), (55010, 3)})


if __name__ == '__main__':
    unittest.main()
