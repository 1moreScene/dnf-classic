"""Citris-60 的 CNChangeStatus 挂接顺序、城镇面板和独立房间移速。"""
import hashlib
import json
import re
import struct
import unittest
from pathlib import Path

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI,
    UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_pvf import Archive
from reference_skill_exe import OriginalSkills
from exe_disasm import load_pe

ROOT = Path(__file__).resolve().parents[1]


def bits(value):
    """以单精度原位模式写入属性字段。"""
    return struct.unpack('<I', struct.pack('<f', value))[0]


class MonkOrder(unittest.TestCase):
    """隔离时钟与视效，使用真实管理器的空关联表和有剩余容量的附加向量。"""

    @classmethod
    def setUpClass(cls):
        """只从同版 SKL、OBJ 和 EQU 取输入。"""
        p = Archive.open(ROOT / 'dnf-client/Script.pvf')
        evidence = json.loads((ROOT / 'docs/pvf-script/evidence/monk.json').read_text())
        for path, digest in evidence['order'].items():
            if hashlib.sha256(p.read(path)).hexdigest() != digest:
                raise ValueError(f'原脚本校验不符 {path}')
        raw = p.read('skill/priest/technicalmastery.skl').split(b'[pvp]')[0]
        width, *levels = map(int, re.search(rb'\[level info\]\s+([\s\d-]+)\[/', raw)[1].split())
        cls.levels = levels[::width]
        cls.maximum = int(re.search(rb'\[maximum level\]\s+(\d+)', raw)[1])
        memory = p.read('skill/mage/castspeedup.skl').split(b'[pvp]')[0]
        count, *values = map(int, re.search(rb'\[level info\]\s+([\s\d-]+)\[/', memory)[1].split())
        cls.memory = values[::count]
        cls.memory_max = int(re.search(rb'\[maximum level\]\s+(\d+)', memory)[1])
        cls.rats = [p.read(f'monster/peterthepiper/{name}.mob')
                    for name in ('bigrat', 'biterat', 'cursedrat')]
        obj = p.read('passiveobject/monster/drake/slower.obj')
        cls.slow = int(re.search(rb'\[int data\]\s+(-?\d+)', obj)[1])
        coat = p.read('equipment/character/priest/avatar/coat/asht_rdopen.equ')
        options = re.findall(rb'`\[SKILL_LEVEL\]`\s+`\[priest\]`\s+(\d+)\s+(-?\d+)', coat)
        cls.option, cls.coat = next((i, int(v)) for i, (skill, v) in enumerate(options) if int(skill) == 14)

    def setUp(self):
        """保留 578F40、57A020、57A640、579D00、4C5C50 和速度消费者的原指令。"""
        self.m = m = OriginalSkills()
        raw, _, _, off = load_pe(ROOT / 'raw-exe/DNF.exe')
        m.cpu.mem_write(0x438b60, raw[off(0x438b60):off(0x438b67)])
        self.manager, self.vector, end, table = (m.allocate(n) for n in (64, 256, 32, 8))
        m.write_i(m.actor + 0x1b90, self.manager)
        for slot, va in [(0x368, 0x7a6880), (0x36c, 0x4cf6d0), (0x3e8, 0x7a69a0),
                         (0x670, 0x4de8e0), (0x6a0, 0x4f26a0), (0x784, 0x779560)]:
            self.assertEqual(struct.unpack('<I', m.cpu.mem_read(0xdf389c + slot, 4))[0], va)
            m.write_i(m.actor_table + slot, va)
        for k, v in [(4, self.vector), (8, self.vector), (12, self.vector + 256),
                     (0x18, end), (0x24, table), (0x34, 1)]:
            m.write_i(self.manager + k, v)
        for ptr in (end, table, table + 4):
            m.write_i(ptr, end)
        # 与共用附加生命周期回放一致，只替换时钟、CRT 搬移及附加的视效回调。
        for address, code in [(0xbc3c70, 'c3'), (0xbc3bf0, 'c20800'), (0x5b3dc0, 'c3'),
                              (0x5b6520, 'c20400'), (0xc5a890, '56578b7c240c8b7424108b4c24148bc7f3a45f5ec3')]:
            m.cpu.mem_write(address, bytes.fromhex(code))
        # 组 2 提供基础数据，组 3 刻意置零，保留 4CF6D0 → 4BFF90 → 4BFD60 → 4C4AA0 的复制。
        m.configure_owner(dict(chain=dict(job=4, mode=0, slots=[dict(equipment=[], appendage=[])
                               for _ in range(23)], ai=None), skill_mp_multiplier=1.,
                               weapon_multipliers=[1.] * 4, cool_time_multiplier=1.))
        for group in (m.actor + 0x1004, m.actor + 0x1574):
            for offset in range(0, 0x570, 8):
                m.protect(group + offset, 0)
        m.protect(m.actor + 0x1004 + 0x228, 780)
        m.protect(m.actor + 0x1004 + 0x230, bits(1))
        m.protect(m.actor + 0x1004 + 0x388, bits(0.125))
        # HP/MP 和从属判定各自返回零，排除组 3 后续的生命钳制与召唤物属性覆盖。
        for pop, slots in [(0, [0x240, 0x244, 0x41c, 0x420]), (4, [0x2c])]:
            addr = m.code + 0x7720 + pop * 4
            m.cpu.mem_write(addr, bytes.fromhex('31c0 c2') + struct.pack('<H', pop))
            for slot in slots:
                m.write_i(m.actor_table + slot, addr)
        self.panel = m.allocate(0x100)
        m.write_i(self.panel + 0xd8, m.actor)

    def attach(self, amount, cached=None):
        """按 77997B 或 6C801B 提供第十一项，真实 +50 决定重挂、向量去重与有效位。"""
        m = self.m
        app = cached or m.allocate(0xd8)
        row = m.allocate(24)
        m.write_i(app, 0xd20144)
        m.write_i(app + 0x74, row)
        m.write_i(app + 0x78, row + 24)
        m.protect(row, 11)
        m.protect(row + 8, 0)
        m.protect(row + 16, bits(amount))
        m.write_i(0x10dc134, 0)
        m.call(0x5b5fc0, [m.actor, m.actor, 0, 0, 0, -1, 0], app)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
        return app

    def sample(self, expected, refresh=True):
        """从 +36C(2) 刷新组 3，随后读取同一角色面板、战斗与城镇步行三种数据。"""
        m, cpu = self.m, self.m.cpu
        self.assertEqual(struct.unpack('<I', cpu.mem_read(self.manager + 8, 4))[0],
                         self.vector + len(expected) * 4)
        self.assertEqual(cpu.mem_read(self.vector, len(expected) * 4), struct.pack('<%dI' % len(expected), *expected))
        if refresh:
            m.call(0x4cf6d0, [2], m.actor)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), m.stop)
        speed = m.call(0x4c8eb0, [1], m.actor)
        m.write_i(0x10dc134, m.actor)
        sp = 0x200ee00
        cpu.reg_write(UC_X86_REG_ESP, sp)
        cpu.reg_write(UC_X86_REG_EBP, 0x200f000)
        cpu.reg_write(UC_X86_REG_ESI, self.panel)
        cpu.emu_start(0xa087f3, 0xa0882d, count=1000)
        percent, = struct.unpack('<d', cpu.mem_read(sp - 8, 8))
        cpu.reg_write(UC_X86_REG_ESP, sp)
        cpu.emu_start(0x4b7071, 0x4b7098, count=1000)
        self.assertEqual(struct.unpack('<f', cpu.mem_read(sp - 4, 4))[0], 1.125)
        return speed, percent

    def test_manager_order(self):
        """独立来源允许同类值并存，重挂同一对象须先摘后移至末尾，失效行跳过。"""
        bonus = self.attach(self.levels[9])
        slow = self.attach(self.slow)
        self.assertEqual(self.sample([bonus, slow])[0], 779)
        self.attach(self.levels[9], bonus)
        self.assertEqual(self.sample([slow, bonus])[0], 780)
        second = self.attach(self.slow)
        self.m.call(0x579d00, [slow], self.manager)
        self.assertEqual(self.sample([bonus, second])[0], 779)
        self.m.call(0x4712a0, [0], second)
        self.assertGreater(self.sample([bonus, second])[0], 780)
        self.m.call(0x579d00, [bonus], self.manager)
        self.assertEqual(self.sample([second]), (780, 0.))

    def test_rat_hold_order(self):
        """用三份 MOB 的抓取行与技巧精通执行两种原版挂接顺序。"""
        rows = [re.search(rb'\[hold attack\]\s+`\[function index\]`\s+(\d+)\s+(-?\d+)\s+(-?\d+)', mob)
                for mob in self.rats]
        self.assertTrue(all(rows))
        self.assertEqual({int(row[1]) for row in rows}, {1})
        move, = {int(row[3]) for row in rows}
        bonus = self.attach(self.levels[9])
        slow = self.attach(move)
        self.assertEqual(self.sample([bonus, slow])[0], 428)
        self.attach(self.levels[9], bonus)
        self.assertEqual(self.sample([slow, bonus])[0], 429)

    def test_actor_routing(self):
        """原 USERINFO 的本人判定、单技能学习、SKILL_INFO 的刷新目标与顺序。"""
        m, cpu = self.m, self.m.cpu
        peer = m.allocate(32)
        m.write_i(peer, m.actor_table)
        m.write_i(0x10dc134, m.actor)
        calls = []

        def capture(cpu, address, size, slot):
            """只截取虚调用目标和 +66C 的编号、等级。"""
            ptr = cpu.reg_read(UC_X86_REG_ESP) + 4
            args = struct.unpack('<II', cpu.mem_read(ptr, 8)) if slot == 0x66c else ()
            calls.append((cpu.reg_read(UC_X86_REG_ECX), slot, args))

        for i, slot in enumerate((0x66c, 0x674, 0x678, 0x67c)):
            addr = m.code + 0x7100 + i * 16
            m.write_i(m.actor_table + slot, addr)
            cpu.mem_write(addr, bytes.fromhex('c20800') if slot == 0x66c else b'\xc3')
            cpu.hook_add(UC_HOOK_CODE, capture, user_data=slot, begin=addr, end=addr)
        frame = 0x200f000
        cpu.reg_write(UC_X86_REG_EBP, frame)
        cpu.reg_write(UC_X86_REG_EBX, 0)
        for delta, value in [(0x108, 14), (0x103, 3), (0x92, 1), (0xd, 14), (0x12, 4)]:
            cpu.mem_write(frame - delta, bytes([value]))
        for actor in (m.actor, peer):
            calls.clear()
            cpu.reg_write(UC_X86_REG_EDI, actor)
            cpu.reg_write(UC_X86_REG_ESI, 0)
            cpu.reg_write(UC_X86_REG_ESP, frame - 0x400)
            cpu.emu_start(0x4242c1, 0x4242db, count=100)
            cpu.emu_start(0x424354, 0x42439d, count=100)
            self.assertEqual(calls, [] if actor == m.actor else [
                (peer, 0x674, ()), (peer, 0x66c, (14, 3)), (peer, 0x678, ()), (peer, 0x67c, ())])
        calls.clear()
        cpu.emu_start(0x415cfe, 0x415d36, count=100)
        self.assertEqual(calls, [(m.actor, 0x66c, (14, 4)), (m.actor, 0x678, ()), (m.actor, 0x67c, ())])
        calls.clear()
        cpu.emu_start(0x428c38, 0x428c54, count=100)
        self.assertEqual(calls, [(m.actor, 0x678, ()), (m.actor, 0x67c, ())])

    def passive(self, job, skill, levels, maximum, offset, kind):
        """为 +67C 准备一条取 L0 的常驻技能。保留等级查询、状态挂接和刷新消费者。"""
        m = self.m
        m.write_i(0x20c6000, job)
        m.write_i(m.actor + 0x2410, job)
        m.write_i(m.actor + 0x268c + skill * 4, m.skill)
        m.protect(m.skill + 8, skill)
        m.protect(m.skill + 0x68, 1)
        m.protect(m.skill + 0x20, maximum)
        m.write_vector(m.skill + 0x23c, [levels], 16,
                       lambda at, values: m.write_vector(at, values, 8, m.protect))
        # 技能注册表只返回本项。隔离其他技能许可重算。
        m.cpu.mem_write(0x5658e0, bytes.fromhex(f'8b442408 83f8{skill:02x} 7506 b8') +
                        struct.pack('<I', m.skill) + bytes.fromhex('c3 31c0 c3'))
        m.cpu.mem_write(0x4e24f0, b'\xc3')
        app, row = m.allocate(0x100), m.allocate(24)
        m.write_i(m.actor + offset, app)
        m.write_i(app, 0xd20144)

        def store(cpu, address, size, data):
            """只替换 +98 创建行时的分配过程，三项值全部采自原调用栈。"""
            self.assertEqual(cpu.reg_read(UC_X86_REG_ECX), app)
            args = struct.unpack('<III', cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP) + 4, 12))
            self.assertEqual(args[:2], (kind, 0))
            m.write_i(app + 0x74, row)
            m.write_i(app + 0x78, row + 24)
            for i, v in enumerate(args):
                m.protect(row + i * 8, v)

        m.cpu.mem_write(0x5b3d30, bytes.fromhex('c20c00'))
        m.cpu.hook_add(UC_HOOK_CODE, store, begin=0x5b3d30, end=0x5b3d30)
        def refresh(learned, equip=False):
            """重装学习等级并同步装备加级，保留上一次的实例身份与附加管理器。"""
            m.protect(m.skill + 0x314, learned)
            m.protect(m.skill + 0x31c, learned)
            if equip:
                vector = m.allocate(16)
                m.write_vector(vector, [4], 20, m.write_i)
                item = struct.unpack('<I', m.cpu.mem_read(vector + 4, 4))[0]
                m.protect(item + 4, skill)
                m.protect(item + 12, self.coat)
                m.call(0x4e2f70, [vector], m.actor)
            lv = m.call(0x402180, [], m.skill + 0x31c)
            self.assertEqual(lv, learned + (self.coat if equip else 0))
            m.write_i(0x10dc134, 0)
            m.write_i(app + 0x74, 0)
            m.write_i(app + 0x78, 0)
            m.call(0x4e3e10, [], m.actor)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
            return lv

        return app, refresh

    def test_memory_projection(self):
        """同一 4E3E10 入口切换至魔法师 +784，重复挂接后从 A0871F 读施放速度。"""
        m, cpu = self.m, self.m.cpu
        for slot, address in [(0x67c, 0x4e3e10), (0x784, 0x753860)]:
            self.assertEqual(struct.unpack('<I', cpu.mem_read(0xdf304c + slot, 4))[0], address)
            m.write_i(m.actor_table + slot, address)
        m.protect(m.actor + 0x1004 + 0x250, bits(1))
        app, refresh = self.passive(3, 19, self.memory, self.memory_max, 0x38e8, 12)
        for lv in (0, 1, 10, 10, 0):
            refresh(lv)
            self.sample([app] if lv else [], refresh=False)
            sp = 0x200ee00
            cpu.reg_write(UC_X86_REG_ESP, sp)
            cpu.reg_write(UC_X86_REG_EBP, 0x200f000)
            cpu.reg_write(UC_X86_REG_ESI, self.panel)
            cpu.emu_start(0xa0871f, 0xa08759, count=1000)
            percent, = struct.unpack('<d', cpu.mem_read(sp - 8, 8))
            self.assertAlmostEqual(percent, self.memory[lv - 1] / 10. if lv else 0., places=4)

    def test_town_projection(self):
        """4E2F70 的装备等级进入 4E3E10，从 779560 到挂接后再核对面板及城镇步行。"""
        self.assertEqual(self.option, 24)
        app, refresh = self.passive(4, 14, self.levels, self.maximum, 0x39d4, 11)
        for learned, equip in [(0, False), (4, False), (4, True), (4, False), (0, False)]:
            lv = refresh(learned, equip)
            speed, percent = self.sample([app] if lv else [], refresh=False)
            self.assertAlmostEqual(percent, self.levels[lv - 1] / 10. if lv else 0., places=4)
            self.assertEqual(speed, int(780 * (1. + percent / 100.)))

        # 由真实 +67C 刷新同一等级，直接观察同一实例的插入位置与 +36C(2) 最终结果。
        refresh(10)
        slow = self.attach(self.slow)
        self.assertEqual(self.sample([app, slow])[0], 779)
        refresh(10)
        self.assertEqual(self.sample([slow, app], refresh=False)[0], 780)
        refresh(0)
        self.assertEqual(self.sample([slow], refresh=False)[0], 740)
