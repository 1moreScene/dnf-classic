"""用同版本指令和男女各自的 Stinger.skl 验证 FM-92 发射、分离和落点。"""
from __future__ import annotations

from hashlib import sha256
import json
import re
import struct
import sys

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EDI,
    UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from exe_disasm import ROOT
from item_script_research import registry
from version_manifest import load_sources

sys.path.insert(0, str(ROOT / "tests"))
from reference_game_windows_exe import OriginalGameWindows
from reference_gunner_melee_exe import skill_data
from reference_particle import OriginalParticle
from reference_pvf import Archive, CITRIS_SHA256, WIDE_SHA256
from reference_skill_exe import OriginalSkills
from test_pvp_balance import native

REPORT = ROOT / "docs/pvf-script/evidence/at_launcher_grenade.json"
SOURCE = load_sources()["client"] / "Script.pvf"
MAIN = "character/gunner/particle/subweapon/stinger.ptl"
GUNNER = "passiveobject/character/gunner/"


def numbers(raw, tag):
    """只读指定标签的数值，保持原始列顺序。"""
    return list(map(int, raw.split("[" + tag + "]")[1].split("[")[0].split()))


def ptl(pvf, path):
    """读三份只有 X 轴直线的运动模板。偏移遵守 93D260 的 103 字节块。"""
    raw = pvf.read(path).decode("cp949")
    assert raw.split().count("axis]") == 1 and "`[straight line]`" in raw
    assert "`[stop]`" in raw
    changing = "[changing term]" in raw
    if changing:
        assert "`[keep last value]`" in raw
    return struct.pack("<3i3H12iiH4iBiH2i", 0, 0, 0, 1, 0, 0,
                       *numbers(raw, "move variable 1"), *([0] * 10),
                       numbers(raw, "changing term")[0] if changing else 0, int(changing),
                       *numbers(raw, "gravity"), *numbers(raw, "rotation angle"), 0, 0, 2, 100, 100)


