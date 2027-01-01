"""核对战场费用、原版天平、技能伤害和正式游戏的八席战斗。"""
import json
import os
from pathlib import Path
import struct
import subprocess
import unittest

from reference_pvf import Archive
from reference_skill_exe import OriginalSkills
from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)

ROOT = Path(__file__).resolve().parents[1]


def war_tables(archive):
    """独立按脚本的 99×13 顺序解出最低等级、基准等级和倍率，不复用 Rust 的字段展开。"""
    fields = iter(archive.read("etc/warroomequalize.tbl").split())
    assert next(fields) == b"[equalization]"
    for index in range(int(next(fields))):
        lo, hi = int(next(fields)), int(next(fields))
        assert next(fields) == f"<4::war_room_equilize_{index:02d}>".encode()
        rows = [[float(next(fields)) for _ in range(13)] for _ in range(99)]
        yield lo, hi, rows
    assert list(fields) == [b"[/equalization]", b"[slave", b"hp", b"equalization]", b"0.6"]


def install_skill(x, archive):
    """按上挑真实学习上限与四列参数准备 562760，保留 44A0D0 和 B27FE0 的场景判定与寻址。"""
    data = archive.read("skill/swordman/upperslash.skl")

    def numbers(tag):
        """只取对应标签后的连续整数。"""
        return list(map(int, data.split(b"[" + tag + b"]", 1)[1].split(b"[", 1)[0].split()))

    x.write_i(0x108BDD8, x.actor)
    x.protect(x.actor + 0x18, 6)
    for offset, tag in ((0x20, b"maximum level"), (0x38, b"required level"),
                        (0x40, b"required level range"), (0x178, b"growtype maximum level")):
        x.protect(x.skill + offset, max(numbers(tag)))
    # 隔离塔与另一场景的判定。浮点槽位使用 OriginalSkills 共用的单精度读接口。
    for address in (0x43FBB0, 0x442220):
        x.cpu.mem_write(address, bytes.fromhex("31c0 c3"))
    x.write_i(0x108D90C, 1)
    x.cpu.mem_write(0x108D904, struct.pack("<f", 0.5))
    rate = archive.read("etc/etcparameter.etc").split(b"[PVP skill damage equalization rate]")[1].split()[0]
    x.cpu.mem_write(0xFD28E8, struct.pack("<f", float(rate)))
    width, *entries = numbers(b"level info")
    columns = [entries[i::width] for i in range(width)]
    x.write_vector(x.skill + 0x23C, columns, 16, lambda at, col: x.write_vector(at, col, 8, x.protect))
    return width


def native_rows(archive):
    """把每档各行放入私有映像，直接调用原天平读取和技能固定伤害、百分比入口。"""
    x = OriginalSkills()
    width = install_skill(x, archive)
    fees = archive.read("etc/wararea.etc").split(b"[door fee]")[1].split(b"[/door fee]")[0].split()
    x.cpu.mem_write(0x1163E88, struct.pack(f"<{len(fees)}I", *map(int, fees)))

    def write_row(at, row):
        """保留原来的 104 字节行距和 8 字节列距。"""
        for col, value in enumerate(row):
            x.cpu.mem_write(at + 8 * col, struct.pack("<f", value))

    result = []
    for index, (lo, hi, rows) in enumerate(war_tables(archive)):
        slot = x.allocate(20)
        x.write_i(0x1163DA0, slot)
        x.cpu.mem_write(slot, struct.pack("<hh", lo, hi))
        x.write_vector(slot + 4, rows, 104, write_row)
        assert x.call(0xB27640, [index + 2]) == (2500, 10000, 30000)[index]
        for level in (-1, 1, lo, hi, 99):
            for column in range(13):
                rate = x.call(0x44A0D0, [level, column, 0], floating=True)
                expected = 1.0 if level == -1 else rows[level - 1][column]
                assert struct.pack("<f", rate) == struct.pack("<f", expected)
        for level in (lo, hi):
            for rank in (1, 5, 10):
                x.protect(x.skill + 0x31C, rank)
                for column in range(width):
                    values = [x.call(0x562760, [column, rank, 0, level, level, cat]) for cat in (13, 0)]
                    result.append([index, level, rank, column, *values])
    return result


