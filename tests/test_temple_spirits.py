"""神殿外围两只领主召唤的精灵。原版回调与项目房间回放分开。"""
import struct
import subprocess
import unittest

from test_monster_slot_evidence import Constructors, ROOT, dispatch
from test_sky_dragon import scene

STALKER = 0xE33954
WISP = 0xE3405C


class TempleSpirits(unittest.TestCase):
    """原工厂、受击瞬移和命中异常调用均从本版本的虚表进入。"""

    def test_factory(self):
        """原始构造、更新、换状态、模式和命中通知。"""
        p = Constructors()
        for index, table, name, ctor, update, switch, hit, target in [
            (602, STALKER, 'CNStalker', '7bbd30', '828080', '82bc50', 0x8289E0, 0x50A220),
            (603, WISP, 'CNWisp', '7bbe30', '8289d0', '82bca0', 0x8248F0, 0x824970),
        ]:
            self.assertEqual(dispatch(p, index), [name, ctor, f'{table:x}', update, switch, '824f40'])
            self.assertEqual([p.read(table + n) for n in [0x268, 0x274, 0x6EC]], [hit, target, 0x82A200])

    def test_warp(self):
        """824970 保留真实 4A61A0 搜索，地图允许任意格，外部源与目标使用各自的虚表。"""
        p, actor, _, calls, stub = scene()
        other, table = 0x2020000, 0x2030000
        p.write(actor, WISP)
        p.write(other, table)
        stub(0x50A220, 3)
        for off, val in [(0x98, 500), (0x9C, 270), (0x2B4, other)]:
            p.write(table+off, table+0x1000+off*4)
            stub(table+0x1000+off*4, 0, val)
        stub(p.read(WISP+0x84), 3)
        stub(p.read(WISP+0xA0), 0, 40)
        stub(p.read(WISP+0xB8), 3, 1)
        for pc, off in [(p.read(WISP+0x98), 0), (0x4A8E70, 4), (0x92B830, 8)]:
            p.cpu.mem_write(pc, b'\xa1' + struct.pack('<I', actor+0x4800+off) + b'\xc3')
        for x, control, sample, expected in [(480, 1, 9, 550), (500, 1, 0, 450),
                                             (520, 1, 10, None), (520, 0, 0, None)]:
            for stuck in (0, 1):
                calls.clear()
                p.write(actor+0x4800, x, control, sample)
                p.call(p.read(WISP+0x274), actor, other, 0, stuck)
                self.assertEqual(calls[-1], (0x50A220, other, 0, stuck))
                movement = [v[1:] for v in calls if v[0] == p.read(WISP+0x84)]
                self.assertEqual(movement, [] if expected is None else [(expected, 270, 40)])

    def test_hit(self):
        """以 32 级来源执行两个 +268。分别隔离 4F98F0 和 4F9880 的返回值，记录 +424 的八个实参。"""
        p, actor, _, calls, stub = scene()
        other, table = 0x2020000, 0x2030000
        p.write(other, table)
        p.write(table+0x2C, table+0x102C)
        p.write(table+0x424, table+0x1424)
        stub(table+0x102C, 1, 1)
        stub(table+0x1424, 8)
        stub(p.read(WISP+0x1DC), 0, 32)
        stub(0x938730, 3, 321)
        stub(0x9388C0, 5)
        stub(0x507FA0, 3)
        p.cpu.mem_write(0xC5BA03, b'\xb8'+struct.pack('<I',other)+b'\xc3')
        for pc, off in [(0x4F98F0, 0), (0x4F9880, 0), (0x4A8E70, 4)]:
            p.cpu.mem_write(pc, b'\xa1'+struct.pack('<I',actor+0x4800+off)+b'\xc3')
        for vt, status, pct, level in [(STALKER, 4, 0x42C80000, 15), (WISP, 3, 0x41200000, 12)]:
            p.write(actor, vt)
            for gate, control, stuck in [(0, 1, 0), (1, 0, 0), (1, 1, 1), (1, 1, 0)]:
                calls.clear()
                p.write(actor+0x4800, gate, control)
                p.call(p.read(vt+0x268), actor, other, 0, stuck)
                self.assertEqual(calls[-1], (0x507FA0, other, 0, stuck))
                requests = [row[1:] for row in calls if row[0] == table+0x1424]
                self.assertEqual(len(requests), int(gate and (control or vt==STALKER)))
                if requests:
                    self.assertEqual(requests[0][:5], (status, pct, level+32, actor, 0))
                    self.assertIn((status, level, other), [row[1:4] for row in calls if row[0] in (0x938730, 0x9388C0)])

    def test_registration(self):
        """同类 211h 物件进出时实际调用 +6F8 的方向和次数，保留 82C430 二次通知。"""
        for table, index in [(STALKER, 602), (WISP, 603)]:
            p, actor, _, calls, stub = scene()
            other = 0x2020000
            p.write(actor, table)
            p.write(other, table)
            p.write(other+0x1D8, index)
            for pc, argc, value in [(p.read(table+0x2C), 1, 1), (p.read(table+0x400), 0, 0),
                                    (p.read(table+0x6F8), 1, 0), (0x4A5FE0, 1, 0), (0x505D10, 1, 0)]:
                stub(pc, argc, value)
            p.call(p.read(table+0x164), actor, other)
            p.call(p.read(table+0x168), actor, other)
            self.assertEqual([call[1] for call in calls if call[0] == p.read(table+0x6F8)],
                             [1, 1, 0] if table == STALKER else [1, 0])

    def test_reaction(self):
        """8269C0 修改攻击信息、4087E0 写描边、826AB0 还原，隔离底层数值字段的复制。"""
        p = Constructors()
        spirit = set()
        for line in (ROOT/'docs/pvf-script/evidence/monster-behavior.tsv').read_text('utf8').splitlines():
            row = line.split('\t')
            if row[0].isdigit():
                table = int(row[4], 16)
                if p.read(table+0x270) == 0x8269C0:
                    self.assertEqual((p.read(table+0x278),p.read(table+0x5D0)), (0x826AB0,0x8242C0))
                    spirit.add(int(row[0]))
        self.assertEqual(spirit, {600,601,602,603,610,1022,50069,50078,50098,50502,50507,
                                  55017,55018,55019,55020,60006,60007,60008,60009,60103,
                                  60112,60113,60115})
        for table in (STALKER, WISP):
            p, actor, _, _, stub = scene()
            source, attack, ani = 0x2020000, 0x2030000, 0x2040000
            p.write(actor, table)
            p.write(source, table)
            p.write(actor+0xD8, ani)
            stub(p.read(table+0x1A8), 0, attack)
            stub(0x4BA950, 3)
            for pc in (0x404540, 0x404590):
                p.cpu.mem_write(pc, bytes.fromhex('8b442404 8b00 8901 c20400'))
            for stuck, armor, frame, blocked in [(0,0,0,0), (1,0,0,0), (0,1,0,0), (0,0,1,0), (0,0,0,1)]:
                p.write(actor+0x4A0, armor)
                p.write(actor+0x4E0, blocked)
                p.write(actor+0x1AC, 0,0,0,0)
                p.write(ani+0x9C, ani+0x9C+(p.read(0x1164310)^frame))
                p.write(attack+0x118, 1)
                p.call(p.read(table+0x270), actor, source, 0, stuck)
                if stuck or armor or frame or blocked:
                    self.assertEqual(p.read(attack+0x118), 1)
                    self.assertEqual(p.read(actor+0x1AC), 0)
                else:
                    self.assertEqual(p.read(attack+0x118), 2)
                    self.assertEqual([p.read(actor+off) for off in (0x1AC,0x1B0,0x1B4,0x1B8)],
                                     [1,0xFFFF680C,0,1])
                    p.call(p.read(table+0x278), actor, source, 0, stuck)
                    self.assertEqual(p.read(attack+0x118), 1)

    def test_runtime(self):
        """真实召唤、草人、地图装备对照、声音及双端命中回放。"""
        subprocess.run(['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
                        'test', '--locked', '--offline', '-p', 'dnf-game', '--lib', '--',
                        'temple_spirit', 'temple_summon', 'underfoot_hit_feedback',
                        'noirpera_ador_decoy_'], cwd=ROOT, check=True)

    def test_client(self):
        """受击描边和普通霸体在两朝向的差分像素。"""
        subprocess.run(['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
                        'test', '--locked', '--offline', '-p', 'dnf-client', '--lib', '--',
                        'temple_spirit_outline_pixels', 'monster_armor_pixels'], cwd=ROOT, check=True)
