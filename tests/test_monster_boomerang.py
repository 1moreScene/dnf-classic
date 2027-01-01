"""隔离执行 30571 与 30411 的原构造、往返更新、附声和受击停用。"""
import re
import unittest

from unicorn import UC_HOOK_CODE

from audit_death_actions import registry, relative
from reference_ani import parse
from reference_pvf import Archive
from test_monster_slot_evidence import Constructors
from test_sky_dragon import scene
from version_manifest import load_sources, sha256

VT = 0xD54B8C
MASTER, FLOOR, PARTICLE, ANI = 0x2020000, 0x2030000, 0x2040000, 0x2050000


def construct(index, right=False, x=600):
    """保留 5F02D0 的基类后续指令和 PTL 虚表，隔离地图坐标读取、发声及注销。"""
    m, obj, _, calls, stub = scene()
    data = (500, 1) if index == 30571 else (300,)
    m.write(obj + 0x208, obj + 0x2000, obj + 0x2000 + 4 * len(data))
    m.write(obj + 0x2000, *data)
    stub(0x49C040, 2)
    m.call(0x5F02D0, obj, index, 0)
    assert m.read(obj) == VT
    m.write(obj + 0xD8, ANI)
    m.write(ANI + 0x158, 100)
    m.write(obj + 0xC8, FLOOR)
    m.write(FLOOR + 0x3C, int(right))
    m.write(FLOOR + 0x78, PARTICLE)
    m.write(PARTICLE, 0xD22D94)
    m.write(PARTICLE + 4 + 0x42, 1000)
    m.write(obj + 0x528, MASTER)
    m.write(MASTER, MASTER + 0x1000)
    m.write(MASTER + 0x1098, MASTER + 0x2000, MASTER + 0x2010)
    stub(MASTER + 0x2000, 0, 600)
    stub(MASTER + 0x2010, 0, 231)
    stub(m.read(VT + 0x98), 0, x)
    stub(0x4AAE90)
    stub(0x521C40, 2)
    stub(m.read(VT + 0x1AC))
    stub(m.read(VT + 0x170), 1)
    stub(m.read(VT + 0x118), 4)
    stub(m.read(VT + 0x11C), 1)
    calls.clear()
    return m, obj, calls, stub


