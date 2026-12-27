"""Citris-60 气功师两项觉醒、雷霆背摔原指令的独立回归，不启动游戏进程。"""
import math
import re
import struct
import sys
import unittest
from pathlib import Path

from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI,
    UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_EIP,
)
from reference_fighter_skills_exe import FighterEntryOracle, dungeon_data
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from nen_flower_resources import dependencies


class NenFlower(unittest.TestCase):
    """只在原资源、属性、场景时钟和虚接口处替换输入。"""

    @classmethod
    def setUpClass(cls):
        """使用同一份已核验的 PE 映像和 Citris-60 PVF 读取器。"""
        cls.pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
        cls.actor = FighterEntryOracle()
        cls.m = cls.actor.m
        cls.m.cpu.mem_write(0xC5C294, bytes.fromhex("83ec04db0c2458c3"))

    def block(self, start, end, **registers):
        """执行一个完整基本块并断言收尾，寄存器总是从指定边界显式装载。"""
        m = self.m
        m.cpu.reg_write(UC_X86_REG_EBP, m.stack + 0x1000)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        for name, value in registers.items():
            m.cpu.reg_write(globals()["UC_X86_REG_" + name.upper()], value)
        m.cpu.emu_start(start, end, count=8000)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)

    def test_positions(self):
        """6D8FC0 实取技能第二静态列，正负角度归一化、投影和截断均由原指令计算。"""
        m, a = self.m, self.actor
        _, _, a.static = dungeon_data(self.pvf, "skill/fighter/nenflower.skl")
        sd = {k: int(v) for k, v in re.findall(r'`(nf [^`]+)`\s+(\d+)', self.pvf.read("data/skill/fighter.sd").decode("cp949"))}
        self.assertEqual([sd[k] for k in ["nf create height", "nf create distance", "nf land distance", "nf blast term"]], [60, 120, 150, 500])
        for i, f in enumerate((math.sin, math.cos)):
            ptr = m.manager + 0x10000 + i * 0x1000
            m.write(0x1291AFC + 4 * i, ptr)
            m.cpu.mem_write(ptr, struct.pack("<360f", *(f(math.radians(a)) for a in range(360))))
        m.write(0x102A120, 29)
        out = m.manager + 0x9000
        for facing in [0, 1]:
            m.write(a.actor + 0x359C, 380, 180, facing)
            for distance, projected in [
                (sd["nf create distance"], [(70, 151), (-70, 151), (-114, 190), (0, 214), (114, 190)]),
                (sd["nf land distance"], [(88, 144), (-88, 144), (-142, 193), (0, 223), (142, 193)]),
            ]:
                for i, (dx, y) in enumerate(projected):
                    m.call(0x6D8FC0, a.actor, out, out + 4, i, distance)
                    self.assertEqual([m.read(out), m.read(out + 4)], [380 + (dx if facing else -dx), y])

    def test_shield(self):
        """6D8B30 的本击零百分比不会覆盖类别三，6F6129 只改本次硬直时长。"""
        a, m = self.actor, self.m
        ptr = m.manager + 0x9000
        m.cpu.mem_write(0x4DAB10, b"\xa1"+struct.pack("<I",ptr+4)+bytes.fromhex("c20800"))
        for kind in range(4):
            m.write(ptr+4,kind)
            for active in (0, 1):
                m.write(a.actor + 0x398C, active)
                m.write(ptr, 100)
                self.assertEqual(m.call(0x6D8B30, a.actor, ptr, 1), kind)
                self.assertEqual(m.read(ptr), 0 if active and kind != 3 else 100)
        n, table, _ = dungeon_data(self.pvf, "skill/fighter/nenshield.skl")
        m.cpu.mem_write(0x402180, bytes.fromhex("8b01c3"))
        for i in range(0, len(table), n):
            a.values = table[i:i+n]
            m.write(a.actor + 0x398C, 0x100)
            m.write(a.actor + 0x1F74, 333)
            self.block(0x6F6129, 0x6F61AC, esi=a.actor)
            self.assertEqual(m.read(a.actor + 0x1F74), int(333 * (1.0 - a.values[1] * 0.001)))
            self.assertEqual(m.read(a.actor + 0x398C), 0)

    def test_spiral(self):
        """6E610C 取环绕技能的第四列，保留二次取数量和有符号除百的原机器码。"""
        a, m = self.actor, self.m
        n, table, _ = dungeon_data(self.pvf, "skill/fighter/thundersuplex.skl")
        self.assertEqual(n, 5)
        self.assertEqual(table[:5], [460, 200, 21, 4000, 65])
        m.cpu.mem_write(0x6DB380, b"\xa1"+struct.pack("<I",m.manager+0xB000)+b"\xc3")
        for count in range(1, 5):
            m.write(m.manager+0xB000,count)
            for i in range(0, len(table), n):
                power = table[i]
                a.values = [0, 0, 0, 0, 13]
                m.write(m.stack, 4, 1, a.actor, 60, -1, 13, 0, 0)
                self.block(0x6E610C, 0x6E6133, edi=power, ebx=a.actor, ecx=a.skill)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EDI), power + power * count * 13 // 100)

    def test_assets(self):
        """核对动态路径和对象装载表，缺一层也不能静默通过。"""
        paths, sounds = dependencies(self.pvf)
        for path in paths:
            self.assertTrue(self.pvf.read(path), path)
        for stage in range(1, 4):
            for layer in range(1, 4):
                self.assertIn(f"monster/fighter/animation/nenflower/{stage}-blast{layer}.ani", paths)
        self.assertTrue({"THUNDER_STRIKE", "FT_NENKA", "NEN_SHIELD_LOOP"} <= sounds)


if __name__ == "__main__":
    unittest.main()
