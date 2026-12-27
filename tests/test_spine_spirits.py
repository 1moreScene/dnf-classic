"""第二脊椎的瑟冥特克、雷沃斯和龙头炮。核对普通候选、状态请求和条件变化。"""
import struct
import unittest
from ctypes import c_int32
from itertools import product
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESP
from audit_box_monsters import Archive, load_sources
from audit_monster_behavior import declarations
from audit_skycastle_expellers import registry
from monster_condition_callbacks import Conditions
from reference_ani import parse
import test_ai_scripts
from test_monster_control import OriginalMaster

TEMPLATES = {
    602: ('spirit/darkspirit', 0xe33954, 0x828080, 0x82bc50, 0x824f40),
    603: ('spirit/lightspirit', 0xe3405c, 0x8289d0, 0x82bca0, 0x824f40),
    270: ('vehicle/catapult', 0xe25994, 0x832860, 0x831900, 0x831540),
}


class SpineSelector(OriginalMaster):
    """复用 OriginalMaster 的 505800 隔离场景。保留 500DD0、条件虚函数和 50B660 整个入口。"""

    def __init__(self, pvf, index, template=None):
        """按实际动作数、延迟和 ANI 外框初始化，不向原槽写入额外概率或开关。"""
        super().__init__()
        name, vt, *addresses = template or TEMPLATES[index]
        assert [self.read(vt + i) for i in (0x194, 0x238, 0x60c)] == addresses
        mob = declarations(pvf.read('monster/' + name + '.mob'))
        motions = mob['[attack motion]'][0]
        kinds = list(map(int, mob['[attack kind]'][0]))
        self.rows, self.target, self.random = test_ai_scripts.AiScripts.attack_area(self, len(kinds) // 12)
        assert len(motions) <= len(kinds) // 12
        self.write(self.obj + 0x1b20, self.arr + 4 * len(motions))
        self.write(self.obj + 0x25b8, int(mob['[attack delay]'][0][0]))
        self.write(self.obj + 0x261c, -1, -1)
        for i in range(0, len(kinds), 12):
            row = self.rows + (i // 12) * 0x60
            self.write(row, kinds[i+3])
            for j, rate in enumerate(kinds[i:i+3]):
                self.cpu.mem_write(row + 8 + 8*j, struct.pack('<f', rate))
            for j, bound in enumerate(kinds[i+4:i+12]):
                self.write(row + 0x28 + 16*(j//2) - 8*(j%2), bound)
        for i, motion in enumerate(motions):
            if not motion:
                continue
            base = self.rows + 0x60 * i
            ani = pvf.read('monster/' + name.split('/')[0] + '/' + motion.lower())
            for frame in parse(ani)['frames']:
                for box in frame['boxes']:
                    if box['tag'] == '[ATTACK BOX]':
                        x, y, _, w, h, _ = box['value']['value']
                        for j, edge in enumerate([x+w, -x, -y, y+h]):
                            field = base + 0x28 + 16*j
                            self.write(field, max(edge, self.read(field)))
        for offset in (0x638, 0x6e0, 0x6e4, 0x6ac, 0x2a0, 0x62c, 0x6bc):
            self.write(self.table + offset, self.read(vt + offset))
        assert [self.read(vt + i) for i in (0x6ac, 0x62c, 0x6bc)] == [0x50b660, 0x505800, 0x504e30]
        assert self.read(vt + 0x638) == 0x500dd0 and self.read(vt + 0x2a0) == 0x4fc5b0
        self.cpu.mem_write(0x4a8e70, bytes.fromhex('b001 c3'))
        self.cpu.mem_write(0x4fc5b0, bytes.fromhex('c21400'))
        for pc in (0x505800, 0x4fc5b0, 0x50b7f1):
            self.cpu.hook_add(UC_HOOK_CODE, self.record, begin=pc, end=pc)

    def record(self, cpu, pc, size, user):
        """记录实际通过开关的原槽和 +2A0 收到的状态、参数向量。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if pc == 0x505800:
            self.checked.append(self.read(sp + 4))
        elif pc == 0x50b7f1:
            base = cpu.reg_read(UC_X86_REG_EBP)
            self.passed = [self.read(p) for p in range(self.read(base - 0x1c), self.read(base - 0x18), 4)]
        else:
            vector = self.read(sp + 8)
            start, end = self.read(vector + 4), self.read(vector + 8)
            self.requests.append((self.read(sp + 4), [self.read(p) for p in range(start, end, 4)]))

    def select(self, roll, dx=60, dy=0, right=True, flags=0x111):
        """时钟推进到上轮 50B660 自行安排的时刻，默认目标在两条攻击的共同范围内。"""
        self.checked, self.requests, self.passed = [], [], None
        self.write(self.obj + 0x2624, self.read(self.obj + 0x243c))
        self.write(self.target, self.table, 500 + (dx if right else -dx), 100 + dy, flags)
        self.write(self.obj + 24, int(right))
        self.write(self.random, roll)
        self.call(self.read(self.table + 0x6ac), self.obj)
        return self.checked, self.requests

    def candidates(self, dx, dy, roll, right, flags=0x111):
        """在最终随机数取余前读取真实候选数组。"""
        self.select(roll, dx, dy, right, flags)
        return self.passed


class SpineSpirits(unittest.TestCase):
    """将静态行、原生动态回调、单槽判定和普通候选放在同一份输入上核对。"""

    @classmethod
    def setUpClass(cls):
        """原版和安装档分别按 monster.lst 检索。"""
        cls.pvf = Archive.open(load_sources()['client'] / 'Script.pvf')
        cls.installed = Archive.open(test_ai_scripts.ROOT / 'dnf-client/Script.pvf')

    def test_tables(self):
        """两精灵各有两行。龙头炮仅两条动作，第三条全零攻击行仍保留。"""
        original, installed = (registry(p, 'monster') for p in (self.pvf, self.installed))
        for index, (name, *_) in TEMPLATES.items():
            path = 'monster/' + name + '.mob'
            self.assertEqual((original[index], installed[index]), (path, path))
            self.assertEqual(self.pvf.read(path), self.installed.read(path))
            mob = declarations(self.pvf.read(path))
            self.assertNotIn('[cooltime]', mob)
            for motion in mob['[attack motion]'][0]:
                ani = path.rsplit('/', 1)[0] + '/' + motion.lower()
                self.assertEqual(self.pvf.read(ani), self.installed.read(ani))
            expected = {
                602: [80, 0, 1, 1, 100, 0, 0, 0, 20, 0, 20, 0],
                603: [70, 0, 1, 1, 120, 0, 0, 0, 20, 0, 20, 0],
                270: [20, 0, 0, 1, 200, 0, 0, 0, 40, 0, 40, 0,
                      60, 0, 0, 1, 200, 0, 0, 0, 40, 0, 40, 0],
            }[index]
            self.assertEqual(list(map(int, mob['[attack kind]'][0])), expected + [0]*12)

    def test_conditions(self):
        """500DD0 先撤旧再写变化列。生命、同伴的初始与全部转移均不改两条攻击行。"""
        states = list(product([0, 2], [0, 1, 2]))
        for index, entry, offset, warlike in [(602, 0x824810, 0x2578, -50), (603, 0x824a50, 0x2579, 50)]:
            u = SpineSelector(self.pvf, index)
            self.assertEqual([u.read(u.table + i) for i in (0x6e0, 0x6e4)], [0x5f0cd0, entry])
            initial = u.cpu.mem_read(u.rows, 2 * 0x60)
            for old, new in product([(-1, -1), *states], states):
                if old == new:
                    continue
                u.write(u.obj + 0x261c, *old)
                after = [b if a != b else -2 for a, b in zip(old, new)]
                before = [a if a != b else -2 for a, b in zip(old, new)]
                u.call(u.read(u.table + 0x638), u.obj, *after, *before)
                self.assertEqual([u.read(u.obj + i) for i in (0x261c, 0x2620)], list(new))
                self.assertEqual(u.cpu.mem_read(u.obj + offset, 1), b'\x01')
                changed = after[0] == 0 or after == [2, 0]
                self.assertEqual(c_int32(u.read(u.obj + 0x25b4)).value, warlike if changed else 0)
                self.assertEqual(u.cpu.mem_read(u.rows, 2 * 0x60), initial, (index, old, new))
                self.assertEqual(u.select(0), ([0], [(8, [0])]), (index, old, new))
                # 即使绕开开关只检查范围与抽样，零概率的第二条也无法通过最小随机数。
                self.assertEqual(u.call(0x505800, u.obj, 1) & 255, 0)

    def test_spirit_boundaries(self):
        """目标宽 20 深 12。603 第一条 ANI 把前沿 120 扩展为 121。"""
        for index, front, chance in [(602, 100, 8000), (603, 121, 7000)]:
            u = SpineSelector(self.pvf, index)
            self.assertEqual(u.read(u.rows + 0x28), front)
            for right in (False, True):
                for dy in (-23, 23):
                    self.assertEqual(u.candidates(front+5, dy, chance-1, right), [0])
                    self.assertEqual(u.candidates(front+5, dy, chance, right), [])
                    self.assertEqual(u.candidates(front+6, dy, 0, right), [])
                for dy in (-24, 24):
                    self.assertEqual(u.candidates(front+5, dy, 0, right), [])
                self.assertEqual(u.candidates(60, 0, 99, right, 0x221), [0])
                self.assertEqual(u.candidates(60, 0, 100, right, 0x221), [])
            self.assertEqual(u.select(chance), ([0], []))

    def test_catapult(self):
        """270 实际枚举 0、1。双候选时按最后一次抽取选槽，另核对 831B30、831B70 的修正。"""
        u = SpineSelector(self.pvf, 270)
        for right in (False, True):
            for dy in (-43, 43):
                for roll, out in [(1999, [0, 1]), (2000, [1]), (5999, [1]), (6000, [])]:
                    self.assertEqual(u.candidates(205, dy, roll, right), out)
                self.assertEqual(u.candidates(206, dy, 0, right), [])
            for dy in (-44, 44):
                self.assertEqual(u.candidates(205, dy, 0, right), [])
        for roll in (0, 1):
            self.assertEqual(u.select(roll), ([0, 1], [(8, [roll])]))
        self.assertEqual(u.select(6000), ([0, 1], []))
        m = Conditions()
        m.write(m.obj + 0x2614, m.kinds + 3 * 0x60)
        for offset, pc, op in [(0x6e0, 0x831b30, '/'), (0x6e4, 0x831b70, '*')]:
            self.assertEqual(u.read(u.table + offset), pc)
            for hp, allies in product([-2, 0, 2], [-2, 0, 1, 2]):
                _, rates, switches, _ = m.execute(pc, hp, allies)
                self.assertFalse(switches)
                expected = [(0, 0, op, 0x40400000)] if hp == 0 or (hp, allies) == (2, 0) else []
                self.assertEqual([r[:4] for r in rates], expected)
