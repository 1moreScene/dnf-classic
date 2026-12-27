"""隔离执行本地 CNFighter、受体附加与 CNSuplexSub 关键原指令，并验证 Rust 生产入口。"""
import json
import re
import struct
import subprocess
from pathlib import Path
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_EIP

from reference_fighter_skills_exe import FighterEntryOracle, dungeon_data
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]
EVIDENCE = ROOT / "docs/pvf-script/evidence/fighter-suplex.json"


class SuplexOracle(FighterEntryOracle):
    """用虚表桩替代动画、属性和位置访问，保留原始帧分支、身高修正与方向换算。"""

    def __init__(self):
        """原映像摘要在 OriginalGameWindows 验证，派生类回调复用同一映像。"""
        super().__init__()
        m = self.m
        self.target, self.effect = m.manager + 0x8000, m.manager + 0x9000
        self.scene = m.manager + 0xA000
        self.height = (0, 0)
        self.target_state = 9
        m.write(self.scene + 0x114, self.scene + 0x1000)
        m.write(self.scene + 0x1000 + 0x94, self.scene + 0x2000)
        m.write(self.target, self.table)
        m.write(self.effect + 4, self.target)
        m.write(self.effect + 0x70, self.actor)
        m.write(self.effect + 0x8C, 1)
        self.virtual_calls = {}
        for slot, count in ((0x60, 0), (0x23C, 0), (0x130, 0), (0x100, 0), (0xF0, 0), (0x3C0, 1),
                            (0x398, 0), (0x14C, 2), (0x3C8, 0), (0x3A0, 0), (0x4C, 0),
                            (0x98, 0), (0x9C, 0), (0xA0, 0), (0x8C, 3), (0x2FC, 2), (0x52C, 1)):
            stub = m.stop + 0x2000 + slot
            m.write(self.table + slot, stub)
            self.virtual_calls[stub] = slot
            m.cpu.mem_write(stub, b"\xc2" + struct.pack("<H", count * 4))
        for address, code in ((0xADABE0, "c3"), (0x521C80, "c20400"),
                              (0x402180, "8b01c3"), (0xC5C294, "83ec04db0c2458c3")):
            m.cpu.mem_write(address, bytes.fromhex(code))
        m.cpu.hook_add(UC_HOOK_CODE, self.observe)

    def observe(self, cpu, addr, size, user):
        """坐标原点统一为零，保存 +8C 三个位置参数。"""
        slot = self.virtual_calls.get(addr)
        if slot is None:
            return
        owner = cpu.reg_read(UC_X86_REG_ECX) == self.actor
        if slot == 0x8C:
            self.point = list(struct.unpack("<3i", cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP) + 4, 12)))
        value = {0x60: self.scene, 0x23C: 23 if owner else self.target_state, 0x100: self.animation if owner else 0,
                 0xF0: self.height[0 if owner else 1]}.get(slot, 0)
        cpu.reg_write(UC_X86_REG_EAX, value)

    def landing(self, dungeon, slot):
        """按原副本对象与阶段运行 4BA8D0 → 4BAB70，沿 44ED03 的全局表赋值读取路径。"""
        m = self.m
        m.write(self.scene + 0x2000 + 0x78, dungeon)
        m.call(0x4BA8D0, self.actor)
        index = m.call(0x4BAB70, self.actor, slot)
        push = 0x44ED03 + (index - 11) * 0x31
        assert m.read(push + 0x19) == 0x108C3F8 + 4 * index
        name = m.cpu.mem_read(m.read(push + 1), 160).decode("utf-16le").split("\0", 1)[0]
        return [dungeon, slot == 0, name.lower()]

    def verify_entries(self, static):
        """核对普通背摔原动作、攻击槽、声音与速度来源，跳过转职后才能发动的分支。"""
        m = self.m
        self.level = 0
        self.static = static
        m.cpu.mem_write(0x4C9380, bytes.fromhex("c20800"))
        base = m.stack + 0x400
        m.write(base + 12, base + 0x100)
        m.write(base + 0x104, base + 0x200)
        m.write(base + 0x200, 9)
        m.write(base - 0x30, 0)
        for ranges, motion, attack, sounds in (
            (((0x6EE2C0, 0x6EE5DC),), 4, 3, ["FT_HOLD"]),
            (((0x6EE93B, 0x6EEA40), (0x6EEAEF, 0x6F5D64)), 5, 4, ["FT_SUPLEX", "G_SUPLEX_START", "HOLD"]),
        ):
            self.calls.clear()
            for start, stop in ranges:
                for register, value in ((UC_X86_REG_ESI, self.actor), (UC_X86_REG_EBP, base),
                                        (UC_X86_REG_ESP, m.stack)):
                    m.cpu.reg_write(register, value)
                m.cpu.emu_start(start, stop, count=1000)
                assert m.cpu.reg_read(UC_X86_REG_EIP) == stop
            assert [args[0] for key, args in self.calls if key == "3B0"] == [motion]
            assert [args[0] for key, args in self.calls if key == "1A4"] == [attack]
            assert [args for key, args in self.calls if key == "4BC"] == [[1, 3, 1000, 1000, 0x3F800000, 0x3F800000]]
            assert [m.cpu.mem_read(args[0], 60).decode("utf-16le").split("\0", 1)[0]
                    for key, args in self.calls if key == "118"] == sounds
        assert m.read(self.actor + 0x3460) == static[0]

    def weapon_rates(self, archive):
        """按 EQU 的实际武器与损坏替身分别构造输入，执行 4C8EB0 的二、三号分支。"""
        m = self.m
        m.cpu.mem_write(0x4C4570, b"\x55")
        for table in (0xDF087C, 0xDF1044, 0xDF1844, 0xDF2044, 0xDF2844, 0xDF304C, 0xDF389C):
            assert m.read(table + 0x4C8) == 0x4BCFA0
        m.write(self.table + 0x4C8, m.read(0xDF2044 + 0x4C8))
        item = self.scene + 0x3000
        m.write(item, 0xD29DFC)
        m.write(self.actor + 0x1DD4, item)
        paths = dict(re.findall(rb"(\d+)\s+`([^`]+)`", archive.read("equipment/equipment.lst")))
        speed = re.compile(rb"\[attack speed\]\s+(-?\d+)", re.I)
        m.write(self.actor + 0x238, int(speed.search(archive.read("character/fighter/fighter.chr"))[1]))
        unit, = struct.unpack("<f", m.cpu.mem_read(0xD161C0, 4))
        values = {}
        for ident in (29000, 29001, 29300, 29600, 30200, 29900):
            text = archive.read("equipment/" + paths[str(ident).encode()].decode())
            match = speed.search(text)
            values[ident] = int(match[1]) if match else 0
        for ident in (0, 29001, 29300, 29600, 30200, 29900, 0):
            for durability in ((1, 0) if ident else (0,)):
                actual = values[ident or 29000]
                effective = values[ident if durability else 29000]
                m.write(item + 0x170 + 0x1D0, actual & 0xFFFFFFFF)
                multiplier = struct.pack("<f", 1 + effective * unit)
                m.cpu.mem_write(self.actor + 0x240, multiplier)
                normal = m.call(0x4C8EB0, self.actor, 2)
                suplex = m.call(0x4C8EB0, self.actor, 3)
                m.cpu.mem_write(self.actor + 0x240, struct.pack("<f", struct.unpack("<f", multiplier)[0] + 0.125))
                raised = m.call(0x4C8EB0, self.actor, 3)
                yield [ident, durability, normal, suplex, raised]

    def trajectory(self, owner, target, facing):
        """执行完整 5CD7E0，逐次改变主体原帧，不在 Python 中合成受体的偏移。"""
        m = self.m
        self.height = (owner, target)
        self.facing = facing
        m.write(self.effect + 0x78, -1)
        for frame in range(5):
            self.point = None
            m.write(self.animation + 0xF8, frame)
            m.call(0x5CD7E0, self.effect)
            assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop and self.point
            yield [owner, target, facing, frame, *self.point]

    def attack(self, level, values):
        """保留 6D8E00、原有符号整数除法和浮点写回，SKL 读取由实际地下城等级表注入。"""
        self.level, self.values = level, values
        self.columns.clear()
        m = self.m
        for register, value in ((UC_X86_REG_ESI, self.actor), (UC_X86_REG_EBP, m.stack + 0x400),
                                (UC_X86_REG_ESP, m.stack)):
            m.cpu.reg_write(register, value)
        m.cpu.emu_start(0x6EEA40, 0x6EEAEF, count=1000)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x6EEAEF
        assert self.columns == [["4D9B00", 2], ["4D9B00", 0]]
        return [level, m.read(self.actor + 0x244), int(struct.unpack("<f", m.cpu.mem_read(self.actor + 0x234, 4))[0])]