def factory():
    """执行 610710 实际跳转表，记录初始化前的编号、参数和女枪标志。"""
    m = OriginalGameWindows()
    records = {}

    def dispatch(cpu, pc, size, context):
        """资源已登记，分配返回测试对象，在原构造器入口截取实参。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if pc in (0x439EA0, 0x401E80):
            cpu.reg_write(UC_X86_REG_EAX, 1 if pc == 0x439EA0 else m.manager)
            cpu.reg_write(UC_X86_REG_ESP, sp + (8 if pc == 0x439EA0 else 4))
            cpu.reg_write(UC_X86_REG_EIP, m.read(sp))
        elif pc in (0x600730, 0x600820):
            assert m.read(sp + 4) == index and m.read(sp + 8) == 19
            records[str(index)] = [hex(m.read(sp) - 5), hex(pc), m.read(sp + 12)]
            cpu.emu_stop()

    m.cpu.hook_add(UC_HOOK_CODE, dispatch)
    for index in (22240, 22241, 22260, 22261):
        m.write(m.stack, m.stop, index, 19)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.cpu.emu_start(0x610710, m.stop, count=200)
    assert len(records) == 4
    return records


class Launch(OriginalGameWindows):
    """原 70F9ED、683B6D、683D9C。只提供角色、技能读取、控制权和运动模板。"""

    def __init__(self):
        """模拟无额外增益的发射者，保留写入附加区、时限、分弹和分支指令。"""
        super().__init__()
        self.actor, self.main, self.motion = (self.manager + v for v in (0x1000, 0x6000, 0x7000))
        self.write(self.actor, self.manager)
        self.write(self.main, self.manager)
        self.write(0xFC5CAC, 256, self.manager + 0x8000, 0)
        self.ptls = {}
        self.results = []
        self.layers = []
        self.reads = []
        for address, code in (
            (0x562570, "c20800"), (0x562690, "c22000"), (0x562760, "c21800"),
            (0x705590, "d9e8c20400"), (0x6FF240, "d9eec3"), (0x402180, "8b01c3"),
            (0x438B60, "d901c3"), (0x4A8E70, "c3"), (0x4FA610, "c3"),
            (0x403410, "c20800"), (0xC5ABCD, "c3"), (0x4E48A0, "c21400")
        ):
            self.cpu.mem_write(address, bytes.fromhex(code))
        for offset, code in ((0x94, "c20400"), (0x98, "c3"), (0x9C, "c3"), (0xA0, "c3"),
                             (0xCC, "c3"), (0x104, "c22800"), (0x1DC, "c3"), (0x2B4, "c3"),
                             (0x2D4, "c20400"), (0x118, "c21000"), (0x670, "c20400"), (0x75C, "8bc1c3"), (0x38, "c20400")):
            self.write(self.manager + offset, self.stop + offset)
            self.cpu.mem_write(self.stop + offset, bytes.fromhex(code))
        self.cpu.hook_add(UC_HOOK_CODE, self.capture)

    def capture(self, cpu, pc, size, context):
        """只在边界提供请求列、位置和方向，逐枚读取 4FA610 参数，保留原始运动块。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if pc in (0x562570, 0x562690, 0x562760):
            column = self.read(sp + 4)
            if pc == 0x562570:
                value = self.static[column]
                self.reads.append(["S", column])
            else:
                assert self.read(sp + 8) == self.rank
                category = self.read(sp + 24)
                self.reads.append(["L", column, category])
                value = self.level[column]
            cpu.reg_write(UC_X86_REG_EAX, value)
        elif pc == self.stop + 0x118:
            self.voice = cpu.mem_read(self.read(sp + 4), 80).decode("utf-16le").split("\0")[0]
        elif pc == self.stop + 0x670:
            assert self.read(sp + 4) == 45
            cpu.reg_write(UC_X86_REG_EAX, self.rank)
        elif pc == 0x4E48A0:
            out_x, out_y, x, y, enabled = struct.unpack("<5I", cpu.mem_read(sp + 4, 20))
            assert enabled == 1
            self.write(out_x, x)
            self.write(out_y, y)
        elif pc == 0x4A8E70:
            cpu.reg_write(UC_X86_REG_EAX, int(self.local))
        elif pc == 0x4FA610:
            owner, index, parameter, motion, _, _, n, buf = struct.unpack(
                "<8I", cpu.mem_read(sp + 4, 32))
            assert owner == self.actor and motion == self.motion
            self.results.append((index, parameter, bytes(cpu.mem_read(buf, n)),
                                 bytes(cpu.mem_read(motion, 103))))
        elif pc == self.stop + 0x2D4:
            path = cpu.mem_read(self.read(sp + 4), 128).decode("utf-16le", "ignore").split("\0")[0]
            cpu.mem_write(self.motion, self.ptls[path.lower()])
            cpu.reg_write(UC_X86_REG_EAX, self.motion)
        elif pc == self.stop + 0x104:
            layer, _, dx, dy = struct.unpack("<4i", cpu.mem_read(sp + 4, 16))
            self.layers.append([layer, dx, dy])
        elif pc == self.stop + 0x94:
            cpu.reg_write(UC_X86_REG_EAX, self.xyz[self.read(sp + 4)])
        elif pc in (self.stop + 0x98, self.stop + 0x9C, self.stop + 0xA0):
            cpu.reg_write(UC_X86_REG_EAX, self.xyz[(pc - self.stop - 0x98) // 4])
        elif pc == self.stop + 0xCC:
            cpu.reg_write(UC_X86_REG_EAX, int(self.right))
        elif pc == self.stop + 0x1DC:
            cpu.reg_write(UC_X86_REG_EAX, 60)
        elif pc == self.stop + 0x2B4:
            cpu.reg_write(UC_X86_REG_EAX, self.actor)
        elif pc == self.stop + 0x38:
            assert self.read(sp + 4) == self.actor + 0x2EA0
            cpu.reg_write(UC_X86_REG_EAX, int(self.held))
        elif pc in (0x683B9B, 0x683FD7):
            cpu.emu_stop()

    def run(self, start, end, obj, ebx, edi=0):
        """各片段按入口寄存器单独执行，不调用外部网络或渲染系统。"""
        for reg, value in ((UC_X86_REG_EBP, self.stack), (UC_X86_REG_ESP, self.stack - 0x100),
                           (UC_X86_REG_ESI, obj), (UC_X86_REG_EBX, ebx), (UC_X86_REG_EDI, edi)):
            self.cpu.reg_write(reg, value)
        self.cpu.emu_start(start, end, count=4000)
        return self.cpu.reg_read(UC_X86_REG_EIP)

    def shoot(self, female, right, rank, static, level, local=True):
        """执行技能发射，角色原点固定供左右两次对照。"""
        self.static, self.level, self.rank, self.right, self.local = static, level, rank, right, local
        self.xyz = [300, 300, 0]
        self.results.clear()
        self.reads.clear()
        self.layers.clear()
        self.write(self.actor + 0x2414, int(female))
        self.write(self.stack - 0x24, rank)
        assert self.run(0x70F9ED, 0x70FC25, self.actor, self.manager + 0x9000) == 0x70FC25
        assert len(self.results) == int(local)
        assert self.read(self.actor + 0x3A8C) == static[1]
        return self.results[0] if local else None

    def split(self, female, launch, local=True):
        """用发射参数和附加区还原来源，执行原始循环并采集各子弹的最终参数。"""
        _, parameter, data, _ = launch
        bonus, lift, count, early, latest = struct.unpack("<hhBHH", data)
        self.write(self.main + 0x87C, int(female), count, early, latest)
        self.cpu.mem_write(self.main + 0x5D8, struct.pack("<f", parameter))
        self.write(self.main + 0x5E8, bonus)
        self.write(self.main + 0x6D0, lift)
        self.write(self.main + 0x6E0, 0)
        self.results.clear()
        self.local = local
        self.xyz = [500, 300, 200]
        assert self.run(0x683D9C, 0x683F94, self.main, 0) == 0x683F94
        assert len(self.results) == (count if local else 0)
        return list(self.results)

    def uranium(self, female, right, rank, static, level, local):
        """执行 717C2A 的两阶段入口，准星目标返回缺省点，拦截 4F0D40 和 +2D0 的完整参数。"""
        self.static, self.level, self.rank, self.right, self.local = static, level, rank, right, local
        self.xyz = [300, 300, 0]
        self.reads.clear()
        self.write(self.actor + 0x2414, int(female))
        self.write(self.actor + 0x1ED4, 1000)
        self.write(self.actor + 0x2CFC, 45)
        self.write(self.actor + 0x2CF0, 0)
        end = 0x717D3A if local else 0x71A1B4
        assert self.run(0x717C2A, end, self.actor, 0, self.manager + 0x9000) == end
        sp = self.cpu.reg_read(UC_X86_REG_ESP)
        cursor = list(struct.unpack("<5i", self.cpu.mem_read(sp, 20))) if local else []
        self.write(self.actor + 0x2CF0, 1)
        end = 0x717EEF if local else 0x71A1B4
        assert self.run(0x717C2A, end, self.actor, 0, self.manager + 0x9000) == end
        if not local:
            assert not self.reads
            return self.voice
        sp = self.cpu.reg_read(UC_X86_REG_ESP)
        args = struct.unpack("<14I", self.cpu.mem_read(sp, 56))
        assert args[11] == 7 and args[13] == 0
        return dict(voice=self.voice, cursor=cursor, warning=list(args[:11]),
                    data=list(self.cpu.mem_read(args[12], args[11])), columns=list(self.reads))

    def gate(self):
        """控制权、按键与状态在最早和最晚分离时点的组合，保留原 6FFA00。"""
        rows = []
        early, latest = self.static[2:4]
        for self.local, state, self.held in ((False, 26, False), (True, 26, True),
                                            (True, 26, False), (True, 0, True)):
            self.write(self.actor + 0x1E20, state)
            self.write(self.actor + 0x35B8, 1)
            self.write(self.actor + 0x3414, 75)
            for t in (early - 1, early, latest - 1, latest):
                at = self.run(0x683B6D, self.stop, self.main, self.actor, t)
                assert at in (0x683B9B, 0x683FD7)
                rows.append([self.local, state, self.held, t, at == 0x683B9B])
        return rows


def readings(source, path, skill=75):
    """等级伤害按 60 级普通频道原 562760 换算，非伤害列直取本职业场景表。"""
    width, cols, static = skill_data(source, path)
    raw = source.read(path).decode("cp949")
    duel = raw.split("[pvp]")[1].split("[/pvp]")[0]
    etc = source.read("etc/etcparameter.etc").decode("cp949")
    vals = list(map(float, etc.split("[PVP equalization]")[1].split("[/PVP equalization]")[0].split()))
    table = [vals[i:i + 13] for i in range(0, len(vals), 13)]
    rate = float(etc.split("[PVP skill damage equalization rate]")[1].split()[0])
    caps = [max(numbers(raw, "growtype maximum level")), numbers(raw, "maximum level")[0],
            numbers(raw, "required level")[0], numbers(raw, "required level range")[0]]
    mode = OriginalSkills()
    duel_width, *duel_values = numbers(duel, "level info")
    assert width == duel_width == (3 if skill == 75 else 7)
    duel_static = numbers(duel, "static data") if "[static data]" in duel else static
    for rank in (1, 5, (60 - caps[2]) // caps[3] + 1):
        yield "dungeon", rank, static, cols[(rank - 1) * width:rank * width]
        level = duel_values[(rank - 1) * width:rank * width]
        for i, category in ([(0, 13), (1, 0)] if skill == 75 else [(0, 0), (6, 0)]):
            level[i] = native(mode, table, rate, duel_values[i::width], 60, rank, category, *caps)
        yield "pvp", rank, duel_static, level


def ai_launches(pvf, paths):
    """沿 AIC 的动作返回名取按键流，区分领队的量子爆弹和工程兵的 KEY 物件。"""
    table = "aicharacter/aicharacter.lst"
    paths.append(table)
    samples = []
    for item in registry(pvf, table):
        if item["id"] not in (25619, 25620, 25621):
            continue
        path = item["path"]
        root = path.rsplit("/", 1)[0]
        text = pvf.read(path).decode("cp949", "replace")
        quick = numbers(text, "quick skill")
        limits = numbers(text, "limit passiveobject")
        paths.append(path)
        for slot, (skill, rank) in enumerate(zip(quick[::2], quick[1::2])):
            if skill not in (45, 75):
                continue
            action = root + "/ai/action.ai"
            paths.append(action)
            if skill == 45:
                assert b"`bomb.ai`" in pvf.read(action).lower()
                action = root + "/ai/bomb.ai"
                paths.append(action)
            program = pvf.read(action).decode("cp949", "replace").lower()
            stream = "lancer" if skill == 75 else "bomb"
            assert re.search(r"\[check use skill\]\s+" + str(skill) + r"\s+", program)
            assert re.search(r"\[return str\]\s+`" + stream + r"`", program)
            key = re.search(r"`" + stream + r"`\s+`([^`]+)`", text, re.I)[1].lower()
            key = root + "/key/" + key
            paths.append(key)
            hold = re.findall(rb"`([a-z])`\s+(\d+)", pvf.read(key).lower())[-1]
            samples.append(dict(index=item["id"], skill=skill, rank=rank, slot=slot,
                                stream=stream, key=hold[0].decode("ascii"), hold_ms=int(hold[1]),
                                limits=limits))
    return samples


def report(source, project):
    """对照原 PVF 与项目条目后执行。不更改角色、客户端资源和工作区技能表。"""
    assert sha256(source.data).hexdigest() == CITRIS_SHA256
    assert sha256(project.data).hexdigest() == WIDE_SHA256
    m = Launch()
    movement = OriginalParticle()
    m.ptls = {"particle/subweapon/stinger.ptl": ptl(source, MAIN)}
    paths = [MAIN, "etc/etcparameter.etc", "passiveobject/passiveobject.lst"]
    paths.extend(path for path in source.by_path if "stinger" in path and
                 path.startswith(("character/gunner/", GUNNER)))
    for female in (False, True):
        sub = "particle/" + ("at" if female else "") + "stingersub.ptl"
        m.ptls[sub] = ptl(source, GUNNER + sub)
    results, children, uranium = [], {}, []
    constructors = factory()
    for job, name in ((5, "atgunner"), (2, "gunner")):
        table = f"skill/{name}skill.lst"
        path = next(row["path"] for row in registry(source, table) if row["id"] == 75)
        bomb = next(row["path"] for row in registry(source, table) if row["id"] == 45)
        paths.extend([table, path, bomb])
        for mode, rank, static, level in readings(source, bomb, 45):
            for right in (True, False):
                launch = m.uranium(job == 5, right, rank, static, level, True)
                assert launch["voice"] == m.uranium(job == 5, right, rank, static, level, False)
                uranium.append(dict(job=job, mode=mode, rank=rank, right=right,
                                    level=level, static=static, **launch))
        for mode, rank, static, level in readings(source, path):
            for right in (True, False):
                female = job == 5
                launch = m.shoot(female, right, rank, static, level)
                index, parameter, data, block = launch
                assert constructors[str(index)][2] == int(female)
                results.append(dict(job=job, mode=mode, rank=rank, right=right,
                                    level=level, static=static, index=index, parameter=parameter,
                                    position=list(struct.unpack_from("<iii", block)),
                                    data=list(data), layers=list(m.layers), columns=list(m.reads)))
                assert not m.shoot(female, right, rank, static, level, False)
                assert not m.split(female, launch, False)
                group = m.split(female, launch)
                if rank == 1 and mode == "dungeon":
                    rows = []
                    for child, n, payload, flight in group:
                        assert constructors[str(child)][2] == int(female)
                        m.call(0x6837D0, m.main, n, int(female))
                        rows.append(dict(index=child, order=n, data=list(payload),
                                         bomb=bool(m.read(m.main + 0x881) & 255),
                                         speed=struct.unpack_from("<i", flight, 0x12)[0],
                                         gravity=struct.unpack_from("<i", flight, 0x48)[0],
                                         rotation=list(struct.unpack_from("<3i", flight, 0x4C)),
                                         at_200=list(movement.motion(flight, 200)[:3])))
                    children[f"{job}_{int(right)}"] = rows
                if job == 5 and mode == "dungeon" and rank == 1 and right:
                    gates = m.gate()
    apcs = ai_launches(source, paths)
    hashes = {}
    for path in sorted(set(paths)):
        assert source.read(path) == project.read(path)
        hashes[path] = sha256(source.read(path)).hexdigest()
    return dict(exe=sha256((ROOT / "raw-exe/DNF.exe").read_bytes()).hexdigest(),
                original=CITRIS_SHA256, project=WIDE_SHA256, entries=hashes,
                constructors=constructors, apcs=apcs, uranium=uranium, shots=results, sub=children, gates=gates)


if __name__ == "__main__":
    REPORT.write_text(json.dumps(report(Archive.open(SOURCE), Archive.open(ROOT / "dnf-client/Script.pvf")),
                                 ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
