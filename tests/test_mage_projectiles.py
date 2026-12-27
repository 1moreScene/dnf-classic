"""本地 Citris-60 的施放、对象分派及实际伤害/缩放写入。"""
from pathlib import Path
import json
import re
import unittest
from unittest.mock import patch

import reference_mage_exe as casting
from reference_mage_objects_exe import elemental_parameters
from reference_physics_exe import OriginalPhysics
from reference_skill_exe import OriginalSkills


class MageProjectiles(unittest.TestCase):
    """施法向量和攻击值直接执行 x86，工厂与 vtable 单独核对入口。"""

    def test_missile_columns(self):
        """74E81E、74E9B9、74EA95 使用同一蓄力 WORD。替换列查询，区分原表数值恰好相等的两端。"""
        import struct
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_ESP
        m = casting.OriginalGameWindows()
        actor, table, doc, levels, static = [m.manager + i * 0x1000 for i in range(1, 6)]
        m.write(actor, table)
        m.write(table + 0x1DC, m.stop)
        m.cpu.mem_write(m.stop, bytes.fromhex('31c0c3'))
        for addr, base, args in ((0x562690, levels, 32), (0x562760, levels, 24), (0x562570, static, 8)):
            m.cpu.mem_write(addr, bytes.fromhex('8b4424048b0485') + struct.pack('<IBH', base, 0xC2, args))
        m.write(levels, 72, 100, 700, 900, 65, 91)
        m.write(static + 16, 70, 77)
        for charge, expected in [(0, (700, -28, 65, 70)), (500, (800, -14, 78, 70)),
                                 (999, (899, -1, 90, 70)), (1000, (900, 0, 91, 77))]:
            base = m.stack - 0x100
            m.write(base - 0x28, charge)
            for reg, value in ((UC_X86_REG_ESI, actor), (UC_X86_REG_EAX, doc),
                               (UC_X86_REG_EBP, base), (UC_X86_REG_ESP, m.stack - 0x1000)):
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(0x74E81E, 0x74E884, count=200)
            m.cpu.emu_start(0x74E9B9, 0x74EA80, count=300)
            fixed = m.cpu.reg_read(UC_X86_REG_EAX)
            bonus = struct.unpack('<i', m.cpu.mem_read(base + 16, 4))[0]
            m.cpu.emu_start(0x74EA95, 0x74EAAB, count=50)
            self.assertEqual((m.read(doc + 0x59), bonus, fixed, m.cpu.reg_read(UC_X86_REG_EAX)), expected)

    def test_casting(self):
        """保留原施放向量生产和提交，分别提供瞬发与读条所需的外部查询值。"""
        names = {16: 'launchfrosthead', 18: 'launchblackcat', 28: 'disenchant', 41: 'mpregenrateup'}
        expected = {
            16: [600, 3, 4, 4, 1000, 1000, -1, 800],
            18: [600, 0, 4, 4, 1000, 1000, -1, 800],
            28: [500, 2, 4, 4],
            41: [600, 3, 4, 4, 1000, 1000, 450, 0],
        }
        with patch.dict(casting.SPELLS, names, clear=True):
            rows = casting.casting_arguments()
        for row in rows:
            if row['state'] == 0:
                skill, output = row['skill'], row['output']
                self.assertEqual(output['state'], 10)
                self.assertEqual(output['priority'], 1)
                self.assertEqual(output['arguments'], [0, 0, skill, row['prepare'], *expected[skill]])

    def test_dispatch(self):
        """验证跳转表、构造调用、实际虚表、元素组和五段时长，防止错用同名 OBJ。"""
        m = OriginalPhysics()
        for index, case, constructor in ((23009, 0x614C31, 0x5F48B0),
                                         (23011, 0x614CA5, 0x5F50C0),
                                         (23026, 0x614FD3, 0x5EEDC0)):
            self.assertEqual(m.read_i(0x61ACF8 + (index - 23002) * 4), case)
            call = case + 0x26
            self.assertEqual(m.cpu.mem_read(call, 1), b'\xe8')
            self.assertEqual(call + 5 + m.read_i(call + 1), constructor)
        for write, table, methods in (
            (0x5F48E7, 0xD640FC, {0x168: 0x69AC60, 0x194: 0x69AA70, 0x268: 0x69A7F0, 0x374: 0x69A050}),
            (0x5F50F7, 0xD64BC4, {0x194: 0x699A00, 0x374: 0x699610}),
        ):
            self.assertEqual(m.read_i(write + 2), table)
            self.assertEqual([m.read_i(table + i) for i in (0x210, 0x214)], [0x43E430, 0x43E430])
            for offset, method in methods.items():
                self.assertEqual(m.read_i(table + offset), method)
        self.assertEqual([m.read_i(0xDDBDB8 + 4 * i) for i in (16, 18)], [1, 2])
        self.assertEqual([m.read_i(0xDC61D4 + 4 * i) for i in range(5)], [80, 0, 340, 0, 80])

    def test_weapon_costs(self):
        """逐武器传入 CHR 原倍率，用 5631F0 和 563460 核对法师与元素师技能一级 MP 和冷却。"""
        m = OriginalSkills()
        archive = casting.Archive.open(Path(__file__).resolve().parents[1] / 'dnf-client/Script.pvf')
        mage = archive.read('character/mage/mage.chr').decode('cp949')
        rates = list(map(float, re.search(r'\[weapon skill info\]([^\[]*)', mage)[1].split()))
        chain = dict(job=3, mode=0, slots=[dict(equipment=[], appendage=[]) for _ in range(23)], ai=None)
        for skill, name, spear, normal, staff in (
            (11, 'magicmissile', (9, 474), (10, 500), (11, 550)),
            (15, 'launchjol', (15, 949), (16, 1000), (17, 1100)),
            (16, 'launchfrosthead', (15, 949), (16, 1000), (17, 1100)),
            (17, 'launchfluorescent', (15, 1899), (16, 2000), (17, 2200)),
            (18, 'launchblackcat', (20, 1424), (22, 1500), (24, 1650)),
            (26, 'void', (52, 5699), (55, 6000), (60, 6600)),
            (31, 'sunburst', (28, 4749), (30, 5000), (33, 5500)),
            (58, 'blackhole', (132, 28499), (140, 30000), (154, 33000)),
        ):
            text = archive.read(f'skill/mage/{name}.skl').decode('cp949')
            self.assertRegex(text, r'\[weapon effect type\]\s*`\[magical\]`')
            data = dict(weapon_effect_type='Magical', command_cool_time_reduction=0, command_mp_reduction=0,
                        consume_mp=[int(re.search(r'\[consume MP\]\s*(\d+)', text)[1])],
                        cool_time=[int(re.search(r'\[cool time\]\s*(\d+)', text)[1])],
                        static_data=[], level_info=[], consume_items=[])
            for weapon, expected in enumerate([spear, normal, normal, staff, normal]):
                owner = dict(skill_mp_multiplier=1, cool_time_multiplier=1, chain=chain,
                             weapon_multipliers=rates[weapon * 4:weapon * 4 + 4])
                row = m.skill_case(dict(index=skill, level=1, data=data, command_advantage=False, owner=owner,
                                        reads=[], now_ms=0, duration_ms=0, clocks=[], consume_maximum=2))
                self.assertEqual((row['mp'], row['cool_time']), expected, (skill, weapon))

    def test_damage_and_scale(self):
        """先截断插值，再归一固定伤害。主附 ANI 需要获得相同的单精度缩放实参。"""
        evidence = Path(__file__).resolve().parents[1] / 'docs/pvf-script/evidence/mage-projectiles.json'
        original = json.loads(evidence.read_text(encoding='utf8'))
        for path, address, bonus, fixed in (
            ('launchfrosthead', 0x69A050, [-25, -25, 31, 31, 87, 88], 19.680850982666016),
            ('launchblackcat', 0x699610, [-40, -40, 4, 5, 49, 50], 20.0),
        ):
            rows = elemental_parameters(path, address)
            self.assertEqual(rows, original[path])
            self.assertEqual(len(rows), 18)
            self.assertEqual([row['bonus'] for row in rows[:6]], bonus)
            self.assertEqual(rows[5]['fixed'], fixed)
            for row in rows:
                body, layer = row['scales']
                self.assertEqual(body, layer)
                self.assertGreater(body, 0)

    def test_full_frost_statuses(self):
        """执行 69A3AB..69A7B8，满蓄前不可提前改写减速或冰冻，三个等级均需保留取整顺序。"""
        statuses = []
        elemental_parameters('launchfrosthead', 0x69A050, statuses)
        self.assertEqual([row for row in statuses if row[1] == 1000], [
            (1, 1000, [[0, 100., 11, 2000], [1, 10., 11, 1500]], [15, 5]),
            (10, 1000, [[0, 100., 29, 2000], [1, 14.699999809265137, 29, 1737]], [22, 7]),
            (20, 1000, [[0, 100., 49, 2000], [1, 20., 49, 2000]], [30, 10]),
        ])
        self.assertTrue(all(not active and not args for _, f, active, args in statuses if f < 1000))


if __name__ == '__main__':
    unittest.main()
