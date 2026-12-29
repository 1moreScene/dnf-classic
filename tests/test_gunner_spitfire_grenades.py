"""男女枪手 56、57、58、87 读取原版数据并对照 CNGrenade 的创建、图层和显示槽。"""
import re
import struct
import unittest
from pathlib import Path

from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP
from reference_passive_action import PassiveActionMachine
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]


class SpitfireGrenades(unittest.TestCase):
    """外部技能和网络调用只传入原 SKL 行，字节布局与分支由原映像执行。"""

    @classmethod
    def setUpClass(cls):
        """从同一份运行包读取，支持指令行在各平台独立运行。"""
        cls.pvf = Archive.open(ROOT / "dnf-client/Script.pvf")

    def test_grenade_tables(self):
        """核对 610710、6FDB30、FE8198、两种语音表、704FC0 和 728FD0。"""
        m = PassiveActionMachine()
        for i, skill in enumerate((56, 57, 58)):
            self.assertEqual(m.read(0xFE8198 + i * 4), skill)
            self.assertEqual(m.call(0x6FDB30, 0, skill), i)
            self.assertEqual(PassiveActionMachine().factory(22219 + i), 0x613E59)
        for addr, expected in (
            (0xFE8040, ['FG_BURSTER_READY', 'FG_FLASHER_READY', 'FG_FREEZER_READY']),
            (0xFE804C, ['GN_BURST_READY', 'GN_FLASH_READY', 'GN_FREEZE_READY']),
        ):
            tags = [bytes(m.cpu.mem_read(m.read(addr + i*4), 40)).decode('utf-16-le').split(chr(0))[0]
                    for i in range(3)]
            self.assertEqual(tags, expected)
        actor = m.obj + 0x10000
        m.write(actor, 0xDF2844)
        m.stub(0x4E0560, 0)
        m.stub(m.read(0xDF2844 + 0x670), 1, 1, result={56: 1, 57: 15, 58: 20})
        m.stub(0xBC3B90, 0, result=1000)
        draw = m.read(0xDF2844 + 0x6AC)
        m.stub(draw, 8, 8)
        # 只隔离字段读，保留三个原下标和显示循环。
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
        m.write(actor + 0x3918, 2, 0, 3, 0, 4, 0)
        m.write(actor + 0x3930, 300, 1100, 800)
        for clear, target in (
            (False, [(0, 0, 2, 700), (1, 4, 3, -100), (2, 2, 4, 200)]),
            (True, [(0, 0, 2, 700), (1, 2, 4, 200)]),
        ):
            if clear:
                m.write(actor + 0x3920, 0)
            m.log.clear()
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ECX, actor)
            m.run(0x704FC0, 0x7050AF)
            self.assertEqual([(v[0], v[1], v[4], struct.unpack("<i", struct.pack("<I", v[5]))[0])
                              for pc, _, v in m.log if pc == draw], target)

    def test_grenade_payload(self):
        """6FED30 实际执行读取顺序、等级列、缩放和 15h 尾部；两职业与两种模式分开。"""
        for job in ("gunner", "atgunner"):
            for skill, kind in [(56, "none"), (57, "light"), (58, "water")]:
                raw = self.pvf.read(f"skill/{job}/grenade{kind}.skl").decode("cp949")
                for arena, body in enumerate(raw.split("[pvp]")):
                    static = self.section(body, "static data")
                    width, *levels = self.section(body, "level info")
                    for rank, drop in [(1, False), (7, True), (20, False)]:
                        row = levels[(rank-1)*width:rank*width]
                        with self.subTest(job=job, skill=skill, pvp=arena, rank=rank):
                            self.check_payload(job == "atgunner", skill, rank, static, row, drop)

    @staticmethod
    def section(body, tag):
        """取当前模式内的整数区间，不把静态列或等级列复制成测试参数。"""
        return list(map(int, re.search(r'\[' + tag + r'\](.*?)\[/' + tag + r'\]', body, re.S)[1].split()))

    def check_payload(self, female, skill, rank, static, row, drop):
        """保留 6FEEE2 的状态分派，校验浮点位模式、静态列和长度。"""
        m = PassiveActionMachine()
        actor, data = m.obj + 0x10000, m.obj + 0x18000
        m.write(actor, 0xDF2844)
        m.write(actor + 0x2414, int(female))
        m.write(0xFC5CAC, 256, data, 0)
        for offset, count, result in [(0x118, 4, 0), (0x668, 1, 4), (0x6A0, 1, m.slots), (0x670, 1, rank),
                                      (0x1DC, 0, 60), (0x2D4, 1, m.obj + 0x19000), (0x2CC, 13, 0)]:
            m.stub(m.read(0xDF2844 + offset), count, count, result=result)
        m.stub(0x4A8E70, 0, result=1)
        m.stub(0x562570, 2, 2, result=dict(enumerate(static)))
        m.stub(0x562690, 8, 8, result=dict(enumerate(row)))
        m.stub(0xB305F0, 0, 3)
        m.call(0x6FED30, actor, skill, int(drop), 0)
        args = next(v for pc, _, v in m.log if pc == m.read(0xDF2844 + 0x2CC))
        self.assertEqual(args[:2], [static[6], row[0]])
        self.assertEqual([v[0] for pc, _, v in m.log if pc == 0x562570], [3 + drop, 6])
        self.assertEqual([(v[0], v[1], v[5]) for pc, _, v in m.log if pc == 0x562690],
                         [(col, rank, 13) for col in [*range(1, len(row)), 0]])
        expected = struct.pack('<HH', static[3 + drop], row[1])
        if skill != 56:
            factor = struct.unpack('<f', struct.pack('<f', 0.1))[0]
            expected += struct.pack('<Bffi', 6 if skill == 57 else 1, row[2]*factor, row[3], row[4])
            if skill == 57:
                expected += struct.pack('<i', row[5])
        self.assertEqual(args[9:11], [len(expected), data])
        self.assertEqual(bytes(m.cpu.mem_read(data, len(expected))), expected)

    def test_grenade_animation_selection(self):
        """执行 675508…6755DF 的高度、模板选择与层次，两张冰冻专用层在空爆也存在。"""
        for index in [22219, 22220, 22221]:
            for z in (30, 31):
                m = PassiveActionMachine()
                actor, table = m.obj + 0x10000, 0xD697C4
                m.write(actor, table)
                m.write(actor + 0x874, index)
                m.write(actor + 0xF4, m.slots)
                m.write(m.slots, *range(7))
                body, attach = m.read(table + 0xFC), m.read(table + 0x104)
                m.stub(m.read(table + 0xA0), 0, result=z)
                m.stub(body, 1, 1)
                m.stub(attach, 10, 10)
                from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_EBP
                m.cpu.reg_write(UC_X86_REG_ESI, actor)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.cpu.reg_write(UC_X86_REG_EBP, m.stack + 0x100)
                m.run(0x675508, 0x6755DF)
                main = 2 if z > 30 else 4
                self.assertEqual([v[0] for pc, _, v in m.log if pc == body], [main])
                layers = [(v[0]-2**32, v[1]) for pc, _, v in m.log if pc == attach]
                self.assertEqual(layers, [(-1, main-1)] + ([(-2, 6), (-3, 5)] if index == 22221 else []))


if __name__ == "__main__":
    unittest.main()
