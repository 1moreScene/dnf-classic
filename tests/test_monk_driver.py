"""同版 EXE 的意念驱动个人属性、额外动作表和组合精通门槛。"""
import re
import struct
import unittest
from pathlib import Path

from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI,
    UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_ani import parse
from reference_pvf import Archive
from reference_skill_exe import OriginalSkills

ROOT = Path(__file__).resolve().parents[1]


class MonkDriver(unittest.TestCase):
    """保留原 562570、562450、原武器位与职业动作选择，仅替换资源索引最终解引用。"""

    @classmethod
    def setUpClass(cls):
        """读取本地脚本表，静态值连同装备、附加修正一并交给映像执行。"""
        cls.pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')

    def setUp(self):
        """用空的动作、攻击容器返回实际访问的下标。"""
        m = self.m = OriginalSkills()
        m.write_i(m.actor + 0x3350, 1)
        m.write_i(m.actor + 0x42c, m.actor)
        m.write_i(m.actor + 0x430, m.actor + 39 * 456)
        m.write_i(m.actor_table + 0x3b0, m.code + 0x9000)
        for at in (m.code + 0x9000, 0x537990):
            m.cpu.mem_write(at, bytes.fromhex('8b442404 c20400'))

    def prepare_skill(self, skill, name, extra=0):
        """原技能接口返回脚本容器。经实际 23 槽查询，分别为装备和附加提供两行独立修正。"""
        m = self.m
        raw = self.pvf.read(f'skill/priest/{name}.skl')
        columns = list(map(int, re.search(rb'\[static data\]\s+([\s\d-]+)\[/', raw)[1].split()))
        m.protect(m.skill + 8, skill)
        m.write_vector(m.skill + 0x22c, columns, 8, m.protect)
        slots = [dict(equipment=[], appendage=[]) for _ in range(23)]
        if extra:
            for i, source in enumerate(('equipment', 'appendage')):
                slots[9][source].append(dict(job=4, skill=skill, index=0, operation=0,
                    amount=extra + i, source='StaticData', mode=14))
            columns[0] += extra * 2 + 1
        m.configure_owner(dict(chain=dict(job=4, mode=4, slots=slots, ai=None),
            skill_mp_multiplier=1., weapon_multipliers=[1.] * 4, cool_time_multiplier=1.))
        m.write_i(m.actor_table + 0x6a0, m.code + 0x9100)
        m.cpu.mem_write(m.code + 0x9100, b'\xb8' + struct.pack('<I', m.skill) + bytes.fromhex('c20400'))
        return columns

    def test_detached_attacks(self):
        """额外动作前两击复用，攻击资料五份分开，续段窗口四项，跳拳受 +333C 独立控制。"""
        m = self.m
        self.assertEqual([m.call(0x75b5c0, [i], m.actor) for i in range(5)], [41, 41, 42, 43, 44])
        self.assertEqual([m.call(0x75b1a0, [i], m.actor) for i in range(6)], [34, 35, 36, 37, 38, 0])
        self.assertEqual([m.call(0x75b650, [i], m.actor) for i in range(4)], [2, 2, 4, 3])
        m.write_i(m.actor + 0x1b14, 1234)
        for hand, body, attack in [(1, 1234, m.actor + 0x1be8), (0, 0, 0)]:
            m.write_i(m.actor + 0x333c, hand)
            self.assertEqual(m.call(0x7aadc0, [], m.actor), body)
            self.assertEqual(m.call(0x7aade0, [], m.actor), attack)

    def test_fifth_step(self):
        """第五拳到主体第 1 帧才读取当下输入，只有控制者会调用 +4B0。"""
        m = self.m
        body = m.allocate(0x200)
        m.write_i(m.actor + 0xd8, body)
        m.write_i(m.actor_table + 0x668, m.code + 0x9500)
        m.write_i(m.actor_table + 0xcc, m.code + 0x9600)
        m.cpu.mem_write(m.code + 0x9600, bytes.fromhex('b8 01000000 c3'))
        held = m.allocate(8)
        m.cpu.mem_write(0x4a8e70, b'\xa1' + struct.pack('<I', held) + b'\xc3')
        m.cpu.mem_write(m.code + 0x9500, b'\xa1' + struct.pack('<I', held + 4) + bytes.fromhex('c20400'))
        for frame, local, direction, speed, acceleration in [
            (0, 1, 1, None, None), (1, 0, 1, None, None),
            (1, 1, 4, 500, -8000), (1, 1, 1, 900, -8000), (1, 1, 0, 0, 0),
        ]:
            m.write_i(body + 0xf8, frame)
            m.write_i(held, local)
            m.write_i(held + 4, direction)
            m.cpu.reg_write(UC_X86_REG_ESI, m.actor)
            m.cpu.reg_write(UC_X86_REG_EBP, 0x200f000)
            m.cpu.reg_write(UC_X86_REG_ESP, 0x200ee00)
            end = 0x76209b if not frame else 0x762094 if not local else 0x762057
            m.cpu.emu_start(0x761fb5, end, count=100)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
            sp = m.cpu.reg_read(UC_X86_REG_ESP)
            if speed is None:
                self.assertEqual(sp, 0x200ee00)
            else:
                self.assertEqual(struct.unpack('<6i', m.cpu.mem_read(sp, 24)),
                                 (0, speed, speed, 0, acceleration, 1))

    def test_combination(self):
        """由原映像读取有效等级与带修正的门槛，核对达标前一等级及达标当级。"""
        m = self.m
        threshold = self.prepare_skill(17, 'combinationmastery', extra=1)[0]
        m.write_i(m.actor_table + 0x670, m.code + 0x9200)
        m.cpu.mem_write(m.code + 0x9200, bytes.fromhex('8b8100300000 c20400'))
        for level, count in [(threshold - 1, 3), (threshold, 4)]:
            m.write_i(m.actor + 0x3000, level)
            self.assertEqual(m.call(0x7579a0, [], m.actor), count)

    def test_technical_passive(self):
        """复跑 7798D3，使用同一缓存检查清行、原等级列写入、自身挂接和零级撤销。"""
        m = self.m
        self.prepare_skill(14, 'technicalmastery')
        raw = self.pvf.read('skill/priest/technicalmastery.skl')
        effect = m.allocate(0x100)
        m.write_i(m.actor + 0x39d4, effect)
        m.write_i(effect, 0xd20144)
        stack = 0x200ee00

        def column(at, values):
            """562690 使用列向量，每列按等级写入脚本中的原始数据。"""
            m.write_vector(at, values, 8, m.protect)

        def begin(level):
            """从职业分派已经取到有效等级处进入，保留当前演员和其附加缓存。"""
            for reg, value in [(UC_X86_REG_ESI, m.actor), (UC_X86_REG_EDI, level), (UC_X86_REG_EBX, 14),
                               (UC_X86_REG_EBP, 0x200f000), (UC_X86_REG_ESP, stack)]:
                m.cpu.reg_write(reg, value)

        rows = []
        scripts = raw.split(b'[pvp]')
        self.assertEqual(len(scripts), 2)
        for mode, script in zip((0, 4), scripts):
            width, *values = map(int, re.search(rb'\[level info\]\s+([\s\d-]+)\[/', script)[1].split())
            columns = [values[i::width] for i in range(width)]
            m.write_vector(m.skill + 0x23c, columns, 16, column)
            for add in (0, 7):
                # configure_owner 只装入非空槽。换场景仍复用附加实例，独立清除上一轮的穿戴输入。
                m.cpu.mem_write(0x20c5000, bytes(23 * 4))
                slots = [dict(equipment=[], appendage=[]) for _ in range(23)]
                if add:
                    slots[9]['equipment'].append(dict(job=4, skill=14, index=0, operation=0,
                        amount=add, source='LevelInfo', mode=14))
                m.configure_owner(dict(chain=dict(job=4, mode=mode, slots=slots, ai=None),
                    skill_mp_multiplier=1., weapon_multipliers=[1.] * 4, cool_time_multiplier=1.))
                for level, value in enumerate(columns[0], 1):
                    begin(level)
                    m.cpu.emu_start(0x7798d3, 0x779938, count=1000)
                    self.assertEqual(m.cpu.reg_read(UC_X86_REG_ECX), effect)
                    # +9C 执行空容器清理，再走原 562690 和修正器。+98 的分配器留在隔离边界外。
                    m.cpu.emu_start(0x779938, 0x77997b, count=100000)
                    self.assertEqual(m.cpu.reg_read(UC_X86_REG_ECX), effect)
                    row = struct.unpack('<IIf', m.cpu.mem_read(stack - 12, 12))
                    self.assertEqual(row, (11, 0, value + add))
                    rows.append(row)
                    m.cpu.reg_write(UC_X86_REG_ESP, stack)
                    m.cpu.emu_start(0x779981, 0x779995, count=1000)
                    self.assertEqual(m.cpu.reg_read(UC_X86_REG_ECX), effect)
                    self.assertEqual(struct.unpack('<IIiiiii', m.cpu.mem_read(stack - 28, 28)),
                                     (m.actor, m.actor, 0, 0, 0, -1, 0))
        for attached in (0, 1):
            begin(0)
            m.cpu.mem_write(effect + 0x50, bytes([attached]))
            end = 0x77a175 if attached else 0x77a17a
            m.cpu.emu_start(0x7798d3, end, count=1000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
            if attached:
                self.assertEqual(struct.unpack('<I', m.cpu.mem_read(stack - 4, 4))[0], effect)
        self.technical_speeds(effect, rows)

    def technical_speeds(self, effect, rows):
        """将 +98 实参按原布局交给 5B0470、46F2F0 及 4C8EB0，验证两次单精度写回和最终截断。"""
        from exe_disasm import load_pe
        m = self.m
        raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        # 这一段有原 46F2F0 写入，恢复被共用技能探针隔离的浮点读取端。
        m.cpu.mem_write(0x438b60, raw[offset(0x438b60):offset(0x438b67)])
        record = m.allocate(24)
        m.write_i(effect + 0x74, record)
        m.write_i(effect + 0x78, record + 24)

        def single(number):
            """对应 x87 向原单精度字段的写回。"""
            return struct.unpack('<f', struct.pack('<f', number))[0]

        def bits(number):
            """用浮点位模式初始化原字段。"""
            return struct.unpack('<I', struct.pack('<f', number))[0]

        def consume(kind, percent, value, base, initial):
            """同一能力向量分别进入攻速、移动、施放三种原属性消费者。"""
            source, at = {10: (2, 0x238), 11: (1, 0x228), 12: (4, 0x248)}[kind]
            m.protect(record, kind)
            m.protect(record + 8, percent)
            m.protect(record + 16, bits(value))
            m.protect(m.attributes + at, base)
            m.protect(m.attributes + at + 8, bits(initial))
            m.call(0x5b0470, [m.attributes], effect)
            expected = single(single(initial) + single(value * single(0.01 if percent else 0.001)))
            self.assertEqual(m.call(0x438b60, [], m.attributes + at + 8, True), expected)
            self.assertEqual(m.call(0x4c8eb0, [source], m.actor), max(1, int(base * expected)))

        # 780 来自本地回归角色未学技巧精通的速度，1.04 用于区分两次写回和合并取整。
        for base, initial in [(1, 1.), (780, 1.), (780, 1.04), (923, 1.)]:
            for row in rows:
                consume(*row, base, initial)
        for kind in (10, 11, 12):
            for percent in (0, 1):
                for value in (-35., 60., 73.5):
                    consume(kind, percent, value, 780, 1.04)

    def test_owner_attributes(self):
        """在每条 +98 分派前抓取种类、百分比位和实际单精度，验证个人属性不消耗武器等级列。"""
        m = self.m
        columns = self.prepare_skill(13, 'willdriver', extra=5)
        effect = m.allocate(0x100)
        m.write_i(m.actor + 0x3490, effect)
        m.write_i(effect, 0xd20144)
        m.cpu.reg_write(UC_X86_REG_ESI, m.actor)
        m.cpu.reg_write(UC_X86_REG_EBX, 0)
        m.cpu.reg_write(UC_X86_REG_EBP, 0x200f000)
        m.cpu.reg_write(UC_X86_REG_ESP, 0x200ee00)
        start = 0x75e31f
        for end, kind, percent, expected in [
            (0x75e352, 10, 0, columns[0]), (0x75e386, 11, 0, columns[1]),
            (0x75e3c0, 8, 1, columns[2] * 0.1),
        ]:
            m.cpu.emu_start(start, end, count=100000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_ECX), effect)
            sp = m.cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual(struct.unpack('<IIf', m.cpu.mem_read(sp, 12)), (kind, percent, expected))
            m.cpu.reg_write(UC_X86_REG_ESP, sp + 12)
            start = end + 6

    def test_battle_aura_boxes(self):
        """执行 75B6A0 与 AD8030，以每帧两套浮点保护字段核实框的四个扩展方向。"""
        m = self.m
        ani, frames, boxes = m.allocate(0x200), m.allocate(2 * 0x8c), m.allocate(3 * 0x30)
        m.write_i(ani + 0x60, frames)
        m.write_i(ani + 0x64, frames + 2 * 0x8c)
        for frame, start, length in ((frames, boxes, 1), (frames + 0x8c, boxes + 0x30, 2)):
            m.write_i(frame + 0x38, start)
            m.write_i(frame + 0x3c, start + length * 0x30)
        for index in range(3):
            for axis, value in enumerate((15, -12, 31, 84, 24, 59)):
                raw = struct.unpack('<I', struct.pack('<f', value + index))[0]
                m.protect(boxes + index * 0x30 + axis * 8, raw)
        m.call(0x75b6a0, [ani, 7, 5, 13, 17], m.actor)
        for index in range(3):
            for axis, value in enumerate((15, -17, 14, 91, 34, 89)):
                raw = m.call(0x402180, [], boxes + index * 0x30 + axis * 8)
                self.assertEqual(struct.unpack('<f', struct.pack('<i', raw))[0], value + index)

    def test_weapon_packets(self):
        """从原 EQU 子类型走 4DCBD0、757D93 和原技能接口，核对离手换装时 24002 的六字节。"""
        m = self.m
        columns = self.prepare_skill(13, 'willdriver')
        paths = {int(k): "equipment/" + v.lower() for k, v in re.findall(
            r'(\d+)\s+`([^`]+)`', self.pvf.read('equipment/equipment.lst').decode('utf-8-sig'))}
        raw = self.pvf.read('skill/priest/willdriver.skl')
        level = list(map(int, re.search(rb'\[level info\]\s+([\s\d-]+)\[/', raw)[1].split()))
        self.assertEqual(level[0], len(level) - 1)
        m.protect(m.skill + 0x31c, 1)
        m.write_vector(m.skill + 0x23c, level[1:], 16,
                       lambda dst, n: m.write_vector(dst, [n], 8, m.protect))
        m.write_i(m.actor_table + 0x644, m.read_i(0xdf389c + 0x644))
        m.write_i(m.actor_table + 0x670, m.code + 0x9400)
        m.cpu.mem_write(m.code + 0x9400, bytes.fromhex('b8 01000000 c20400'))
        gear, packet = m.allocate(0x800), m.allocate(6)
        m.write_i(gear, 0xd29dfc)
        m.write_i(gear + 0x124, 9)
        m.write_i(m.actor + 0x1dd4, gear)
        m.write_i(0xfc5cb0, packet)
        m.write_i(0xfc5cac, 6)
        default = m.call(0x4dabf0, [4, 9])
        self.assertEqual(default, 35000)
        pvp_raw = raw.split(b'[pvp]')[1].split(b'[/pvp]')[0]
        arena = list(map(int, re.search(rb'\[static data\]\s+([\s\d-]+)\[/', pvp_raw)[1].split()))
        for pvp, static in [(False, columns), (True, arena)]:
            m.write_vector(m.skill + 0x22c, static, 8, m.protect)
            for item in (default, 35001, 35300, 35600, 35900, 36200):
                equ = self.pvf.read(paths[item])
                kind = int(re.search(rb'(?im)^\[sub type\]\s+(-?\d+)', equ)[1])
                m.protect(gear + 0x128, kind)
                boost = 7 if pvp else 0
                if pvp:
                    slots = [dict(equipment=[], appendage=[]) for _ in range(23)]
                    for source, extra in (("equipment", 3), ("appendage", 4)):
                        slots[9][source].append(dict(job=4, skill=13, index=kind, operation=0,
                            amount=extra, source="LevelInfo", mode=14))
                    m.configure_owner(dict(chain=dict(job=4, mode=4, slots=slots, ai=None),
                        skill_mp_multiplier=1., weapon_multipliers=[1.] * 4, cool_time_multiplier=1.))
                for phase, x, y in ((0, 37, 7), (1, 70, 0)):
                    m.write_i(m.actor + 0x333c, 1 - phase)
                    m.write_i(m.actor + 0x348c, phase)
                    m.cpu.reg_write(UC_X86_REG_ESI, m.actor)
                    m.cpu.reg_write(UC_X86_REG_EBP, 0x200f000)
                    m.cpu.reg_write(UC_X86_REG_ESP, 0x200ee00)
                    m.write_i(0x200f008, x)
                    m.write_i(0x200f00c, y)
                    m.cpu.emu_start(0x757d93, 0x757f07, count=100000)
                    self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x757f07)
                    sp = m.cpu.reg_read(UC_X86_REG_ESP)
                    self.assertEqual(struct.unpack('<13I', m.cpu.mem_read(sp, 52)),
                                     (24002, static[3], 0, 0, x, y, 0, 4, 0, 6, packet, 0, 0))
                    self.assertEqual(struct.unpack('<BBHH', m.cpu.mem_read(packet, 6)),
                                     (phase, kind, level[kind + 1] + boost, static[4]), item)

    def test_unchanged_attachment(self):
        """原 +333C 同态分支直接退出。换装只有离手且部位 9 才进入卸层，不改 +3490。"""
        m = self.m
        gear, change = m.allocate(0x800), m.allocate(0x100)
        m.write_i(gear, 0xd29dfc)
        m.write_i(m.actor + 0x3490, change)
        for hand in (0, 1):
            m.write_i(m.actor + 0x333c, hand)
            m.cpu.reg_write(UC_X86_REG_EBP, 0x200f000)
            m.cpu.reg_write(UC_X86_REG_ESP, 0x200ee00)
            m.write_i(0x200f008, hand)
            m.cpu.reg_write(UC_X86_REG_ECX, m.actor)
            m.cpu.emu_start(0x75e0cb, 0x75e3ff, count=30)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x75e3ff)
            for slot in [8, 9]:
                m.write_i(gear + 0x124, slot)
                m.cpu.reg_write(UC_X86_REG_EBX, m.actor)
                m.cpu.reg_write(UC_X86_REG_ESI, gear)
                m.cpu.reg_write(UC_X86_REG_ESP, 0x200ee00)
                end = 0x75e480 if hand == 0 and slot == 9 else 0x75e57a
                m.cpu.emu_start(0x75e452, end, count=100)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
                self.assertEqual(m.read_i(m.actor + 0x3490), change)

    def test_career_spectrum(self):
        """执行 +18C 的后置分派，核对成长二且离手才把转职 EQU 交给 +358。"""
        m = self.m
        gear = m.allocate(0x900)
        m.write_i(m.actor + 0x2c04, gear)
        self.assertEqual(m.read_i(0xdf389c + 0x18c), 0x75a780)
        m.write_i(m.actor_table + 0x358, m.read_i(0xdf389c + 0x358))
        for grow in (0, 1, 2, 3):
            for hand in (0, 1):
                m.write_i(m.actor + 0x2418, grow)
                m.write_i(m.actor + 0x333c, hand)
                m.cpu.reg_write(UC_X86_REG_ESI, m.actor)
                m.cpu.reg_write(UC_X86_REG_ESP, 0x200ee00)
                end = 0x4cd0f0 if grow == 2 and hand == 0 else 0x75a85c
                m.cpu.emu_start(0x75a92a, end, count=30)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
                if end == 0x4cd0f0:
                    self.assertEqual(m.read_i(m.cpu.reg_read(UC_X86_REG_ESP) + 4), gear)
                    self.assertEqual(m.cpu.reg_read(UC_X86_REG_ECX), m.actor)

    def test_transition(self):
        """执行切图的模式判断与两处重置分派，核对普通房和塔的首层、后续层。"""
        m = self.m
        manager, mode, floor = m.allocate(0x100), m.allocate(0x200), m.allocate(0x200)
        m.write_i(0x108bdd8, manager)
        m.write_i(manager + 0x28, mode)
        m.write_i(manager + 0x48, floor)
        m.write_i(m.actor, m.actor_table)
        m.write_i(m.actor_table + 0x35c, m.read_i(0xdf389c + 0x35c))
        self.assertEqual(m.read_i(m.actor_table + 0x35c), 0x75e770)
        m.cpu.mem_write(m.code + 0x9300, bytes.fromhex('31c0 c3'))
        for method in (0x400, 0x240, 0x41c):
            m.write_i(m.actor_table + method, m.code + 0x9300)
        for kind, level, end, params in [
            (3, 1, 0x550826, ()), (10, 1, 0x75e770, (2, 0, 1)), (10, 2, 0x75e770, (0, 1, 1)),
        ]:
            m.protect(floor + 0x130, level)
            m.write_i(mode + 0x1dc, kind)
            m.cpu.reg_write(UC_X86_REG_ESI, m.actor)
            m.cpu.reg_write(UC_X86_REG_ESP, 0x200ee00)
            m.cpu.emu_start(0x550730, end, count=1000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
            sp = m.cpu.reg_read(UC_X86_REG_ESP)
            if params:
                self.assertEqual(struct.unpack('<III', m.cpu.mem_read(sp + 4, 12)), params)
            else:
                self.assertEqual(sp, 0x200ee00)

    def test_no_previous_field(self):
        """75BA10 返回空时，原 761391 仍请求在前方 70 重插，7613F1 仍能回收。"""
        m = self.m
        for start, end, params in [(0x761391, 0x757d80, (70, 0)), (0x7613f1, 0x75e0b0, (1,))]:
            m.cpu.reg_write(UC_X86_REG_EAX, 0)
            m.cpu.reg_write(UC_X86_REG_EDI, 0)
            m.cpu.reg_write(UC_X86_REG_ESI, m.actor)
            m.cpu.reg_write(UC_X86_REG_ESP, 0x200ee00)
            m.cpu.emu_start(start, end, count=20)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
            sp = m.cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual(tuple(m.read_i(sp + 4 * (i + 1)) for i in range(len(params))), params)

    def test_driver_weapon_motion_frame(self):
        """6B40B1、6B3FD0 两段分别取一次和两次末帧。保留原 AD8030 核对源和目标指针。"""
        m = self.m

        def vector(count):
            """按 AD8030 的 +60、+64 和 8Ch 步长构造独立动作向量。"""
            clip, first = m.allocate(0x170), m.allocate(count * 0x8c)
            m.write_i(clip + 0x60, first)
            m.write_i(clip + 0x64, first + count * 0x8c)
            return clip, first

        lay = self.pvf.read('equipment/character/priest.lay').decode('utf-8-sig').lower()
        motion = lay.split('[etc motion]')[1].split('[/etc motion]')[0].split()[12].strip('`')
        self.assertEqual(motion, '%s/willdriver.ani')
        paths = sorted(path for path in self.pvf.by_path
                       if path.startswith('equipment/character/priest/weapon/')
                       and path.endswith(motion % path.rsplit('/', 2)[-2]))
        self.assertEqual(len(paths), 14)
        for path in paths:
            with self.subTest(path=path):
                frames = parse(self.pvf.read(path))['frames']
                self.assertEqual([f['image_frame'] for f in frames], [164, 165, 166, 167, 168, 168, 192])
                source, first = vector(len(frames))
                for count, start, end in [(1, 0x6b40b1, 0x6b40ef), (2, 0x6b3fd0, 0x6b4003)]:
                    target, output = vector(count)
                    for slot in range(count):
                        m.cpu.reg_write(UC_X86_REG_EBX, source)
                        m.cpu.reg_write(UC_X86_REG_ESI, target)
                        m.cpu.reg_write(UC_X86_REG_EDI, slot)
                        m.cpu.reg_write(UC_X86_REG_EBP, 0x200f000)
                        m.cpu.reg_write(UC_X86_REG_ESP, 0x200ee00)
                        m.cpu.emu_start(start, end, count=1000)
                        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
                        self.assertEqual(m.cpu.reg_read(UC_X86_REG_ECX), output + slot * 0x8c)
                        pointer = m.read_i(m.cpu.reg_read(UC_X86_REG_ESP))
                        index, remainder = divmod(pointer - first, 0x8c)
                        self.assertEqual((index, remainder), (len(frames) - 1, 0))
                        self.assertEqual(frames[index]['image_frame'], 192)
                        self.assertEqual(frames[index]['image_position'], [-259, -321])

    def test_replant_frame(self):
        """使用原 AD8030 及 6B400E 写帧，检查 RGB、透明度、插值位、纵坐标和延迟。"""
        m = self.m
        ani, frame = m.allocate(0x200), m.allocate(0x8c)
        m.write_i(ani + 0x60, frame)
        m.write_i(ani + 0x64, frame + 0x8c)
        m.write_i(frame + 0x1c, 0xff123456)
        m.write_i(frame + 12, 21)
        m.cpu.reg_write(UC_X86_REG_ESI, ani)
        m.cpu.reg_write(UC_X86_REG_EBP, 0x200f000)
        m.cpu.reg_write(UC_X86_REG_ESP, 0x200ee00)
        m.cpu.emu_start(0x6b400e, 0x6b408a, count=1000)
        self.assertEqual(m.read_i(frame + 0x1c), 0x123456)
        self.assertEqual(m.read_i(frame + 0x20), 1)
        self.assertEqual(m.read_i(frame + 12), -79)
        delay = (m.read_i(frame + 0x2c) - frame - 0x2c) ^ m.read_i(0x1164310)
        self.assertEqual(delay & 0xffffffff, 70)


if __name__ == '__main__':
    unittest.main()
