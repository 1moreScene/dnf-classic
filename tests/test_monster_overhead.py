"""隔离执行 Citris-60 的精英抽取和头顶文字入口，与 Rust 共用原指令样本。"""
import json
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP
from test_monster_health import FIXTURE, OriginalHealth

SAMPLES = FIXTURE.with_name('monster-overhead.json')


def selection(level, seed, declared, elements):
    """保留 926B40 和 929270 的原分派、去重和扣点，BD3C60 以项目同版本序列供数。"""
    s = OriginalHealth()
    state = seed

    def random_value(cpu, address, size, user):
        """模拟独立房间种子，记录原指令实际消耗的随机数。"""
        nonlocal state
        state = (state * 0x343fd + 0x269ec3) & 0xffffffff
        cpu.reg_write(UC_X86_REG_EAX, (state >> 16) & 0x7fff)

    s.cpu.mem_write(0xbd3c60, b'\xc3')
    s.cpu.hook_add(UC_HOOK_CODE, random_value, begin=0xbd3c60, end=0xbd3c60)
    s.write(s.mob+0xa14, s.rows, s.rows + 4*len(elements))
    s.write(s.rows, *elements)
    element = s.call(0x926b40, 0, s.mob, seed)
    s.write(s.rows, *declared)
    s.write(s.tmp+4, s.rows, s.rows + 4*len(declared))
    out = s.rows + 0x100
    s.write(s.obj+0x26f4, out, out, out+28*4)
    s.execute(0x929270, s.stop, s.tmp, level, seed, s.obj+0x26f0)
    codes = [s.read(p) for p in range(out, s.read(s.obj+0x26f8), 4)]
    return dict(level=level, seed=seed, declared=declared, elements=elements, element=element, codes=codes)


def monster_types():
    """逐字节执行 5C672B 和 5C673E 调用的两个公共函数，按 AL 读取布尔结果。"""
    s = OriginalHealth()
    groups = {}
    for site, entry, group in [(0x5c672b, 0x422dc0, "boss"), (0x5c673e, 0x4a9920, "champion")]:
        assert s.cpu.mem_read(site, 1) == b'\xe8'
        assert (site + 5 + s.read(site+1)) & 0xffffffff == entry
        groups[group] = []
        for kind in range(256):
            s.write(s.obj+0x2268, kind)
            if s.call(entry, s.obj) & 0xff:
                groups[group].append(kind)
    return groups


def property_table():
    """按 8EB641 的低字节索引读取 28 个原始 UTF-16 声明及编号。"""
    s = OriginalHealth()
    result = []
    for index in range(28):
        code = s.read(0xe97dd0 + 4 * index)
        address = s.read(0xfed0d0 + 4 * (code & 0xff))
        name = s.cpu.mem_read(address, 64).decode("utf-16le").split("\0")[0]
        result.append([name, code])
    return result


def samples():
    """覆盖低级、扣点边界、同组互斥、空表与显式属性顺序。"""
    return [selection(level, seed, [], []) for level, seed in
            [(1, 0), (5, 1), (6, 1), (16, 7), (31, 42), (55, 200), (60, 95), (60, 0xffffffff)]] + [
        selection(60, 3, [0x3000f, 0x3000f, 0x20013, 0x3001b, 0x40011], [1, 1, 0, 4]),
        selection(60, 0, [0x2fd14, 0x2fd15, 0x3fe09, 0x3fe0a, 0x2ff02, 0x2ff03], []),
        selection(1, 15, [0x10012, 0x2000d], []),
    ]


