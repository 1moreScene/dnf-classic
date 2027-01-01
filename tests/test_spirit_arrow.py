"""执行 30570 的 +364、+194、+168 和 +268，核对与普通回旋镖不同的定向更新。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE

from audit_death_actions import registry, relative
from audit_skycastle_expellers import monster_rows
from reference_ani import parse
from reference_pvf import Archive
from test_sky_dragon import scene
from version_manifest import load_sources

VT, MONSTER = 0xD5B0FC, 0xE5FF0C
OWNER, TARGET, BODY, DATA = 0x2020000, 0x2030000, 0x2040000, 0x2050000


def arrow(active):
    """独立提供原物件基类、时钟、演员状态和绘制出口，保留 +8 和 4A6CE0 的纵深换算。"""
    m, obj, _, calls, stub = scene()
    m.write(obj + 0x208, DATA, DATA + 12)
    m.write(DATA, 20, 200, 200)
    stub(0x49C040, 2)
    m.cpu.mem_write(0xBC3B90, bytes.fromhex('8b01 c3'))
    m.call(0x5F1E10, obj, 30570, 0)
    assert m.read(obj) == VT
    assert [m.read(obj + i) for i in range(0x87C, 0x894, 4)] == [0, 20, 200, 200, 0, 0]
    m.write(OWNER, MONSTER)
    m.write(TARGET, MONSTER)
    m.write(DATA + 0x114, TARGET)
    stub(0x4AA360, 1)
    m.cpu.mem_write(0xC5BA03, b'\xb8' + struct.pack('<I', OWNER) + b'\xc3')
    stub(m.read(MONSTER + 0x5D8), 0, DATA + 0x100)
    stub(m.read(MONSTER + 0x68), 0, active)
    assert m.read(VT + 0x364) == 0x6C7670
    m.call(m.read(VT + 0x364), obj, OWNER)
    assert m.read(obj + 0x890) == (TARGET if active else 0)
    # +94 提供同一演员的 X、Y、Z。+98、+9C 和 +8 仍从真实虚表调用。
    for address in {m.read(VT + 0x94), m.read(MONSTER + 0x94)}:
        m.cpu.mem_write(address, bytes.fromhex('8b442404 8b848100070000 c20400'))
    m.write(obj + 0x700, 600, 180, 80)
    m.write(obj + 0xC8, BODY)
    m.write(BODY + 8, DATA + 0x200)
    m.write(DATA + 0x20C, DATA + 0x300)
    stub(DATA + 0x300, 2)
    stub(0x4AAE90)
    stub(0x4ADA00, 1)
    stub(0x4AA6D0, 3)
    stub(m.read(VT + 0x170), 1)
    # 在 51F090 截取登记实参，+8C 仍取原体位置。移除绘制对象的构造成本。
    m.write(obj + 0xF4, DATA + 0x400)
    m.write(DATA + 0x400, DATA + 0x500)
    m.cpu.mem_write(0x401E80, b'\xc3')
    m.cpu.hook_add(UC_HOOK_CODE, m.allocate, begin=0x401E80, end=0x401E80)
    m.cpu.mem_write(0xADADC0, bytes.fromhex('8bc1 c3'))
    stub(0xADB2F0, 1)
    stub(0x4A1690, 3)
    stub(0x51F090, 7)
    stub(m.read(0xD248F4 + 0x8C), 3)
    calls.clear()
    return m, obj, calls


class SpiritArrow(unittest.TestCase):
    """原版追踪时钟与裸 ANI 创建时钟独立。"""

    def test_placement_and_motion(self):
        """原档四张图的 1098、无速度 PTL、主体攻击框和 ETC 0 图形寿命。"""
        a = Archive.open(load_sources()['client'] / 'Script.pvf')
        maps = registry(a, 'map')
        for index, row in ((7011, 5), (7012, 7), (7013, 6), (7014, 8)):
            actors = list(monster_rows(a.read(maps[index]).decode('cp949', 'replace')))
            self.assertEqual(actors[row][0], 1098)
        mob = registry(a, 'monster')[1098]
        path = registry(a, 'passiveobject')[30570]
        ptl = a.read(relative(mob, 'particle/spirithunterarrow.ptl'))
        self.assertEqual(ptl.lower().splitlines(), [b'[life time]', b'2500', b'[landing type]', b'`[vanish]`'])
        obj = a.read(path).lower().decode('cp949').splitlines()
        d = obj.index('[int data]')
        self.assertEqual(list(map(int, obj[d + 1:d + 4])), [20, 200, 200])
        for tag, n, delay in (('[basic motion]', 2, 100), ('[etc motion]', 6, 30)):
            f = relative(path, obj[obj.index(tag) + 1].strip('`'))
            frames = parse(a.read(f))['frames']
            self.assertEqual(len(frames), n)
            self.assertEqual([p['value']['value'] for frame in frames
                              for p in frame['parameters'] if p['tag'] == '[DELAY]'], [delay] * n)
            for frame in frames:
                self.assertEqual([b['tag'] for b in frame['boxes']],
                                 ['[ATTACK BOX]'] if tag == '[basic motion]' else [])

    def test_steering(self):
        """行进方向不受发射者朝向限制。重合时两轴都取速度负值，移除目标后不再改向。"""
        for x, y, expected in ((400, 180, (-200, 0)), (600, 209, (0, 58)),
                               (600, 180, (-200, -200)), (700, 209, (141, 41))):
            m, obj, calls = arrow(True)
            m.write(TARGET + 0x700, x, y, 0)
            m.write(obj + 0x50, 200)
            m.call(m.read(VT + 0x194), obj)
            self.assertFalse(any(c[0] == DATA + 0x300 for c in calls))
            m.write(obj + 0x50, 201)
            m.call(m.read(VT + 0x194), obj)
            speeds = [(c[1], struct.unpack('<f', struct.pack('<I', c[2]))[0])
                      for c in calls if c[0] == DATA + 0x300]
            self.assertEqual(speeds, list(enumerate(expected)))
            self.assertEqual(m.read(obj + 0x88C), 201)
            m.call(m.read(VT + 0x168), obj, TARGET)
            self.assertEqual(m.read(obj + 0x890), 0)
            m.write(obj + 0x50, 402)
            calls.clear()
            m.call(m.read(VT + 0x194), obj)
            self.assertFalse(any(c[0] == DATA + 0x300 for c in calls))

    def test_trail_and_contact(self):
        """失去目标也保留 ETC 0 图形，命中时先请求 17h，随后把 STUCK 原样交回公共回调。"""
        m, obj, calls = arrow(False)
        for now, count in ((20, 0), (21, 1), (41, 1), (42, 2), (800, 3)):
            m.write(obj + 0x50, now)
            m.call(m.read(VT + 0x194), obj)
            self.assertEqual(calls.count((0xADB2F0, DATA + 0x500)), count)
            self.assertEqual(calls.count((m.read(0xD248F4 + 0x8C), 600, 180, 80)), count)
            self.assertEqual(len([c for c in calls if c[0] == 0x51F090]), count)
            self.assertFalse(any(c[0] == DATA + 0x300 for c in calls))
        for stuck in (0, 1):
            calls.clear()
            m.call(m.read(VT + 0x268), obj, TARGET, BODY, stuck)
            self.assertEqual(calls, [(m.read(VT + 0x170), 0), (0x4AA6D0, TARGET, BODY, stuck)])