def samples():
    """取三十级参数和六十组高矮、方向、阶段组合，直接复核原状态和构造表。"""
    oracle = SuplexOracle()
    m = oracle.m
    assert [m.read(0x6F8890 + 4 * (state - 19)) for state in (22, 23)] == [0x6EE2C0, 0x6EE830]
    assert m.read(0xFE7FF8) == 9
    assert m.read(0xD5C2F4 + 0x194) == 0x655E90
    assert m.read(0xD5C2F4 + 0x374) == 0x655A60
    archive = Archive.open(ROOT / "dnf-client/Script.pvf")
    width, levels, static = dungeon_data(archive, "skill/fighter/suplex.skl")
    assert width == 3 and static == [300, 500]
    # 前后两个片段共享基本块边界，独立映像防止前次的停止地址留在翻译缓存。
    SuplexOracle().verify_entries(static)
    return dict(attack=[oracle.attack(i // width + 1, levels[i:i+width]) for i in range(0, len(levels), width)],
                positions=[row for a in (105, 130) for b in (40, 105, 155) for f in (0, 1)
                           for row in oracle.trajectory(a, b, f)],
                landing=[oracle.landing(dungeon, slot) for dungeon in (0, 2, 10, 14, 15, 16, 17, 40, 41)
                         for slot in (0, 1)],
                weapons=list(oracle.weapon_rates(archive)))


class Suplex(unittest.TestCase):
    """直接对照原指令及当前离线运行时。"""

    def test_grab_checks(self):
        """保留 4BC280、43E4F0、7A6FB0 和 6DA070 原分支，单独提供 ANI、动作与 +32C 的返回值。"""
        from reference_status_hit_exe import OriginalStatusHit
        m = OriginalStatusHit()
        m.elements(0)
        # +32C 写入传址的百分比，再返回独立的响应类别；用同一个桩比较两条调用路径。
        m.cpu.mem_write(m.code + 0x5180, bytes.fromhex("8b4c2404 a1") + struct.pack("<I", m.flags + 40)
                        + bytes.fromhex("8901 a1") + struct.pack("<I", m.flags + 44) + bytes.fromhex("c20800"))
        m.write_i(m.actor_table + 0x2F8, m.code + 0x51C0)
        m.write_i(m.actor_table + 0x100, m.code + 0x5200)
        ani = m.actor + 0x6000
        m.cpu.mem_write(m.code + 0x5200, b"\xb8" + struct.pack("<I", ani) + b"\xc3")
        m.write_i(ani + 0xB4, ani + 0x200)
        m.write_i(ani + 0xB8, ani + 0x230)
        m.write_i(m.actor_table + 0x308, m.read_i(0xDF2044 + 0x308))
        m.protect(m.actor + 0x211C, 0)
        m.protect(m.actor + 0x1E20, 61)
        for enabled in (0, 1):
            m.protect(m.actor + 0x1F58, enabled)
            for kind, percent, allowed in ((0, 100, 1), (1, 100, 1), (2, 100, 1),
                                           (0, 0, 0), (2, 0, 0), (3, 100, 0)):
                with self.subTest(enabled=enabled, kind=kind, percent=percent):
                    m.write_i(m.flags + 40, percent)
                    m.write_i(m.flags + 44, kind)
                    self.assertEqual(m.call(0x4BC280, [m.actor, 0], m.actor) & 255, allowed)
                    self.assertEqual(m.call(0x4BC280, [m.actor, 1], m.actor) & 255, allowed * enabled)
                    check = m.read_i(0xDF2044 + 0x310)
                    self.assertEqual(m.call(check, [m.actor], m.actor) & 255, allowed)
                    fighter = m.read_i(0xDF2044 + 0x30C)
                    self.assertEqual(m.call(fighter, [m.actor, 0], m.actor) & 255, 0)

    def test_target_state(self):
        """保持施放者为 23，依次模拟受体 05 未到、到达、已解抓，只有中段允许写位置。"""
        oracle = SuplexOracle()
        m = oracle.m
        oracle.facing = 1
        oracle.height = (105, 40)
        for state in (0, 9, 4):
            oracle.target_state = state
            oracle.point = None
            m.write(oracle.effect + 0x78, -1)
            m.write(oracle.animation + 0xF8, 0)
            m.call(0x5CD7E0, oracle.effect)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), m.stop)
            self.assertEqual(oracle.point is not None, state == 9)

    def test_original(self):
        """不依赖 Rust 计算原版期待。"""
        self.assertEqual(samples(), json.loads(EVIDENCE.read_text(encoding="utf-8")))

    def test_runtime(self):
        """从实际角色的快捷键、动作通知、目标及对象工厂推进至注销。"""
        subprocess.run(["cargo", "test", "--locked", "--offline", "-p", "dnf-game", "--lib", "fighter_suplex_"],
                       cwd=ROOT, check=True)


if __name__ == "__main__":
    unittest.main()
