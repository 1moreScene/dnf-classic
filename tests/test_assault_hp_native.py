"""用 60 原指令复查势力战与普通街头突袭的 HP 分支，私有映像不访问网络或现库。"""
import struct
import unittest

from unicorn.x86_const import UC_X86_REG_ESP
from reference_dungeon_exe import DungeonMachine


class NativeAssaultHp(unittest.TestCase):
    """复用已核验 SHA-256 的私有映像和原命令写入器。"""

    def setUp(self):
        """提供角色属性、时钟和用户检索，不替换原本的势力战分支或百分比算法。"""
        m = self.m = DungeonMachine()
        self.war = m.vector + 0x3000
        self.user = m.vector + 0x4000
        self.stage = m.vector + 0x5000
        self.clock = m.vector + 0x6000
        self.hp = self.clock + 4
        self.maximum = self.clock + 8
        m.write_i(0x10DCE54, self.war)
        m.write_i(self.war + 4, 1)
        m.write_i(self.user + 0x210, 1)
        m.write_i(0x108BDD8, self.stage)
        m.write_i(self.stage + 0x18, 9)
        m.write_i(self.stage + 0x30, self.stage + 0x100)
        m.write_i(self.stage + 0x128, 3)
        m.write_i(0x108C6BC, self.user)
        m.write_i(0x10DC134, m.owner)
        m.write_i(m.owner, m.owner_table)
        m.write_i(self.hp, 217)
        m.write_i(self.maximum, 313)
        # 两种被保护的属性读取（场景模式、CNUser +214）均从私有存储读取。
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.cpu.mem_write(0x56E250, b'\xb8' + struct.pack('<I', self.user) + bytes.fromhex('c20400'))
        m.write_i(0xD015F8, m.code + 0x400)
        m.cpu.mem_write(m.code + 0x400, b'\xa1' + struct.pack('<I', self.clock) + b'\xc3')
        for slot, code, value in [(0x44, b'\xb8', 19), (0x764, b'\xb8', self.user), (0x704, b'\xb8', 1),
                                  (0x240, b'\xa1', self.hp), (0x244, b'\xa1', self.maximum),
                                  (0x420, b'\xb8', 200)]:
            stub = m.code + 0x800 + slot * 4
            m.write_i(m.owner_table + slot, stub)
            m.cpu.mem_write(stub, code + struct.pack('<I', value) + b'\xc3')
        # 单独记下 MP 请求，确认未知势力或低血量的 HP 不污染 MP。
        m.write_i(m.owner_table + 0x418, m.code + 0x700)
        m.cpu.mem_write(m.code + 0x700, bytes.fromhex('8b442404 a3') +
                        struct.pack('<I', self.clock + 12) + bytes.fromhex('c20800'))
        m.cpu.mem_write(0xB3DB10, b'\xc3')
        # 决斗场 B19F80 只截取减少量，不模拟记分。
        m.cpu.mem_write(0xB19F80, bytes.fromhex('8b442408 a3') +
                        struct.pack('<I', self.clock + 16) + bytes.fromhex('c20800'))
        m.parts = []

    def test_initialize(self):
        """4DE6A3 只在初始化时取 MP 和 HP。活动状态、本人或对手的 +210 缺失时沿用 EDI。"""
        m = self.m

        def initial(active, joined, percent):
            """实际运行 580990、57F3C0、4DE721，截取 +410 的三个实参。"""
            m.write_i(self.war + 4, active)
            m.write_i(self.user + 0x210, joined)
            m.write_i(self.user + 0x214, percent)
            m.write_i(m.bp + 8, 1)
            m.run(0x4DE6A3, 0x4DE75F, edi=94)
            self.assertEqual(m.read_i(self.clock + 12), 188)
            return struct.unpack('<III', m.cpu.mem_read(m.cpu.reg_read(UC_X86_REG_ESP), 12))

        self.assertEqual(initial(1, 1, 63), (197, 0, 1))
        self.assertEqual(initial(1, 1, 0), (0, 0, 1))  # 项目允许存活的 0%，下局至少一点。
        self.assertEqual(initial(1, 1, 100), (313, 0, 1))
        self.assertEqual(initial(1, 0, 63), (294, 0, 1))
        self.assertEqual(initial(0, 1, 63), (294, 0, 1))
        m.write_i(0x10DC134, m.table)
        self.assertEqual(initial(1, 1, 25), (78, 0, 1))
        m.write_i(m.bp + 8, 0)
        m.write_i(self.clock + 12, 0)
        m.run(0x4DE6A3, 0x4DE765, edi=94)
        self.assertEqual(m.read_i(self.clock + 12), 0)

    def test_start(self):
        """43597A 只有普通街斗走 4359D9，势力战走阶段 7 且不强制发 159。"""
        m = self.m
        m.cpu.mem_write(0xB02060, bytes.fromhex('8b442404 a3') +
                        struct.pack('<I', self.clock + 12) + bytes.fromhex('c20800'))
        m.cpu.mem_write(0xB78890, bytes.fromhex('c20400'))
        m.run(0x435963, 0x4359E1)
        self.assertEqual((m.read_i(self.clock + 12), m.parts), (7, []))
        m.write_i(self.war + 4, 0)
        m.run(0x435963, 0x4359E1)
        self.assertEqual(m.read_i(self.clock + 12), 3)
        self.assertEqual(m.parts, [struct.pack('<BH10x', 1, 159), struct.pack('<I', 69)])

    def test_damage(self):
        """4EF550..4EF6D2 包含完整的场景和控制者检查、扣血方向、跨档阈值与初次计时门。"""
        m = self.m

        def update(now, old, new, local=True, stage=9):
            """与实际赋值前的 4C3A30 分界，观察命令 159 的完整正文。"""
            m.parts = []
            m.write_i(m.obj + 0x21C, 0)
            m.write_i(0x10DC134, m.owner if local else m.table)
            m.write_i(self.stage + 0x18, stage)
            m.write_i(self.clock, now)
            m.write_i(self.hp, old)
            m.write_i(m.bp + 8, new)
            m.run(0x4EF54D, 0x4EF6D2)
            if m.parts:
                self.assertEqual(m.parts[0], struct.pack('<BH10x', 1, 159))
                return struct.unpack('<I', b''.join(m.parts[1:]))[0]

        self.assertEqual(m.read_i(0x10710AC), 100)
        self.assertIsNone(update(10, 313, 300, local=False))
        self.assertIsNone(update(20, 313, 300, stage=0))
        self.assertIsNone(update(25, 313, 300, stage=4))
        self.assertEqual(m.read_i(self.clock + 16), 13)
        self.assertIsNone(update(30, 150, 150))
        self.assertIsNone(update(40, 150, 300))
        self.assertEqual(m.read_i(0x1163A7C), 0)
        self.assertIsNone(update(50, 313, 300))
        self.assertEqual(m.read_i(0x1163A7C), 50)
        self.assertIsNone(update(3049, 300, 270))
        self.assertEqual(update(3050, 270, 251), 80)
        self.assertEqual(update(3051, 251, 250), 79)
        self.assertIsNone(update(3052, 250, 188))
        self.assertIsNone(update(3053, 188, 313))
        self.assertIsNone(update(3054, 180, 70, local=False))
        self.assertEqual(update(3055, 188, 187), 59)
        self.assertEqual(update(3056, 187, 1), 0)
        self.assertEqual(m.read_i(0x1163A7C), 50)