class WarRoomPvf(unittest.TestCase):
    """同时检验原始指令、Rust 资源接口和实际战斗消费者。"""

    def test_passive_durability(self):
        """执行 B28F52 的正生命门和两次 x87 乘法，虚函数只提供对象的最大值和相邻字段地址。"""
        x = OriginalSkills()
        hp = x.allocate(12)
        x.write_i(x.actor_table + 0x244, x.code + 0xA40)
        x.write_i(x.actor_table + 0x35C, x.code + 0xA50)
        x.cpu.mem_write(x.code + 0xA40, b"\xa1" + struct.pack("<I", hp + 4) + b"\xc3")
        x.cpu.mem_write(x.code + 0xA50, b"\xb8" + struct.pack("<I", hp) + b"\xc3")
        # 天平读取独立由 native_rows 覆盖。此处提供基准行生命倍率和 TBL 的从属倍率。
        x.cpu.mem_write(0x451290, bytes.fromhex("d905") + struct.pack("<I", hp + 8) + bytes.fromhex("c20800"))
        x.cpu.mem_write(hp + 8, struct.pack("<f", 7.0))
        x.cpu.mem_write(0x1076BC8, struct.pack("<f", 0.6))
        for current, maximum, expected in ((7, 0, (7, 0)), (699, 700, (2935, 2940))):
            x.cpu.mem_write(hp, struct.pack("<2i", current, maximum))
            x.cpu.reg_write(UC_X86_REG_EBP, 0x200F000)
            x.cpu.reg_write(UC_X86_REG_ESP, 0x200EE00)
            x.cpu.reg_write(UC_X86_REG_ESI, x.actor)
            x.cpu.reg_write(UC_X86_REG_EDI, x.actor)
            x.cpu.emu_start(0xB28F52, 0xB28FB4, count=1000)
            self.assertEqual(x.cpu.reg_read(UC_X86_REG_EIP), 0xB28FB4)
            self.assertEqual(struct.unpack("<2i", x.cpu.mem_read(hp, 8)), expected)

    def test_room_host(self):
        """直接验证 57B19F 的八席首次选举、非房主离席和房主离席。"""
        x = OriginalSkills()
        room, network = x.allocate(0xAC), x.allocate(0x40)
        # 只提供 BDEC50 的网络对象单例，保留原选举循环、离席检查及实际写入。
        x.cpu.mem_write(0xBDEC50, b"\xb8" + struct.pack("<I", network) + b"\xc3")
        x.cpu.reg_write(UC_X86_REG_EBP, 0x200F000)
        x.cpu.reg_write(UC_X86_REG_ESP, 0x200EE00)
        x.cpu.reg_write(UC_X86_REG_EBX, room)
        seats = [0xFFFF, 43, 0xFFFF, 31, 0xFFFF, 0xFFFF, 0xFFFF, 12]
        x.cpu.mem_write(room + 0x2C, struct.pack("<8I", *seats))
        x.cpu.emu_start(0x57B19F, 0x57B1E4, count=1000)
        self.assertEqual(x.cpu.reg_read(UC_X86_REG_EIP), 0x57B1E4)
        self.assertEqual(struct.unpack("<I", x.cpu.mem_read(network + 0x28, 4))[0], 1)
        for leaving, expected in ((3, 1), (1, 7)):
            x.write_i(room + 0x2C + 4 * leaving, 0xFFFF)
            x.cpu.reg_write(UC_X86_REG_EDI, room)
            x.cpu.reg_write(UC_X86_REG_ESI, leaving)
            x.cpu.emu_start(0x57AF84, 0x57AFC4, count=1000)
            self.assertEqual(x.cpu.reg_read(UC_X86_REG_EIP), 0x57AFC4)
            self.assertEqual(struct.unpack("<I", x.cpu.mem_read(network + 0x28, 4))[0], expected)

    def test_resume_seed(self):
        """原 57ADF0 查席，57ACA0 查 KP，57AAB0 数人。保留休战后到定位调用之前的全部种子指令。"""
        x = OriginalSkills()
        room, module = x.allocate(0xAC), x.allocate(0x100)
        x.write_i(0x10DC638, room)
        x.write_i(0x10DC134, x.actor)
        x.write_i(x.actor_table + 0x44, x.code + 0xA40)
        # 角色的 +44 只返回本人编号。低席空缺时仍保留席 7 的真实下标。
        x.cpu.mem_write(x.code + 0xA40, bytes.fromhex("b825000000 c3"))
        x.protect(0x10DC180, 37)
        x.write_i(room + 8, 17)
        x.write_i(module + 0x70, 1)
        x.write_i(module + 0xA8, 9)
        for skip, kp in ((0, 20), (3, 0xFFFFFFFF)):
            for seat in range(8):
                x.write_i(room + 0x2C + 4 * seat, 0xFFFF if seat < skip else 30 + seat)
            x.write_i(room + 0x80 + 4 * 7, kp)
            x.cpu.reg_write(UC_X86_REG_ESI, module)
            x.cpu.reg_write(UC_X86_REG_EBP, 0x200F000)
            x.cpu.reg_write(UC_X86_REG_ESP, 0x200EE00)
            x.cpu.emu_start(0xB29515, 0xB29564, count=10000)
            self.assertEqual(x.cpu.reg_read(UC_X86_REG_EIP), 0xB29564)
            self.assertEqual(x.cpu.reg_read(UC_X86_REG_EDI), ((37 + 17) * (7 + 1) * 9 + kp + 8 - skip) & 0xFFFFFFFF)

    def test_native_and_battle(self):
        """对照三档原版结果，随后推进待机、开战、生成、控制席交接和结算。"""
        cases = native_rows(Archive.open(ROOT / "dnf-client/Script.pvf"))
        self.assertEqual(len(cases), 72)
        env = dict(os.environ, DNF_WARROOM_REFERENCE=json.dumps(cases))
        env.setdefault("CARGO_PROFILE_TEST_DEBUG", "0")
        env.setdefault("CARGO_TARGET_DIR", str(ROOT / "target/warroom-game"))
        command = ["cargo", "test", "--locked", "--offline"]
        for name in ("game", "pvf", "protocol"):
            command += ["--config", f"profile.test.package.dnf-{name}.opt-level=0"]
        command += ["-p", "dnf-game", "--lib", "--", "war_room", "dungeon::battle::control::tests::",
                    "apc_tower_summon_health", "fighter_nen_guard_peer_hp_and_tail", "--test-threads=1"]
        subprocess.run(command, cwd=ROOT, env=env, check=True)


if __name__ == "__main__":
    unittest.main()
