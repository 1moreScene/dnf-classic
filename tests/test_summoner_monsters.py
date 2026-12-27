"""Citris-60 法师召唤物 +164 初始化循环与 +60C 模式转移的隔离重放。"""
from pathlib import Path
import hashlib
import json
import re
import struct
import unittest

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_game_windows_exe import OriginalGameWindows
from reference_mage_exe import level_columns, static_columns
from reference_pvf import Archive
from item_script_research import registry

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "docs/pvf-script/evidence/summoner-monsters.json"
SKILLS = [21, 22, 23, 24, 25, 44, 45, 46, 47, 76, 77, 78, 79, 80, 82]


def native_slots():
    """从 vtable+164 定位循环。保留容器步长、列号、指针写入及结束判断，隔离角色查询。"""
    m = OriginalGameWindows()
    file = ROOT / "dnf-client/Script.pvf"
    pvf = Archive.open(file)
    sk = {e["id"]: e["path"] for e in registry(pvf, "skill/mageskill.lst")}
    mob = {e["id"]: e["path"] for e in registry(pvf, "monster/monster.lst")}
    types = json.loads((OUT.parent / "monster-native-types.json").read_text("utf8"))["monsters"]
    data = dict(exe=hashlib.sha256((ROOT / "raw-exe/DNF.exe").read_bytes()).hexdigest(),
                pvf=hashlib.sha256(file.read_bytes()).hexdigest(), monsters=[])
    actor, table, timers = m.manager + 0x1000, m.manager, m.manager + 0x5000
    m.write(actor, table)
    m.write(table + 0x1DC, m.stop + 0x300)
    m.write(table + 0x670, m.stop + 0x300)
    m.cpu.mem_write(m.stop + 0x300, bytes.fromhex("33c0c20400"))
    m.cpu.mem_write(0x562690, bytes.fromhex("c22000"))
    m.cpu.mem_write(0x50B180, b"\xc3")
    m.cpu.mem_write(0x402180, bytes.fromhex("8b01c3"))
    m.write(table + 0x618, m.stop + 0x400)
    m.cpu.mem_write(m.stop + 0x400, bytes.fromhex("c20400"))
    m.write(table + 0x6DC, m.stop + 0x500)
    m.cpu.mem_write(m.stop + 0x500, b"\xc3")

    def boundary(cpu, address, size, user):
        """仅提供原循环所读的同版 SKL 行，并记下 +618、+6DC 的调用参数。"""
        if address == 0x562690:
            col = m.read(cpu.reg_read(UC_X86_REG_ESP)+4)
            columns.append(col)
            cpu.reg_write(UC_X86_REG_EAX, values[col] if col < len(values) else 0)
        if address == m.stop + 0x400:
            modes.append(m.read(cpu.reg_read(UC_X86_REG_ESP)+4))
        if address == m.stop + 0x500:
            modes.append("initialize")

    m.cpu.hook_add(UC_HOOK_CODE, boundary)
    decoder = Cs(CS_ARCH_X86, CS_MODE_32)
    for skill in SKILLS:
        index = static_columns(pvf, sk[skill])[2]
        vtable = int(types[str(index)]["vtable"], 16)
        entry = m.read(vtable + 0x164)
        instructions = list(decoder.disasm(bytes(m.cpu.mem_read(entry, 256)), entry))
        start = next(i.address for i in instructions if "+ 0x2610]" in i.op_str)
        end = next(int(i.op_str, 16) for i in instructions if i.address > start and i.mnemonic == "jae")
        text = pvf.read(mob[index]).decode("cp949")
        count = len(re.findall(r"`[^`]*`", re.search(r"\[attack motion\](.*?)\[/attack motion\]", text, re.S)[1]))
        movement = m.read(vtable + 0x60C)
        row = dict(skill=skill, monster=index, slots=count, entry=hex(entry), mode=hex(movement),
                   loop=[hex(start), hex(end)], cooldowns=[], transitions=[])
        data["monsters"].append(row)
        for level in (1, 5, 10):
            columns = []
            values = level_columns(pvf, sk[skill], level)
            m.write(actor + 0x2610, actor, actor + count * 0x60)
            m.write(actor + 0x2BC8, timers)
            m.write(timers, *([-1] * (count+1)))
            m.write(m.stack+8, level)
            for reg, value in ((UC_X86_REG_EBX, 0 if index == 60008 else actor),
                               (UC_X86_REG_ESI, actor),
                               (UC_X86_REG_EDI, actor if index == 60008 else int(index == 60030)),
                               (UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x1000)):
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(start, end, count=3000)
            output = list(struct.unpack(f"<{count}i", m.cpu.mem_read(timers, 4*count)))
            assert m.read(timers+4*count) == 0xFFFFFFFF
            row["cooldowns"].append(dict(level=level, columns=columns, timers=output))
        # 仅执行无随机数、无其他派生调用的 +60C。50B180 公共部分独立验证。
        if index in [902, 904, 60020, 60021, 60022, 60023, 60024, 60030]:
            for mode in (0, 4, 5, 13, 24):
                for target in (0, 1):
                    modes = []
                    m.write(actor + 0x22DC, mode)
                    m.write(actor + 0x2430, target)
                    m.call(movement, actor)
                    if modes:
                        row["transitions"].append([mode, target, *modes])
    data["native_attacks"] = native_attacks(pvf, mob)
    return data


