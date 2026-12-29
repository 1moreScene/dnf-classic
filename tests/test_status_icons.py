"""用同版指令枚举 status_icon.img，校验入口、说明分派、实际技能及复活两席回放。"""
from collections import defaultdict
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import unittest

from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_game_windows_exe import OriginalGameWindows
from exe_disasm import load_pe

ROOT = Path(__file__).resolve().parents[1]
TABLE = ROOT / "docs/resources/status-icons.tsv"
CALLS = {
    0xA56990: [0x42B299, 0x42B4F5, 0x42C47A, 0x42F13C, 0x4C055B, 0x4D9F5A, 0x4DB330, 0x4E4680],
    0xA44790: [0x52AD20, 0x5B61A8, 0xA564C3],
    0xA562F0: [0x47E3BF, 0x47E530, 0x480005, 0x5AAC7F, 0x5AB563],
    0xA4BD00: [0x52AD3D, 0x5B61D7, 0xA564F3],
    0x52BB20: [0x529724, 0x52AD67, 0x5B5F4B, 0x5B6202, 0xA56520, 0xA567A7],
    0xA42BD0: [0x5B5EC5, 0x5B60C5, 0xA4E59C, 0xA4E77B],
    0xA42AF0: [0x5296AD, 0x52AC32],
}


def dispatch(exe):
    """正、负、零逐个送入能力分派，另含上下边界及异常状态表末尾。"""
    for kind in range(-1, 51):
        for value in (-1, 0, 1):
            yield kind, value, exe.call(0xA42BD0, exe.manager, kind, value)
    for kind in range(19):
        yield kind, exe.call(0xA42AF0, exe.manager, kind)


def inventory(exe):
    """每帧反查全部产生条件与 9E8620 跳表目标，图标顺序和词条来自同版本材料。"""
    strings = (ROOT / "dnf-client/native/ui-numbered-zh.str").read_bytes().decode("gbk", "replace")
    labels = {int(k): v.strip() for k, v in re.findall(r"^(\d+)>(.*)$", strings, re.M)}
    source = (ROOT / "crates/client/src/game_ui/active_status/change.rs").read_text()
    pairs = re.findall(r"\((\d+), (0x[0-9a-f]+)\),", source.split("const LABELS:")[1].split("];")[0])
    attrs = {int(k): labels[int(v, 16)] for k, v in pairs}
    attrs.update({9: attrs[8], 38: labels[0xa46b], 39: labels[0x9c64], 40: labels[0x9c64]})
    sources = defaultdict(list)
    amounts = defaultdict(list)
    for row in dispatch(exe):
        if row[-1] == 0x74:
            continue
        if len(row) == 3:
            kind, amount, frame = row
            amounts[kind, frame].append(amount)
        else:
            kind, frame = row
            key = {1: 0xa4, 11: 0xae}.get(kind, 0x149d + kind)
            sources[frame].append(f"异常 {kind} {labels[key]}")
    for (kind, frame), values in amounts.items():
        sign = {(-1,): "<0", (0, 1): "≥0", (-1, 0): "≤0", (1,): ">0",
                (-1, 0, 1): "任意"}[tuple(values)]
        sources[frame].append(f"能力 {kind} {attrs[kind]} {sign}")
    sources[0x5d].append("47E3BF、47E530、480005 通关经验")
    sources[0x5f].append("5AB563 " + labels[0xac74])
    sources[0x60].append("5AAC7F " + labels[0xac75])
    assert len(sources) == 72, len(sources)
    rows = ["帧（十六进制）\t9E8620 说明入口\t登记条件（能力与异常编号为十进制）", "00\t—\t常驻底图"]
    for frame in range(1, 0x74):
        selector = exe.read(0x9e8cb8 + frame - 1) & 0xff
        target = exe.read(0x9e8bfc + selector * 4)
        reason = " / ".join(sources[frame])
        if not reason:
            reason = "未找到登记入口" if target == 0x9e8bbe else f"仅说明 {labels[0x14ae]}，未找到登记入口"
        if 0x09 <= frame <= 0x0c:
            active = 0x64 + frame - 0x09
            reason += f" / 同图案的 {active:02X} 帧用于{attrs[42 + frame - 0x09]}"
        if frame == 0x5a:
            reason = "仅在 A569B3 跳过清理，未找到登记入口"
        assert (target != 0x9e8bbe) == bool(sources[frame] or frame == 0x51), hex(frame)
        rows.append(f"{frame:02X}\t{target:06X}\t{reason}")
    return "\n".join(rows) + "\n"


