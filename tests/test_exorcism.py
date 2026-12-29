"""对照 Citris-60 的 DGN 抗魔值读取、装备合计以及单精度属性倍率。"""
import os
from pathlib import Path
import re
import struct
import subprocess
import unittest

from unicorn.x86_const import (
    UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI,
    UC_X86_REG_EIP, UC_X86_REG_ESP,
)
from reference_game_windows_exe import OriginalGameWindows
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]


class DungeonExorcism(OriginalGameWindows):
    """替换已分词整数输入、受保护字段的读写和虚表对象边界，保留 x87 算术及各分支。"""

    def __init__(self):
        """用首尾两个装备和一个越界槽检测 493700 的槽数、空项及求和。"""
        super().__init__()
        self.script, self.actor, table = self.manager + 0x1000, self.manager + 0x2000, self.manager + 0x3000
        self.item = self.manager + 0x4000
        self.input = self.manager + 0x5000
        self.result = self.manager + 0x5100
        self.write(self.actor, table)
        query = self.stop + 0x100
        self.write(table + 0x34, query)
        self.write(table + 0x44C, query + 16)
        self.write(table + 0xFC, query + 32)
        self.cpu.mem_write(query, bytes.fromhex("31 c0 c3"))
        self.cpu.mem_write(query + 16, bytes.fromhex("8b 44 24 04 8b 44 81 04 c2 04 00"))
        self.cpu.mem_write(query + 32, bytes.fromhex("8b c1 c3"))
        for index, slot in enumerate((0, 18, 19)):
            item = self.item + index * 0x400
            self.write(self.actor + 4 + 4 * slot, item)
            self.write(item, table)
            self.write(item + 0x36C, 999)
        address = struct.pack("<I", self.input)
        self.cpu.mem_write(0x899580, b"\xa1" + address + b"\x8b\x00\x83\x05" + address + b"\x04\xc3")
        self.cpu.mem_write(0x404540, bytes.fromhex("8b 44 24 04 8b 00 89 01 c2 04 00"))
        self.cpu.mem_write(0x402180, bytes.fromhex("8b 01 c3"))
        self.cpu.mem_write(0x438B60, bytes.fromhex("d9 01 c3"))
        self.cpu.mem_write(self.stop + 64, b"\xd9\x1d" + struct.pack("<I", self.result) + b"\xc3")

    def load(self, requirements, rates):
        """执行 8AD641 和 8AD684 标签匹配后的原列读取、换算和赋值。"""
        for values, start, end in ((requirements, 0x8AD656, 0x8AD67F), (rates, 0x8AD69D, 0x8AD739)):
            self.write(self.input, self.input + 4, *values)
            for reg, value in ((UC_X86_REG_EBP, self.stack), (UC_X86_REG_ESP, self.stack - 128),
                               (UC_X86_REG_EBX, self.script), (UC_X86_REG_EDI, 0)):
                self.cpu.reg_write(reg, value)
            self.cpu.emu_start(start, end, count=500)
            assert self.cpu.reg_read(UC_X86_REG_EIP) == end
            assert self.read(self.input) == self.input + 20
        # 496990…496B67 将脚本 +460 的四个难度与 +480 的四个浮点按偏移复制给当前地下城。
        self.cpu.mem_write(self.manager + 0x31C, bytes(self.cpu.mem_read(self.script + 0x460, 64)))

    def multiplier(self, difficulty, total):
        """执行 493800，含 4936A0、493700 和原分段比较，返回最终 fstp 的单精度位。"""
        self.write(self.item + 0x36C, total // 2)
        self.write(self.item + 0x76C, total - total // 2)
        self.write(self.stack, self.stop + 64, self.actor, difficulty, self.stop)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.reg_write(UC_X86_REG_ECX, self.manager)
        self.cpu.emu_start(0x493800, self.stop, count=1000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        return self.read(self.result)


class ExorcismTests(unittest.TestCase):
    """用实际登记表和非对称列分别锁定真实取值与列顺序。"""

    def test_multiplier(self):
        """验证所有实际 DGN，按难度比较下界、门槛、上界前后一格和越界难度。"""
        archive = Archive.open(ROOT / "dnf-client/Script.pvf")
        listing = archive.read("dungeon/dungeon.lst")
        declarations = {}
        for path in archive.by_path:
            if not path.endswith(".dgn"):
                continue
            script = archive.read(path)
            rows = re.findall(rb"(?m)^\[evil(?: rate)?\]((?:\s+-?\d+){4})", script)
            if rows:
                name = path.removeprefix("dungeon/").encode()
                entry = re.search(rb"(\d+)\s+`" + re.escape(name) + rb"`", listing, re.I)
                declarations[int(entry[1])] = [list(map(int, row.split())) for row in rows]
        self.assertEqual(set(declarations), {62, 63, 64})
        requirements, official = declarations[62]
        self.assertTrue(all(rows == [requirements, official] for rows in declarations.values()))
        exe = DungeonExorcism()
        cases = []
        for rates in (official, [25, 15, 175, 139], [0, 0, 160, 120]):
            exe.load(requirements, rates)
            for difficulty, threshold in enumerate(requirements):
                exe.write(0x108E520, difficulty)
                self.assertEqual(exe.call(0x493670, exe.manager) & 255, 1)
                self.assertEqual(exe.call(0x4936A0, exe.manager, difficulty), threshold)
                totals = {0, 1, threshold // 2, threshold * 3 // 2}
                for ratio in (rates[0], 100, rates[2]):
                    totals.update(threshold * ratio // 100 + delta for delta in (-1, 0, 1))
                for total in sorted(totals):
                    bits = exe.multiplier(difficulty, total)
                    cases.append(" ".join(map(str, [*rates, difficulty, total, bits])))
            self.assertEqual(exe.multiplier(4, 1), 0x3F800000)
        exe.load([0, *requirements[1:]], official)
        exe.write(0x108E520, 0)
        self.assertEqual(exe.call(0x493670, exe.manager) & 255, 0)
        self.assertEqual(exe.multiplier(0, 0), 0x3F800000)
        subprocess.run(
            ["cargo", "test", "--locked", "--offline", "-p", "dnf-pvf", "--lib", "exorcism_dungeon_multiplier"],
            cwd=ROOT, check=True, env=dict(os.environ, DNF_EXORCISM_CASES="\n".join(cases)),
        )


if __name__ == "__main__":
    unittest.main()