def native_attacks(pvf, paths):
    """执行 83C2E0、83BBB0、7F3A40、7F47A7。虚表仅提供测试对象及原 MOB，预警停在 +2D0。"""
    m = OriginalGameWindows()
    cpu, vt, me, scene = m.cpu, m.manager, m.manager + 0x1000, m.manager + 0x5000
    entry, records = m.manager + 0x6000, m.manager + 0x7000
    a, b, c, d = [entry + 0x100 * n for n in range(4)]
    m.write(scene + 0x10, records, records + 16)
    m.write(scene + 0x90, records, records + 16)
    m.write(records, a, b, c, d)
    m.write(me + 0xD4, scene)
    m.write(me + 0x300C, 1)
    m.write(0x102A120, 29)
    m.write(0x108C454, me)
    m.write(vt + 8, 0x408580)
    m.write(me + 0x4C8, 11)
    m.write(vt + 0x16C, 0x4BB110)
    m.write(vt + 0x1C, m.stop + 0x900)
    cpu.mem_write(m.stop + 0x900, bytes.fromhex("b801000000c3"))

    def field(slot, offset):
        """将 +98、+9C、+1D0 等对象 getter 指向测试记录的有符号字段。"""
        stub = m.stop + 0x1000 + 8 * slot
        m.write(vt + slot, stub)
        cpu.mem_write(stub, bytes([0x8B, 0x41, offset, 0xC3]))

    def row(address, x, y, team, ctrl, hidden=0):
        """按世界登记顺序写测试坐标、队伍、控制席及伪装。"""
        m.write(address, vt)
        m.write(address + 0x20, x, y, team, hidden)
        m.write(address + 0x4C8, ctrl)

    def ints(index):
        """以同版本 MOB 提供 +1D8 整数表。"""
        text = pvf.read(paths[index]).decode("cp949")
        values = re.search(r"\[int data\](.*?)\[/int data\]", text, re.S)[1]
        m.write(me + 0x100, *map(int, values.split()))

    for slot, offset in ((0x98, 0x20), (0x9C, 0x24), (0x1D0, 0x28),
                         (0x51C, 0x2C), (0x240, 0x30), (0x244, 0x34)):
        field(slot, offset)
    m.write(vt + 0x1D8, m.stop + 0x100)
    cpu.mem_write(m.stop + 0x100, bytes.fromhex("8b4424048b848100010000c20400"))
    m.write(vt + 0x2C, m.stop + 0x200)
    cpu.mem_write(m.stop + 0x200, bytes.fromhex("b801000000c20400"))
    m.write(vt + 0x2D0, m.stop + 0x300)
    cpu.mem_write(m.stop + 0x300, bytes.fromhex("c23800"))
    cpu.mem_write(0x4A8E70, bytes.fromhex("b801000000c3"))
    cpu.mem_write(0x4FB700, bytes.fromhex("8b4424048b40283b41280f95c0c20400"))
    cpu.mem_write(0x50EF20, bytes.fromhex("c21000"))
    cpu.mem_write(0xC5BA03, bytes.fromhex("8b442404c3"))
    out = {"luis": [], "king": []}

    def warning(machine, address, size, user):
        """记录子体起点、标记落点、编号、等级、方向、速度和模式，忽略测试 PTL 指针。"""
        sp = machine.reg_read(UC_X86_REG_ESP)
        args = struct.unpack("<14i", machine.mem_read(sp + 4, 56))
        results.append([*args[:7], *args[8:11]])

    cpu.hook_add(UC_HOOK_CODE, warning, begin=m.stop + 0x300, end=m.stop + 0x300)
    row(me, 400, 200, 0, 11)
    row(a, 400, 200, 1, 22, hidden=1)
    row(b, 400, 200, 200, 22)
    row(c, 100, 200, 1, 22)
    row(d, 700, 200, 1, 22)
    ints(902)
    for state in (5, 13):
        results = []
        m.write(me + 0x3012, 0)
        for requested in (state, 5, 13):
            m.call(0x83C2E0, me, requested, 0, 0, 0)
        out["luis"].append(dict(state=state, warnings=results))

    ints(904)
    table, slots, values = m.manager + 0x8000, m.manager + 0x9000, m.manager + 0xA000
    m.write(0x1298BC8, table, 0)
    m.write(table + 0x44, values, values + 0x100)
    m.write(me + 0x2610, slots)
    for i in range(6):
        m.write(slots + 0x60*i, 0, i)
    # 404540 只在原槽 3 的开启分支调用。测试记录的两份写入按相同字段表示。
    cpu.mem_write(0x404540, bytes.fromhex("8b5104c70495") + struct.pack("<II", values, (values+12)^1)
                  + bytes.fromhex("c20400"))
    row(a, 400, 200, 1, 11)
    row(b, 600, 200, 0, 22)
    row(c, 340, 280, 0, 11)
    row(d, 500, 200, 0, 11)
    for hp, casts, eats in [(151, 0, 0), (150, 0, 0), (149, 30, 9), (149, 29, 10)]:
        m.write(me + 0x30, hp, 1000)
        m.write(me + 0x300C, casts, eats)
        m.call(0x7F3A40, me)
        out["king"].append([hp, casts, eats, *[m.read(p)^p for p in (values+12, values+16)]])
    out["controlled"] = [m.call(0x7F3940, me, arg) for arg in (0, 1)]
    out["nearest"] = []
    for y in [280, 281, 282]:
        row(c, 340, y, 0, 11)
        row(d, 501, 200, 0, 11)
        m.write(m.stack + 8, 8, table)
        m.write(table + 4, values)
        m.write(values, 4)
        for reg, value in ((UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x100),
                           (UC_X86_REG_ESI, me), (UC_X86_REG_EBX, 1)):
            cpu.reg_write(reg, value)
        cpu.emu_start(0x7F47A7, 0x7F47E3, count=10000)
        out["nearest"].append([y, m.read(values)])
    return out


