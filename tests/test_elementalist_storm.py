"""在本地 Citris-60 CPU 上验证冰墙坐标、内外圈、物件防护与极冰盛宴开窗。"""
import math
import struct
import unittest
from pathlib import Path

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_ESI, UC_X86_REG_EBP
from reference_game_windows_exe import OriginalGameWindows
from reference_mage_exe import static_columns
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]


class StormTest(unittest.TestCase):
    """外部取值与创建只记录调用，数值计算和比较由原指令执行。"""

    def setUp(self):
        """使用真实 SKL 的静态半径、纵深和角度制表常数。"""
        self.m = m = OriginalGameWindows()
        self.pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
        s = static_columns(self.pvf, "skill/mage/wallofice.skl")
        self.obj, self.table = m.manager + 0x1000, m.manager
        m.write(self.obj, self.table)
        m.write(self.obj + 0x884, s[1] // 2, s[2] // 2, s[3])
        m.write(0x102a120, 29)

    def stub(self, slot, result, pop=0):
        """替换原对象虚表的外围取值函数。"""
        m = self.m
        at = m.stop + 0x100 + slot * 4
        m.write(self.table + slot, at)
        m.write(at + 0x1000, result)
        m.cpu.mem_write(at, struct.pack("<BI BH", 0xa1, at + 0x1000, 0xc2, pop))

    def test_creation(self):
        """69F610 从相同朝向的场景坐标创建五份独立 23022，非控制席不创建。"""
        m = self.m
        self.stub(0x98, 400)
        self.stub(0x9c, 230)
        angle = struct.unpack("<d", m.cpu.mem_read(0xd49950, 8))[0]
        for table, offset, fn in [(0x1291afc, 0x4000, math.sin), (0x1291b00, 0x5000, math.cos)]:
            m.write(table, m.manager + offset)
            m.cpu.mem_write(m.manager + offset, struct.pack("<360f", *(fn(i * angle) for i in range(360))))
        for address in (0x4aae90, 0x578200, 0x4fa3a0):
            m.cpu.mem_write(address, b'\xc3')
        rows = []

        def collect(cpu, address, size, user):
            """只读取 4FA3A0 的原实参，保留角度、浮点截断与纵深换算。"""
            if address == 0x4fa3a0:
                sp = cpu.reg_read(UC_X86_REG_ESP)
                rows.append(struct.unpack("<7i", cpu.mem_read(sp + 8, 28)))

        m.cpu.hook_add(UC_HOOK_CODE, collect)
        m.cpu.mem_write(0x69f70d, bytes.fromhex("5e 8be5 5d c3"))
        m.cpu.mem_write(0x4a8e70, struct.pack("<BIB", 0xa1, m.manager+0x400, 0xc3))
        for controlled in (0, 1):
            m.write(self.obj + 0x8a0, 0)
            m.write(m.manager+0x400, controlled)
            m.call(0x69f610, self.obj)
            self.assertEqual(len(rows), 5 * controlled)
        self.assertEqual(rows, [
            (23022, 0, 400, 267, 0, 1, 0), (23022, 1, 528, 236, 0, 1, 0),
            (23022, 1, 275, 239, 0, 0, 0), (23022, 2, 465, 198, 0, 1, 0),
            (23022, 2, 335, 198, 0, 0, 0),
        ])

    def test_area(self):
        """69F7A0 友方保护和敌方减速的半径闭开、Z 上限和 69FDC0 响应。"""
        m, actor = self.m, self.obj
        m.cpu.mem_write(0x4fb700, struct.pack("<BIBH", 0xa1, m.manager+0x400, 0xc2, 4))
        for enemy in (0, 1):
            m.write(m.manager+0x400, enemy)
            for distance in (0, 74, 75, 76, 149, 150, 151):
                self.stub(8, distance, 8)
                for height in (0, 180, 181):
                    self.stub(0xa0, height)
                    result = m.call(0x69f7a0, actor + 0x87c, actor)
                    self.assertEqual(result & 255, height <= 180 and
                                     (75 < distance <= 150 if enemy else distance <= 75))
        for active in (0, 1):
            self.stub(0x1c4, active)
            value = actor + 0x1000
            m.write(value, 100)
            code = m.call(0x69fdc0, actor, value, actor)
            self.assertEqual((code, m.read(value)), (0, 100) if active else (2, 0))

    def test_ice_sound(self):
        """698AD0 读取 4D9A80 的动画年龄，首更与跨过 1300 毫秒时各调用一次 +118。"""
        m, obj, ani = self.m, self.obj, self.obj + 0x2000
        m.write(obj + 0xd8, ani)
        m.write(obj + 0x1d0, 0)
        m.write(ani + 0x13c, 0)
        m.write(ani + 0x158, 150)
        self.stub(0x118, 0, 16)
        calls = []

        def capture(cpu, address, size, user):
            """读取实际提交给声音虚函数的标签地址。"""
            if address == m.read(self.table + 0x118):
                calls.append(m.read(cpu.reg_read(UC_X86_REG_ESP) + 4))

        m.cpu.hook_add(UC_HOOK_CODE, capture)
        for age in (0, 1, 1299, 1299, 1300, 1301, 2100):
            m.write(ani + 0x54, 150 + age)
            m.call(0x698ad0, obj)
            self.assertEqual(calls, [0xdc6134] if age < 1300 else [0xdc6134, 0xdc6114])

    def test_cooldown(self):
        """743741 额外蓄力被打断时的冷却门与已出手后的计数门分开。"""
        m = self.m
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        self.stub(0x670, 1, 8)
        self.stub(0x750, 0, 8)
        calls = []

        def trace(cpu, address, size, user):
            """只记录原代码实际调用的 +750 技能号。"""
            if address == 0x74482d:
                cpu.emu_stop()
            if address == m.read(self.table + 0x750):
                calls.append(m.read(cpu.reg_read(UC_X86_REG_ESP) + 4))

        m.cpu.hook_add(UC_HOOK_CODE, trace)
        for skill in (55, 59):
            for next_state in (0, 1, 2, 8, 10, 11, 19):
                calls.clear()
                m.write(self.obj + 0x3920, skill)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x1000)
                m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                m.cpu.reg_write(UC_X86_REG_ESI, self.obj)
                m.write(m.stack + 8, next_state)
                m.cpu.emu_start(0x743723, 0x7447e7, count=100)
                self.assertEqual(calls, [] if next_state in (0, 10, 11) else [skill])

    def test_field(self):
        """697CE0 先重置命中表，再写计时，消失动作不延长攻击窗。"""
        m = self.m
        self.stub(0x2ec, 0, 4)
        self.stub(0x1ac, 0)
        m.cpu.mem_write(0xbc3b90, bytes.fromhex("8b01 c3"))
        for phase in (2, 3, 4):
            m.write(self.obj + 0x7f4, phase)
            m.write(self.obj + 0x80, 350)
            m.write(self.obj + 0x894, 0)
            m.call(0x697ce0, self.obj)
            self.assertEqual(m.read(self.obj + 0x894), 0 if phase == 4 else 450)


if __name__ == "__main__":
    unittest.main()
