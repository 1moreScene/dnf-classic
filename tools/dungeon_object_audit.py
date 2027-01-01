"""离线核对 Citris60 的地下城 MAP、OBJ 工厂、动作受击框和本项目的房间入口。"""
import argparse
import hashlib
import json
import posixpath
import re
import struct
import subprocess
from collections import Counter, defaultdict
from functools import lru_cache

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from exe_disasm import ROOT, load_pe
from passive_lifecycle_evidence import registered_constructors
from town_area_resources import Archive, parse
from reference_pvf import WIDE_SHA256
from version_manifest import load_sources, sha256

EVIDENCE = ROOT / "docs/pvf-script/evidence"
PVF = ROOT / "dnf-client/Script.pvf"

# 仅描述文档中逐个复核过的回调，不按文件名或 int data 的长度猜测耐久。
REVIEW = {
    "耗尽破坏": {
        "CNSpiderSpawn", "CNRollingStone", "CNSpiner", "CNTreeCross", "CNDogPost",
        "CNActiveObserver", "CNVictim", "CNEventBarrier", "CNMobGenerator",
    },
    "耗尽换状态": {"CNGarbageCan", "CNTwistFootHold"},
    "零段移除": {"CNLightStick"},
    "战场": {"CN2StoryBox", "CNGrenselosBunker"},
    "深渊": {"CNSealedGateOfHellDungeon"},
    "受击计次": {"CNSeaGrass", "CNDarkFlowerDummy"},
    "沼泽与受体计时": {"CNVehemosSwamp"},
    "循环攻击": {"CNVehemosDigestiveObject"},
    "受击触发": {
        "CNChandelierSwitch", "CNChandelier", "CNChandelierWithSwitch",
        "CNChandelierWithAction", "CNMineTrap", "CNEntangleVineTrigger",
        "CNMinePressure", "CNHallucinationFlower", "CNVehemosWen",
    },
}


def original():
    """用既有模拟器重跑工厂，在各构造函数中按主虚表的 RTTI 读取类型与继承链。"""
    raw, _, _, offset = load_pe(ROOT / "raw-exe/DNF.exe")
    saved = json.loads((EVIDENCE / "passive-lifecycle-exe.json").read_text(encoding="utf8"))
    # 与 audit_box_monsters 一致，宽屏安装包只用于运行。工厂证据仍须匹配原档。
    digest = sha256(PVF)
    if digest == WIDE_SHA256:
        digest = sha256(load_sources()["client"] / "Script.pvf")
    if (hashlib.sha256(raw).hexdigest() != saved["exe_sha256"]
            or digest != saved["pvf_sha256"]):
        raise ValueError("EXE 或 PVF 与原版工厂证据不一致")
    allocated = registered_constructors()
    if allocated != saved["allocated_constructors"]:
        raise ValueError("610710 分派结果已改变")
    engine = Cs(CS_ARCH_X86, CS_MODE_32)

    def word(address):
        """按 PE 节表读取原映像虚拟地址上的 32 位值。"""
        return struct.unpack_from("<I", raw, offset(address))[0]

    def typename(descriptor):
        """读取 MSVC TypeDescriptor 的类名。"""
        begin = offset(descriptor + 8)
        return raw[begin:begin+128].split(b"\0")[0].decode("ascii").removeprefix(".?AV").removesuffix("@@")

    @lru_cache(None)
    def describe(ctor):
        """只接受主表写入和对应的类型描述符，未识别的构造器直接报错。"""
        address = int(ctor.split("/")[0], 16)
        start = offset(address)
        for _, _, op, args in engine.disasm_lite(raw[start:start+0x160], address):
            if op == "ret":
                break
            match = re.fullmatch(r"dword ptr \[e\w\w\], (0x[0-9a-f]+)", args)
            if op != "mov" or not match:
                continue
            table = int(match[1], 16)
            if not 0x400000 <= table < 0x400000 + len(raw):
                continue
            locator = word(table - 4)
            if word(locator + 4) != 0:
                continue
            name = typename(word(locator + 12))
            hierarchy = word(locator + 16)
            bases = word(hierarchy + 12)
            parents = [typename(word(word(bases + 4*i))) for i in range(word(hierarchy + 8))]
            if parents[0] == name and "CNRDPassiveObject" in parents:
                return name, "CNMapObject" in parents, table
        raise ValueError(f"无法识别主虚表 {ctor}")

    # 493BC1 的类型转换目标，493BFA 的回退构造器。
    assert typename(0xfc9b50) == "CNMapObject"
    assert describe("0x49c150") == ("CNMapObject", True, 0xd21404)
    return {i: c for c, ids in allocated.items() for i in ids}, describe, word