class TestSummonerMonsters(unittest.TestCase):
    """同一份 16h 的等级控制所有原槽。60030 首槽 -1 是原循环未写的哨兵。"""

    def test_slots(self):
        """固定 15 个技能及 45 组冷却，记录短 SKL 行、空首槽与 82 的错列边界。"""
        data = native_slots()
        self.assertEqual(data, json.loads(OUT.read_text("utf8")))
        rows = {r["monster"]: r for r in data["monsters"]}
        self.assertEqual(len(rows), 15)
        self.assertEqual(rows[60030]["cooldowns"][0]["timers"], [-1, 1500, 3000, 10000])
        self.assertEqual(rows[60024]["cooldowns"][0]["timers"], [1200, 2400, 4800])
        self.assertEqual(rows[60006]["cooldowns"][0]["timers"], [1500, 10000, 0, 0])
        self.assertIn([13, 1, 4], rows[60024]["transitions"])
        self.assertIn([13, 1, 5], rows[902]["transitions"])
        attack = data["native_attacks"]
        self.assertEqual([len(s["warnings"]) for s in attack["luis"]], [2, 1])
        self.assertEqual(attack["controlled"], [2, 2])
        self.assertEqual(attack["nearest"], [[280, 4], [281, 4], [282, 3]])
        self.assertEqual([s[-2:] for s in attack["king"]], [[1, 0], [1, 1], [0, 1], [1, 0]])


if __name__ == "__main__":
    unittest.main()
