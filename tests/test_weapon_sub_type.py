"""对照 Citris-60 装备实例写入、角色当前武器查询与 Rust 换装。"""
import re
import subprocess
import unittest
from pathlib import Path

from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EDI, UC_X86_REG_ESI
from reference_pvf import Archive
from reference_skill_exe import OriginalSkills

ROOT = Path(__file__).resolve().parents[1]
JOBS = (0xDF1844, 0xDF2044, 0xDF2844, 0xDF304C, 0xDF389C, 0xDF2844)


class WeaponSubType(unittest.TestCase):
    """原虚表和整数读写均用映像指令，容器、保护字段池和装备记录由夹具提供。"""

    def setUp(self):
        """原映像哈希由 OriginalSkills 的基类校验。"""
        m = self.m = OriginalSkills()
        self.record = m.allocate(0x100)
        self.gear = m.allocate(0x800)
        m.write_i(self.gear, 0xD29DFC)
        m.write_i(self.record + 0xA4, 9)
        m.protect(self.gear + 0x128, 0)

    def equip(self, kind):
        """从记录 +A8 执行原实例写入，再执行穿戴入口中按部位写指针的指令。"""
        m = self.m
        m.write_i(self.record + 0xA8, kind)
        m.cpu.reg_write(UC_X86_REG_EDI, self.record)
        m.cpu.reg_write(UC_X86_REG_ESI, self.gear)
        m.cpu.emu_start(0x46A144, 0x46A195)
        m.cpu.reg_write(UC_X86_REG_EAX, m.call(m.read_i(0xD29DFC + 0xF8), [], self.gear))
        m.cpu.reg_write(UC_X86_REG_EDI, m.actor)
        m.cpu.reg_write(UC_X86_REG_ESI, self.gear)
        m.cpu.emu_start(0x4C84AD, 0x4C84B6)

    def query(self, table, offset=0x644, args=()):
        """按原虚表取地址，保留 EAX 的有符号返回值。"""
        self.m.write_i(self.m.actor, table)
        return self.m.call(self.m.read_i(table + offset), args, self.m.actor)

    def test_virtual_dispatch(self):
        """空指针、默认件、子类零及越界整数各自独立，查表边界由消费者处理。"""
        m = self.m
        for table in (0xDF087C, 0xDF1044, *set(JOBS)):
            self.assertEqual(m.read_i(table + 0x644), 0x4DCBD0)
            m.write_i(m.actor + 0x1DD4, 0)
            self.assertEqual(self.query(table), -1)
            m.write_i(m.actor + 0x2BA8 + 9 * 4, self.gear)
            for kind in (-2, 0, 5, 99):
                self.equip(kind)
                self.assertEqual(self.query(table, 0x44C, [9]), 0)
                self.assertEqual(self.query(table), kind)

    def test_hit_info(self):
        """4E4140 经原虚表选择命中资料行；无实例和越界时由该消费者返回 5。"""
        m = self.m
        rows = m.allocate(6 * 0x58)
        m.write_i(m.actor, JOBS[0])
        m.write_i(m.actor + 0x2C1C, rows)
        m.write_i(m.actor + 0x2C20, rows + 6 * 0x58)
        self.assertEqual(m.call(0x4E4140, [], m.actor), 5)
        for kind in range(6):
            m.write_i(rows + kind * 0x58 + 0x10, 100 + kind)
            self.equip(kind)
            self.assertEqual(m.call(0x4E4140, [], m.actor), 100 + kind)
        for kind in (-1, 6):
            self.equip(kind)
            self.assertEqual(m.call(0x4E4140, [], m.actor), 5)

    def test_equipment_changes(self):
        """六职业原默认编号和 EQU 根字段独立取值，原损坏检查与子类型查询分开执行。"""
        result = subprocess.run(
            ['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game', '--lib',
             'weapon_sub_type_transitions', '--', '--nocapture', '--test-threads=1'],
            cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True, encoding='utf8')
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        paths = {int(k): 'equipment/' + v.lower() for k, v in re.findall(
            r'(\d+)\s+`([^`]+)`', pvf.read('equipment/equipment.lst').decode('utf-8-sig'))}
        m = self.m
        seen = set()
        for row in re.findall(r'weapon \(([\d, -]+)\)', result.stdout):
            job, item, durability, actual, stat_item = map(int, row.split(','))
            default = m.call(0x4DABF0, [job, 9])
            raw = pvf.read(paths[item or default])
            kind = int(re.search(rb'(?im)^\[sub type\]\s+(-?\d+)', raw)[1])
            with self.subTest(job=job, item=item, durability=durability):
                self.equip(kind)
                m.write_i(m.actor + 0x2BA8 + 9 * 4, 0 if item else self.gear)
                if item:
                    m.protect(self.gear + 0x130, int(re.search(rb'(?im)^\[durability\]\s+(\d+)', raw)[1]))
                    m.protect(self.gear + 0x700, durability)
                    broken = m.call(m.read_i(0xD29DFC + 0x118), [], self.gear)
                    self.assertEqual(broken, int(durability == 0))
                self.assertEqual(stat_item, item if item and durability else default)
                self.assertEqual(self.query(JOBS[job]), actual)
                seen.add((job, kind if item else None, durability))
        expected = {(job, None, 0) for job in range(6)}
        for job in range(6):
            kinds = (0, 1, 2, 3, 5) if job in (0, 1) else range(5)
            expected.update((job, kind, d) for kind in kinds for d in (0, 1))
        self.assertEqual(seen, expected)


if __name__ == '__main__':
    unittest.main()