def motion_info(pvf, obj):
    """检查直接 ANI 及 ACT 主体的所有帧，另记受击触发。缺文件和无框分开。"""
    def relative(parent, path):
        """相对于声明所在 OBJ 或 ACT 定位 PVF 资源。"""
        return posixpath.normpath(posixpath.join(posixpath.dirname(parent), path.replace("\\", "/").lower()))

    def boxes(parent, path):
        """只记 DAMAGE BOX，攻击框和碰撞宽度不计。"""
        if not path:
            return "-"
        target = relative(parent, path)
        if target not in pvf.by_path:
            return "?"
        return "+" if any(b["code"] == 14 for f in parse(pvf.read(target))["frames"]
                          for b in f["boxes"]) else "0"

    direct = "".join(boxes(obj["path"], path) for path in [obj["motion"], *obj["motions"]])
    actions = []
    for action in [obj["action"], *obj["actions"]]:
        if not action:
            actions.append("-")
            continue
        path = relative(obj["path"], action)
        if path not in pvf.by_path:
            actions.append("?")
            continue
        script = pvf.read(path).decode("cp949", "replace")
        files = re.findall(r"\[BASE ANI\]\s*\x60([^\x60]+)\x60", script, re.I)
        result = "".join(boxes(path, f) for f in files) or "-"
        actions.append(result + ("!" if "[ON DAMAGE]" in script.upper() else ""))
    return direct, ",".join(actions)


def joined(values):
    """按编号稳定输出集合。"""
    return ",".join(map(str, sorted(values))) or "-"


def check_action_files(pvf):
    """枚举所有更换动作声明和未解析引用。文件可读不代表 ACT 行为已执行。"""
    fields = re.compile(r"\s*\[([A-Z]+)\]\s*(\d*)\s*`([^`]*)`")
    slots = Counter()
    owners, missing = set(), []
    empty = 0
    for path in sorted(pvf.by_path):
        if not path.endswith(".act"):
            continue
        for tail in pvf.read(path).decode("cp949", "replace").split("[CHANGE ACTION FILE]")[1:]:
            match = fields.match(tail)
            if not match:
                raise ValueError((path, tail[:80]))
            slot, index, name = match.groups()
            if bool(index) != (slot in ("DAMAGE", "ATTACK", "CUSTOM")):
                raise ValueError((path, slot, index))
            owners.add(path)
            slots[slot] += 1
            if not name:
                empty += 1
                continue
            target = posixpath.normpath(posixpath.join(posixpath.dirname(path), name.lower().replace("\\", "/")))
            if target not in pvf.by_path:
                missing.append((path, name))
    print("更换 ACT", len(owners), "文件", sum(slots.values()), "条", dict(slots), "空路径", empty, "未找到", missing)
    if (len(owners), sum(slots.values()), empty, len(missing)) != (79, 284, 4, 4):
        raise ValueError("动作替换范围已变化，请复核文件与证据")