def overhead(index, kind, codes=(), hidden=False, table=0xdfc77c, team=100):
    """仅替代文本格式化、词条和图形接口，保留原怪物虚表、颜色优先级及行距。"""
    s = OriginalHealth()
    s.write(s.obj, table)
    s.field(s.obj+0x2134, int(hidden))
    s.write(s.obj+0x15c, 64)
    s.write(s.obj+0x1d8, index)
    s.write(s.obj+0x2268, kind)
    s.write(s.obj+0x47c, team)
    if team == 0:
        # +368 的等级取值边界，其余虚表项保留真实入口。
        s.write(table+0x368, s.tmp+0x300)
        s.cpu.mem_write(s.tmp+0x300, b'\xb8' + struct.pack('<I', s.attr) + bytes.fromhex('c20400'))
        s.field(s.attr, 31)
    s.write(s.obj+0x26f4, s.rows, s.rows+4*len(codes))
    s.write(s.rows, *codes)
    s.write(0x10dc134, s.world)
    s.write(s.world, 0xdfc77c)
    s.write(s.world+0x47c, 0)
    s.write(0x116a524, s.tmp)
    vtable = s.tmp + 0x100
    s.write(s.tmp, vtable)
    draw = s.tmp + 0x200
    s.write(vtable+0x4c, draw+16, draw+32, draw)
    lines = []

    def boundary(cpu, address, size, user):
        """用编号代替字符串指针，姓名记零，记录图形接口的四个实参。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == 0x401cd0:
            s.write(s.read(sp+4), 1)
        elif address == draw:
            x, y, color, value = struct.unpack('<iiII', cpu.mem_read(sp+4, 16))
            lines.append((x, y, color, value if value < 0x10000 else 0))

    for addr, code in [(0xb30c10, 'c3'), (0x401cd0, 'c3'), (0xb2eb90, '8b442404 c3'),
                       (draw, 'c21000'), (draw+16, 'c20400'), (draw+32, 'c3')]:
        s.cpu.mem_write(addr, bytes.fromhex(code))
    for addr in [0x401cd0, draw]:
        s.cpu.hook_add(UC_HOOK_CODE, boundary, begin=addr, end=addr)
    s.cpu.reg_write(UC_X86_REG_ECX, s.obj)
    s.execute(s.read(table+0x574), s.stop, 320, 320)
    return lines


class MonsterOverhead(unittest.TestCase):
    """按原版实际输出验证编号表、生成结果和头顶文字。"""

    def test_types(self):
        """公共精英和领主接口包含 APC，头顶和技能保留各自的调用顺序。"""
        self.assertEqual(monster_types(), json.loads(SAMPLES.read_text())['types'])

    def test_selection(self):
        """核对原指令样本和两份属性编号表。"""
        data = json.loads(SAMPLES.read_text())
        self.assertEqual(samples(), data['samples'])
        self.assertEqual(property_table(), data['properties'])
        s = OriginalHealth()
        self.assertEqual(s.cpu.mem_read(0xe97dd0, 112), s.cpu.mem_read(0xea3158, 112))

    def test_names(self):
        """模板区间闭合，类型覆盖绿名，伪装与骑士虚表不显示通用名称。"""
        for index in (49999, 51001, 55999, 60001):
            self.assertEqual(overhead(index, 0), [])
        for index in (50000, 51000, 56000, 60000):
            self.assertEqual(overhead(index, 0), [(245, 226, 0xff1eff96, 0)])
        self.assertEqual(overhead(50006, 0, team=0), [(245, 226, 0xffffe700, 0)])
        self.assertEqual(overhead(50006, 3), [(245, 226, 0xfff000ff, 0)])
        self.assertEqual(overhead(50006, 1, hidden=True), [])
        self.assertEqual(overhead(50064, 0, table=0xe6fa54), [])

    def test_properties(self):
        """白色属性从下向上，隐藏的复活条目仍然占用一行。"""
        for kind, color in [(1, 0xffff6bb3), (2, 0xfff000ff)]:
            self.assertEqual(overhead(50006, kind, [0x3000f, 0x20013, 0x3001b, 0x10012]),
                             [(245, 226, color, 0), (245, 211, 0xffffffff, 1588),
                              (245, 181, 0xffffffff, 4756), (245, 166, 0xffffffff, 1591)])
