"""核对怪物投弹的工厂配对、落地等待以及 15h 先于 17h 的控制席分支。"""
import re
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP

from audit_death_actions import registry, relative
from reference_ani import parse
from reference_pvf import Archive
from test_monster_slot_evidence import Constructors
from test_sky_dragon import scene
from version_manifest import ROOT, load_sources, sha256

# 610710 实际调用地址。投掷物品的 61953C/619576 属于另外的投放入口。
PAIRS = (
    (8339, 8340, 0x6124EE, 0x612528),
    (8341, 8342, 0x612563, 0x61259D),
    (8343, 8344, 0x6125DC, 0x61266F),
    (8345, 8346, 0x6126AA, 0x6126E4),
    (30006, 30008, 0x616191, 0x6161CB),
    (30019, 30020, 0x616362, 0x61639C),
    (30023, 30024, 0x61644B, 0x616485),
    (30077, 30078, 0x616A29, 0x616A63),
    (30370, 30371, 0x617C50, 0x617C8A),
)


class KagelBomb(unittest.TestCase):
    """保留原分派和状态读写，隔离场景、动画切换与发包边界。"""

    def test_scripts(self):
        """核对原版 ACT、投射时限和每个落地动作的时长，不按子号臆造异常。"""
        source = load_sources()['client'] / 'Script.pvf'
        self.assertEqual(sha256(source), '5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230')
        pvf = Archive.open(source)
        obj = registry(pvf, 'passiveobject')
        mob = registry(pvf, 'monster')[61511]
        act = relative(mob, 'action/shootbomb.act')
        self.assertIn(b'action/shootbomb.act', pvf.read(mob).lower())
        action = pvf.read(act).lower().split()
        self.assertEqual([int(action[j + 1]) for j, token in enumerate(action) if token == b'[frame]'],
                         [4, 8, 12, 16])
        self.assertEqual([int(action[j + 1]) for j, token in enumerate(action) if token == b'[index]'],
                         [p for p, *_ in PAIRS[:4]])
        self.assertEqual(action.count(b'`../particle/junkbrick.ptl`'), 4)
        ptl = pvf.read(relative(act, '../particle/junkbrick.ptl')).lower()
        self.assertRegex(ptl, rb'\[life time\]\s*1500\s*\[landing type\]\s*`\[stop\]`')
        for parent, child, *_ in PAIRS:
            path = obj[parent]
            land = re.search(rb'\[etc motion\]\s*`([^`]+)', pvf.read(path).lower())[1]
            ani = parse(pvf.read(relative(path, land.decode())))
            self.assertEqual(sum(p['value']['value'] for frame in ani['frames']
                                 for p in frame['parameters'] if p['tag'] == '[DELAY]'), 1000)
        for (_, child, *_), status in zip(PAIRS, ('hold', 'sleep', 'stone', 'stun')):
            path = obj[child]
            attack = re.search(rb'\[attack info\]\s*`([^`]+)', pvf.read(path).lower())[1]
            data = pvf.read(relative(path, attack.decode())).lower().split()
            self.assertIn(f'`[{status}]`'.encode(), data)

    def test_factory(self):
        """弹体的第二个实参是子号，爆炸物件的第二个实参仍是普通创建参数。"""
        self.assertEqual(sha256(ROOT / 'raw-exe/DNF.exe'),
                         '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a')
        m = Constructors()
        m.cpu.hook_add(UC_HOOK_CODE, m.dispatch, begin=0x610710, end=0x61A03C)
        for parent, child, src, dest in PAIRS:
            for index, site, constructor, value in (
                (parent, src, 0x6047F0, child), (child, dest, 0x604860, 14),
            ):
                m.selected = None
                m.call(0x610710, 0, index, 14)
                self.assertEqual(m.selected, (site, constructor))
                sp = m.cpu.reg_read(UC_X86_REG_ESP)
                self.assertEqual((m.read(sp), m.read(sp + 4)), (index, value))
        for table, name, update in ((0xD8880C, 'CNKagelBomb', 0x6CB7F0),
                                    (0xD88BA4, 'CNKagelBombSub', 0x6CB990)):
            descriptor = m.read(m.read(table - 4) + 12)
            self.assertEqual(m.cpu.mem_read(descriptor + 8, 64).split(b'\0')[0],
                             f'.?AV{name}@@'.encode())
            self.assertEqual(m.read(table + 0x194), update)

    def test_landing(self):
        """6CB7F0 先检查 Z 和 ETC 0，终帧只允许控制者从仍存活的弹体发起一次创建。"""
        for controller, z, land, ended, removed in (
            (1, 12, 0, 0, 0), (1, 0, 0, 0, 0), (1, 0, 1, 0, 0),
            (0, 0, 1, 1, 0), (1, 0, 1, 1, 1), (1, 0, 1, 1, 0),
        ):
            m, obj, _, calls, stub = scene()
            vt, master, slots, motion, attack = 0xD8880C, 0x2020000, 0x2030000, 0x2040000, 0x2050000
            m.write(obj, vt)
            m.write(obj + 0x528, master)
            m.write(obj + 0x1BC, removed)
            m.write(obj + 0xF4, slots)
            m.write(slots, motion)
            m.write(motion + 0x168, ended * 0x20)
            m.write(attack + 0xEC, 1)
            change, destroy = m.read(vt + 0xFC), m.read(vt + 0x170)
            stub(0x4AAE90)
            stub(0x4A8E70, 0, controller)
            stub(0x403410, 2)
            stub(0x404540, 1)
            stub(change, 1)
            stub(destroy, 1)
            stub(0x4FA3A0, 12)
            m.cpu.mem_write(0x4FA3A5, b'\xc3')
            for offset, result in ((0x98, 320), (0x9C, 215), (0xA0, z), (0xCC, 0),
                                   (0x100, motion if land else motion + 0x200), (0x1A8, attack)):
                stub(m.read(vt + offset), 0, result)
            for _, child, *_ in PAIRS:
                m.call(0x6CB8A0, obj, child)
                calls.clear()
                m.call(m.read(vt + 0x194), obj)
                self.assertEqual(calls[0][0], 0x4AAE90)
                self.assertEqual((change, motion) in calls, not land and z <= 0)
                self.assertEqual(m.read(attack + 0xEC), int(bool(land or z > 0)))
                submits = [c for c in calls if c[0] in (0x4FA3A0, destroy)]
                self.assertEqual(submits, [
                    (0x4FA3A0, master, child, 0, 320, 215, 0, 0, 0, 0, 0, 0, 0), (destroy, 0)
                ] if controller and ended and not removed else [])