def audit(data):
    """同时按普通行、特殊行和通道统计，地图声明和实际布局分开归属。"""
    constructors, describe, word = original()
    pvf = Archive.open(PVF)
    check_action_files(pvf)
    dungeons, maps, objects = ({int(i): v for i, v in data[key].items()}
                               for key in ("dungeons", "maps", "objects"))
    assigned = defaultdict(set)
    gates = defaultdict(set)
    for dungeon, d in dungeons.items():
        for m in d["rooms"] + d["specified"] + d["seals"]:
            if m not in maps:
                raise ValueError(f"地下城 {dungeon} 缺少地图 {m}")
            assigned[m].add(dungeon)
        for i in d["gates"]:
            gates[i].add(dungeon)
    ordinary, special = defaultdict(Counter), defaultdict(Counter)
    traps = set()
    for m, doc in maps.items():
        for i, *_ in doc["regular"]:
            ordinary[i][m] += 1
        for row in doc["special"]:
            special[row["index"]][m] += 1
            for command in row["contents"]:
                entry = command.get("Entry", {})
                if entry.get("kind") == "[trap]":
                    traps.add(entry["parameters"][0])
    placed = ordinary.keys() | special.keys()
    assert placed | gates.keys() == objects.keys()
    for i in gates.keys() | traps:
        describe(constructors[i])
    print(f"{len(constructors)} OBJ, {len(dungeons)} DGN, {len(maps)} MAP, {len(assigned)} 张有布局或明确指定, "
          f"{len(placed)} 种放置 OBJ, {len(gates)} 种通道, {len(traps)} 种绑定陷阱")
    print("普通行", sum(sum(c.values()) for c in ordinary.values()),
          "特殊行", sum(sum(c.values()) for c in special.values()),
          "直接构造 CNMapObject", sum(constructors[i] == "0x49c150" for i in placed))
    print("仅有声明或未展开", {i: d["errors"] for i, d in dungeons.items() if not d["rooms"] or d["errors"]})
    print("破坏目标", data["quests"], "通关条件", {i: d["destroy"] for i, d in dungeons.items() if d["destroy"]})
    print("未登记旧图", data["unlisted"], "完整 MAP 解析失败", len(data["failures"]),
          "额外引用", joined(data["extra"]))
    header = ("OBJ 普通行 特殊行 副本ID 普通MAP 特殊MAP 构造器 RTTI 继承或属于CNMapObject 主虚表 "
              "+194 +274 +368 普通行入口 特殊行入口 HP上限声明 HP销毁 必须破坏 实例HP 首帧受击框 int数据前9项 "
              "ANI ACT 任务ID 核对结果 OBJ路径")
    rows = [header.replace(" ", "\t")]
    categories = defaultdict(list)
    for i in sorted(placed):
        obj = objects[i]
        ctor = constructors[i]
        name, derived, table = describe(ctor)
        initial = obj["initial"] or {}
        if initial.get("dead"):
            raise ValueError((i, initial))
        direct, actions = motion_info(pvf, obj)
        regular = ordinary[i]
        extra = special[i]
        rooms = regular.keys() | extra.keys()
        origins = {d for m in rooms for d in assigned.get(m, ())}
        gate = ("隐藏" if not obj["admitted"] else "登记" if obj["registered"]
                else "HP" if obj["damageable"] else "机关" if obj["dynamic"] else "静态")
        status = next((k for k, names in REVIEW.items() if name in names), "")
        if obj["damageable"]:
            status = "已登记" if obj["registered"] else "声明HP"
        elif obj["attack_trigger"]:
            action = posixpath.join(posixpath.dirname(obj["path"]), obj["action"].lower().replace("\\", "/"))
            status = ("ACT命中触发" if b"[ON ATTACKSUCCESS]" in pvf.read(posixpath.normpath(action)).upper()
                      else "循环攻击")
        elif "!" in actions:
            status = "ACT受击触发"
        elif extra and not derived and "+" in direct + actions and not obj["dynamic"]:
            status = "特殊行回退"
        elif not status:
            status = ("有受击框待核" if "+" in direct + actions or "!" in actions
                      else "无直接框")
        categories[status].append(i)
        values = [i, sum(regular.values()), sum(extra.values()), joined(origins),
                  joined(regular), joined(extra), ctor, name, int(derived), f"{table:X}",
                  *(f"{word(table+k):X}" for k in (0x194, 0x274, 0x368)),
                  gate if regular else "-", gate if extra else "-",
                  obj["hp_max"], int(obj["hp_destroy"]), int(obj["must"]), initial.get("hp"),
                  initial.get("boxes"), ",".join(map(str, obj["int"][:9])) or "-", direct, actions,
                  joined(q[0] for q in data["quests"].get(str(i), [])), status, obj["path"]]
        rows.append("\t".join("-" if v is None else str(v) for v in values))
    for status, ids in sorted(categories.items()):
        rooms = {m for i in ids for m in ordinary[i].keys() | special[i].keys()}
        relevant = rooms & assigned.keys()
        count = sum(sum(ordinary[i].values()) + sum(special[i].values()) for i in ids)
        dgn = {d for m in relevant for d in assigned[m]}
        lines = sum(n for i in ids for group in (ordinary, special)
                    for m, n in group[i].items() if m in relevant)
        print(status, len(ids), "种", len(rooms), "图", count, "行", len(relevant), "张归属明确",
              lines, "行", len(dgn), "副本",
              joined(ids) if len(ids) < 40 else "")
    return "\n".join(rows) + "\n"


def main():
    """通过 Rust 实际解析并建立探针，重新计算清单或和已提交版本逐行核对。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    result = subprocess.check_output([
        "cargo", "--config", "profile.dev.package.dnf-game.opt-level=0", "run",
        "--locked", "--offline", "-p", "dnf-game", "--example", "dungeon_object_audit",
    ], cwd=ROOT)
    content = audit(json.loads(result))
    path = EVIDENCE / "dungeon-objects.tsv"
    if args.check:
        if path.read_text(encoding="utf8") != content:
            raise SystemExit("地下城物件核对结果已变化，请重生成并复核差异")
    else:
        path.write_text(content, encoding="utf8", newline="\n")


if __name__ == "__main__":
    main()
