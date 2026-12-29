"""隔离执行 Citris-60 G系扩张的 SKL 取列、改装次数、时钟、攻击和 MP 消费指令。"""
from pathlib import Path
import re
import struct
import sys
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_EIP,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from gunner_common_evidence import Archive, OriginalGameWindows, original_pvf, registry, sha


def tables(raw, pvp):
    """解析这四份脚本中覆盖默认段的静态列、等级列，保留列宽。"""
    text = raw.decode('cp949')
    section = re.search(r'\[pvp\](.*?)\[/pvp\]', text, re.S)
    if section and pvp:
        text = section[1]

    def values(name):
        """以原标签为边界读取列数据。"""
        return list(map(int, text.split(f'[{name}]', 1)[1].split(f'[/{name}]', 1)[0].split()))

    width, *data = values('level info')
    return values('static data'), list(zip(*[iter(data)] * width, strict=True))


class GExtensionMachine(OriginalGameWindows):
    """只在读取者的外部提供技能、时钟与倍率登记；内部计数、寻列、截断均由 x86 执行。"""

    def __init__(self, inputs, level):
        """复用项目原映像和调用栈，挂接角色的两个虚接口。"""
        super().__init__()
        self.inputs = inputs
        self.level = level
        self.actor = self.manager + 0x1000
        self.write(self.actor, self.manager)
        self.write(self.manager + 0x670, self.stop + 0x100)
        self.write(self.manager + 0x6A0, self.stop + 0x200)
        for address, code in ((self.stop + 0x100, 'c20400'), (self.stop + 0x200, 'c20400'),
                              (0x562570, 'c20800'), (0x562690, 'c22000'), (0xBC3B90, 'c3'),
                              (0x72B3F0, 'c20800')):
            self.cpu.mem_write(address, bytes.fromhex(code))
        self.rates = {}
        self.cpu.hook_add(UC_HOOK_CODE, self.external)

    def external(self, cpu, address, size, user):
        """按 EXE 所给技能号、有效等级和列索引访问原表。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == self.stop + 0x100:
            key = self.read(sp + 4)
            value = self.level if key == 95 else 1
        elif address == self.stop + 0x200:
            value = self.read(sp + 4)
        elif address in (0x562570, 0x562690):
            static, levels = self.inputs[cpu.reg_read(UC_X86_REG_ECX)]
            column = self.read(sp + 4)
            value = static[column] if address == 0x562570 else levels[self.read(sp + 8) - 1][column]
        elif address == 0xBC3B90:
            value = 1234
        elif address == 0x72B3F0:
            self.rates[self.read(sp + 4)] = struct.unpack('<f', cpu.mem_read(sp + 8, 4))[0]
            return
        else:
            return
        cpu.reg_write(UC_X86_REG_EAX, value)

    def run_block(self, start, end, **regs):
        """固定寄存器输入，检查原指令确实到达消费点。"""
        for reg, value in ((UC_X86_REG_ESI, self.actor), (UC_X86_REG_EBP, self.stack + 256),
                           (UC_X86_REG_ESP, self.stack), (UC_X86_REG_EBX, regs.get('ebx', 0)),
                           (UC_X86_REG_EDI, regs.get('edi', 0))):
            self.cpu.reg_write(reg, value)
        self.cpu.emu_start(start, end, count=500)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == end

    def sample(self, count, elapsed=15000):
        """执行计数登记、G2 改装时长、交叉攻击倍率、冷却截止和改回 G1 扣蓝。"""
        self.call(0x70B8C0, self.actor, count)
        self.call(0x700C60, self.actor, int(count == 0))
        self.write(0xFC5CB0, self.manager + 0x9000, 0)
        self.run_block(0x7001B0, 0x700200, ebx=elapsed, edi=80)
        age = self.read(self.manager + 0x9000)
        self.run_block(0x700314, 0x7003C6)
        attack = self.cpu.reg_read(UC_X86_REG_EBX)
        self.run_block(0x725AF4, 0x725B47)
        mp = self.cpu.reg_read(UC_X86_REG_EDI)
        assert self.rates[80] == self.rates[81]
        return age, attack, self.read(self.actor + 0x3B00) - 1234, mp, round(self.rates[80], 6)


class AtMechanicGSeries(unittest.TestCase):
    """校验不同等级、修正、改装上限及对象注销的原版结果。"""

    @classmethod
    def setUpClass(cls):
        """只使用本机指定原包，并与项目对应脚本逐个比对。"""
        source = original_pvf()
        assert sha(source.data) == '5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230'
        project = Archive.open(ROOT / 'dnf-client/Script.pvf')
        cls.scripts = {}
        for row in registry(source, 'skill/atgunnerskill.lst'):
            if row['id'] in (79, 80, 81, 95):
                raw = source.read(row['path'])
                assert project.read(row['path']) == raw
                cls.scripts[row['id']] = raw
        assert len(cls.scripts) == 4

    def machine(self, level, pvp=False):
        """保留同一技能在不同场景的原始覆盖。"""
        return GExtensionMachine({key: tables(raw, pvp) for key, raw in self.scripts.items()}, level)

    def test_at_mechanic_gseries_consumers(self):
        """原脚本各等级的实测值，与 Rust 测试使用相同输入。"""
        for level, count, expected in (
            (0, 1, (5000, 110, 5000, 40, 1.)),
            (1, 0, (5000, 110, 0, 39, .998)),
            (1, 1, (4960, 110, 4979, 39, .996)),
            (1, 4, (4840, 111, 4919, 39, .99)),
            (10, 1, (4640, 113, 4819, 38, .952)),
            (10, 5, (3200, 126, 4099, 35, .88)),
            (10, 9, (3200, 126, 4099, 35, .88)),
        ):
            self.assertEqual(self.machine(level).sample(count), expected)
        m = self.machine(10, pvp=True)
        self.assertEqual(m.sample(1), (9820, 113, 4819, 38, .952))
        self.assertEqual(m.sample(1, elapsed=1000)[0], 0)

    def test_at_mechanic_gseries_changed_data(self):
        """分别替换 S0 与四个不同等级列，使列索引、符号或封顶错误都会暴露。"""
        m = self.machine(10)
        m.inputs[95][0][0] = 2
        m.inputs[95][1][9] = (15, 23, 37, 48)
        self.assertEqual(m.sample(1), (4850, 112, 4814, 36, .904))
        self.assertEqual(m.sample(3), (4700, 115, 4629, 36, .904))

    def test_at_mechanic_gseries_g0(self):
        """执行 96 接管时的旧对象状态分派和 +750 控制权门，记录最终 5613A0 时长。"""
        m = self.machine(10)
        m.write(m.manager + 0x750, m.read(0xDF2844 + 0x750))
        m.write(m.manager + 0x2A0, m.stop + 0x300)
        for pc, code in ((m.stop + 0x300, 'c21400'), (0x4A8E70, 'c3'),
                         (0x402180, 'c3'), (0x5613A0, 'c20400')):
            m.cpu.mem_write(pc, bytes.fromhex(code))
        states = []
        times = []

        def observe(cpu, pc, size, user):
            """原虚表选择状态与冷却，外部只给出控制席和最大等级。"""
            if pc == 0x4A8E70:
                cpu.reg_write(UC_X86_REG_EAX, int(controlling))
            elif pc == 0x402180:
                cpu.reg_write(UC_X86_REG_EAX, len(m.inputs[79][1]))
            elif pc == m.stop + 0x300:
                states.append(m.read(cpu.reg_read(UC_X86_REG_ESP) + 4))
            elif pc == 0x5613A0:
                times.append((cpu.reg_read(UC_X86_REG_ECX), m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)))

        m.cpu.hook_add(UC_HOOK_CODE, observe)
        for controlling in (False, True):
            for slot, state in ((0x3B04, 9), (0x3B08, 8), (0x3B0C, 8)):
                m.write(m.actor + slot, m.actor)
                m.run_block(0x713B7A, 0x713BF2)
                self.assertEqual(states, [state] if controlling else [])
                self.assertEqual(times, [(79, 0)] if controlling else [])
                m.write(m.actor + slot, 0)
                states.clear()
                times.clear()

    def test_at_mechanic_gseries_g0_coordinates(self):
        """保留 66E166、670BCD 和 672512 的朝向分支，以原 BC7430 逐轴计算 G1 吸合位置。"""
        m = self.machine(1)
        for slot, delta, code in ((0x98, 0x300, '8b4110c3'), (0x9C, 0x310, '8b4114c3'),
                                  (0xA0, 0x320, '8b4118c3'), (0xCC, 0x330, '8b411cc3'),
                                  (0x88, 0x340, 'c20800')):
            m.write(m.manager + slot, m.stop + delta)
            m.cpu.mem_write(m.stop + delta, bytes.fromhex(code))
        actual = []

        def coordinate(cpu, pc, size, user):
            """只记录原模型位置设置接口的三轴输入。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual(m.read(sp + 4), len(actual))
            actual.append(m.read(sp + 8))

        m.cpu.hook_add(UC_HOOK_CODE, coordinate, begin=m.stop + 0x340, end=m.stop + 0x340)
        for right in (False, True):
            m.write(m.actor + 0x10, 300, 210, 2, int(right))
            m.write(m.actor + 0x8D8, 270, 215, 130)
            point = (340 if right else 260, 210, 88)
            for elapsed in (0, 75, 150):
                m.write(m.stack + 256 + 12, elapsed)
                m.cpu.reg_write(UC_X86_REG_EAX, 9)
                m.run_block(0x66E166, 0x66E203, edi=m.actor)
                expected = {0: (270, 215, 130), 75: (287 if right else 267, 213, 119), 150: point}
                self.assertEqual(tuple(actual), expected[elapsed])
                actual.clear()
            m.write(m.stack + 256 - 4, m.actor)
            m.run_block(0x670BCD, 0x670C2F)
            self.assertEqual(struct.unpack('<4I', m.cpu.mem_read(m.actor + 0x8B4, 16)), (*point, 150))
            m.run_block(0x67250A, 0x672569, edi=m.actor)
            self.assertEqual(struct.unpack('<3I', m.cpu.mem_read(m.actor + 0x8D8, 12)), point)
            self.assertEqual(m.read(m.actor + 0x8C4), 150)

    def test_at_mechanic_gseries_reset(self):
        """正计数时三个主对象全部消失才将次数改为 -1，清除 MP 修正。"""
        m = self.machine(10)
        m.call(0x70B8C0, m.actor, 3)
        for slot in (0x3B04, 0x3B08, 0x3B0C):
            m.write(m.actor + slot, 1)
            m.run_block(0x71ABC5, 0x71ABF6)
            self.assertEqual(m.read(m.actor + 0x3B10), 3)
            m.write(m.actor + slot, 0)
        m.run_block(0x71ABC5, 0x71ABF6)
        self.assertEqual(m.read(m.actor + 0x3B10), 0xFFFFFFFF)
        self.assertEqual(m.rates, {80: 1., 81: 1.})


if __name__ == '__main__':
    unittest.main()