class MonsterBoomerang(unittest.TestCase):
    """分别核对原档、工厂派发、+194 和 +274 的实际分支。"""

    def test_scripts(self):
        """1098 槽零是破甲箭，槽一才是武器攻击，不能按物件名补基础伤害。"""
        source = load_sources()['client'] / 'Script.pvf'
        self.assertEqual(sha256(source), '5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230')
        a = Archive.open(source)
        obj = registry(a, 'passiveobject')
        mob = registry(a, 'monster')[1098]
        throws = re.findall(rb'\[throw attack\](.*?)\[/throw attack\]', a.read(mob).lower(), re.S)
        for slot, (index, frame) in enumerate(((30570, 6), (30571, 2))):
            for tag, expected in (('attack index', slot), ('passive object index', index), ('throw frame', frame)):
                value = re.search(rb'`\[' + tag.encode() + rb'\]`\s*(\d+)', throws[slot])
                self.assertEqual(int(value[1]), expected)
        arrow = a.read(relative(obj[30570], 'attackinfo/darkelf_throw.atk')).lower()
        self.assertRegex(arrow, rb'\[damage\]\s*0\s')
        self.assertNotIn(b'[weapon damage apply]', arrow)
        self.assertRegex(arrow, rb'`\[armor break\]`\s*70\s*0\s*6000\s*2')
        for index, values in ((30411, [300]), (30571, [500, 1])):
            path = obj[index]
            raw = re.search(rb'\[int data\]([\d\s]+)', a.read(path).lower())
            self.assertEqual(list(map(int, raw[1].split())), values)
            attack = a.read(relative(path, 'attackinfo/boomerang.atk')).lower()
            self.assertRegex(attack, rb'\[weapon damage apply\]\s*1')
            ani = parse(a.read(relative(path, 'animation/boomerang.ani')))
            self.assertEqual(len(ani['frames']), 4)
            for frame in ani['frames']:
                self.assertEqual([b['tag'] for b in frame['boxes']], ['[ATTACK BOX]', '[DAMAGE BOX]'])

    def test_factory(self):
        """怪物回旋镖的两个调用地址共用 5F02D0，破甲箭另行分派。"""
        m = Constructors()
        m.cpu.hook_add(UC_HOOK_CODE, m.dispatch, begin=0x610710, end=0x61A03C)
        for index, site, ctor in ((30411, 0x6195B0, 0x5F02D0), (30571, 0x617BA1, 0x5F02D0),
                                  (30570, 0x617B67, 0x5F1E10)):
            m.selected = None
            m.call(0x610710, 0, index, 14)
            self.assertEqual(m.selected, (site, ctor))
        self.assertEqual([m.read(VT + offset) for offset in (0x168, 0x194, 0x1AC, 0x248, 0x268, 0x274)],
                         [0x6D24E0, 0x6D2320, 0x43E6F0, 0x4FED50, 0x4AA6D0, 0x5EFBE0])

    def test_interval(self):
        """主体时间到点清历史。跨越多段的更新每次只消费一段，两个声组同帧交接。"""
        for index, interval in ((30411, 300), (30571, 500)):
            m, obj, calls, stub = construct(index)
            self.assertEqual(m.read(obj + 0x880), interval)
            start, stop = m.read(VT + 0x118), m.read(VT + 0x11C)
            for n, (age, ticks) in enumerate(((interval - 1, 0), (interval, 1), (interval * 3, 2),
                                              (interval * 3, 3), (interval * 3, 3))):
                calls.clear()
                m.write(ANI + 0x54, 100 + age)
                m.call(m.read(VT + 0x194), obj)
                self.assertEqual(calls[0], (0x4AAE90,))
                self.assertEqual(m.read(obj + 0x87C), interval * ticks)
                self.assertEqual(calls.count((0x43E6F0,)), int(n in (1, 2, 3)))
                self.assertIn((0x521C40, 1, 231), calls)
                self.assertEqual([c for c in calls if c[0] in (start, stop)], [
                    (start, 0xDCE5D4, 0, 0, 0), (stop, 0), (start, 0xDCE5AC, 1, 0, 0)
                ] if n == 0 else [])
            stub(0x4ADA00, 1)
            m.call(m.read(VT + 0x168), obj, obj)
            self.assertEqual(calls[-1], (stop, 1))

    def test_return(self):
        """执行真实 +10 / +2C 读取，时间和横坐标都采用严格越界。"""
        for right in (False, True):
            for index, delta in ((30411, 1), (30571, -1), (30571, 0), (30571, 1)):
                m, obj, calls, _ = construct(index, right, 600 + (-delta if right else delta))
                for age in (1000, 1001):
                    calls.clear()
                    m.write(PARTICLE + 0x9C, age)
                    m.call(m.read(VT + 0x194), obj)
                    self.assertEqual((m.read(VT + 0x170), 0) in calls,
                                     index == 30571 and delta > 0 and age > 1000)

    def test_disarm(self):
        """受击正伤害资格走 4700D0，STUCK 不绕过关闭双框与停用，且不调用 +170。"""
        m, obj, calls, stub = construct(30571)
        attack = MASTER + 0x3000
        m.write(MASTER + 0x11A8, MASTER + 0x2020)
        stub(MASTER + 0x2020, 0, attack)
        stub(0x4AC520, 3)
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.cpu.mem_write(0x438B60, bytes.fromhex('d901 c3'))
        callbacks = [m.read(VT + offset) for offset in (0x2EC, 0x2F4, 0x64)]
        for pc in callbacks:
            stub(pc, 1)
        for weapon in (0, 1):
            m.write(attack + 0x1C, weapon)
            for stuck in (0, 1):
                calls.clear()
                m.call(m.read(VT + 0x274), obj, MASTER, 0, stuck)
                self.assertEqual(calls[0], (0x4AC520, MASTER, 0, stuck))
                self.assertEqual(calls[2:], [(pc, 0) for pc in callbacks] if weapon else [])