class StatusIcons(unittest.TestCase):
    """只分析用户本机固定版本。"""

    def test_entry_points(self):
        """完整扫描代码节的相对调用与尾跳，检出新增入口或误归类。"""
        data, base, sections, _ = load_pe(ROOT / "raw-exe/DNF.exe")
        _, _, rva, size, start = sections[0]
        found = {key: [] for key in CALLS}
        for match in re.finditer(b"[\xe8\xe9]", data[start:start + size]):
            i = match.start()
            va = base + rva + i
            target = va + 5 + struct.unpack_from("<i", data, start + i + 1)[0]
            if target in found:
                found[target].append(va)
        self.assertEqual(found, CALLS)

    def test_inventory(self):
        """逐帧核实原分派、未登记帧和说明分支。"""
        self.assertEqual(TABLE.read_text(), inventory(OriginalGameWindows()))

    def test_popup_clock(self):
        """以同版 5B60CA 选取队尾，读取 5B61A5 交付的总时间，覆盖已过期和部分经过的记录。"""
        exe = OriginalGameWindows()
        cpu, base = exe.cpu, exe.manager + 0x3000
        # 只以合成对象字段提供记录期限和时钟读数，保留队尾扫描和两次时间运算。
        for getter in (0x402180, 0xBC3B90):
            cpu.mem_write(getter, b"\x8b\x01\xc3")
        exe.write(0x1298BC8, base + 0x2000)
        exe.write(base + 0x2044, base + 0x3000, base + 0x4000)
        for rows, expected in [
            ([], 1000), ([(1000, 0)], 1500), ([(500, 0), (1500, 0)], 2000),
            ([(1000, 1000)], 1000), ([(500, 501), (1000, 900)], 600),
            ([(500, 0), (1000, 0), (2000, 0)], 2500),
        ]:
            exe.write(exe.stack + 0x1c, exe.manager)
            exe.write(exe.manager + 0x1268, base, base + len(rows) * 0x38)
            for i, (duration, elapsed) in enumerate(rows):
                exe.write(base + i * 0x38 + 8, elapsed)
                exe.write(base + i * 0x38 + 0x30, duration, i)
            cpu.reg_write(UC_X86_REG_EBP, exe.stack)
            cpu.reg_write(UC_X86_REG_ESP, exe.stack - 0x100)
            cpu.reg_write(UC_X86_REG_EBX, exe.manager)
            cpu.reg_write(UC_X86_REG_EAX, 1)
            cpu.emu_start(0x5B60CA, 0x5B61A8, count=512)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x5B61A8)
            self.assertEqual(cpu.reg_read(UC_X86_REG_ESI), expected)

    def test_life_removal(self):
        """执行 A56990、A56D80 和 A56AB0，核实注销一格后其余 38h 字节记录的真实次序。"""
        exe = OriginalGameWindows()
        base = exe.manager + 0x3000
        # 外部计时字段用空存储，末项析构不释放合成的栈外记录。
        exe.cpu.mem_write(0x52B150, b"\xc3")
        exe.write(0x1298BC8, base + 0x2000)
        exe.write(base + 0x2044, base + 0x3000, base + 0x4000)
        for frames, expected in [
            ([], []), ([0x5d], [0x5d]), ([1, 0x5d], [0x5d]),
            ([0x5d, 1, 0x3c, 0x60], [0x5d, 0x3c, 0x60]),
            ([0x5a, 0x5d, 1, 2], [0x5a, 0x5d, 2]),
        ]:
            exe.write(exe.manager + 0x1268, base, base + len(frames) * 0x38)
            for i, frame in enumerate(frames):
                exe.write(base + i * 0x38, frame)
            exe.call(0xA56990, exe.manager, 1)
            end = exe.read(exe.manager + 0x126c)
            self.assertEqual([exe.read(addr) for addr in range(base, end, 0x38)], expected)

    def test_projection(self):
        """读原 PVF、CHR、确切的 IMG、客户端和角色控制端，以普通构建配置运行。"""
        original = "\n".join(" ".join(map(str, row)) for row in dispatch(OriginalGameWindows()))
        subprocess.run(
            ["cargo", "test", "--locked", "--offline", "-p", "dnf-client", "-p", "dnf-game",
             "--lib", "--", "--include-ignored", "status_icon_", "skill_status_",
             "consumable_holy_blessing", "consumable_item_stats", "scaled_status_and_notices", "breakable_fairy",
             "touch_status_", "gunner_ordnance_reload_and_throw", "fighter_striker_gauge_",
             "revival_coin_insert"],
            cwd=ROOT, env=dict(os.environ, DNF_FAIRY_FRAMES=original), check=True,
        )
        for name in ("strong-fist", "holy-blessing"):
            png = (ROOT / f"artifacts/status-icons/{name}.png").read_bytes()
            self.assertEqual(png[:8], b"\x89PNG\r\n\x1a\n")
            self.assertEqual(struct.unpack_from(">II", png, 16), (854, 480))


if __name__ == "__main__":
    if sys.argv[1:] == ["--write"]:
        TABLE.write_text(inventory(OriginalGameWindows()))
    else:
        unittest.main()
