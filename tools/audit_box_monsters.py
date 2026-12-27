"""核对登记 MAP 的 [special passive object] 中每一条 [monster] 及其来源实例。"""
import argparse
import hashlib
import json
import posixpath
import re
import subprocess
import sys
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CLIENT = ROOT / "dnf-client"
sys.path.insert(0, str(ROOT / "tests"))
from reference_pvf import Archive, WIDE_SHA256
from version_manifest import load_sources, sha256


def load_inputs(example):
    """核对同版指纹，并复用项目的 MAP 解析器、迷宫展开和实际 OBJ 首帧探针。"""
    evidence = json.loads((ROOT / "docs/pvf-script/evidence/breakable-exe.json").read_bytes())
    source = CLIENT / "Script.pvf"
    # 宽屏版改过 MAP 的通道和地砖。Python 用原版生成期望值，Rust 仍读取实际安装的地图和配套清单。
    if sha256(source) == WIDE_SHA256:
        source = load_sources()["client"] / "Script.pvf"
    for path, field in [(ROOT / "raw-exe/DNF.exe", "exe_sha256"), (source, "pvf_sha256")]:
        if sha256(path) != evidence[field]:
            raise ValueError(f"{path} 与可破坏物件的证据版本不同")
    command = [str(example.resolve())] if example else [
        "cargo", "--config", "profile.dev.package.dnf-game.opt-level=0", "run",
        "--locked", "--offline", "-p", "dnf-game", "--example", "dungeon_object_audit",
    ]
    raw = subprocess.check_output(command, cwd=ROOT)
    return Archive.open(source), json.loads(raw)


def check_monsters(pvf, indices):
    """按 monster.lst 核实 MOB 可以读取，并核对已登记的脚本摘要。"""
    paths = {int(i): posixpath.normpath("monster/" + p.lower().replace("\\", "/"))
             for i, p in re.findall(r"(\d+)\s+`([^`]+)`", pvf.read("monster/monster.lst").decode("cp949"))}
    scripts = {}
    for group in ("monsters", "deaths"):
        scripts.update(json.loads((CLIENT / f"dungeon-{group}-resources.json").read_bytes())["scripts"])
    for index in sorted(indices):
        path = paths[index]
        if not 0 <= index <= 65535 or hashlib.sha256(pvf.read(path)).hexdigest() != scripts.get(path):
            raise ValueError(f"MOB {index} 登记或摘要有误 {path}")


def dungeon_commands(data, dungeon):
    """按迷宫、明确指定和封印房间去重，区分没有箱内怪与没有任何特殊行。"""
    layout = data["dungeons"][str(dungeon)]
    rooms = set(layout["rooms"] + layout["specified"] + layout["seals"])
    kinds = Counter()
    for room in rooms:
        for row in data["maps"][str(room)]["special"]:
            for command in row["contents"]:
                kind = "[hellparty]" if "HellParty" in command else command["Entry"]["kind"]
                kinds[kind] += 1
    print("DGN", dungeon, "地图数", len(rooms), "特殊物件指令", dict(sorted(kinds.items())),
          "未展开的布局", layout["errors"])


def audit(pvf, data, details):
    """保留未抽取的指令和重复模板，按通知 29 的特殊物件行号逐一核对。"""
    normal = defaultdict(set)
    for dungeon, layout in data["dungeons"].items():
        if layout["normal"]:
            for room in layout["rooms"]:
                normal[room].add(int(dungeon))
    rows = []
    excluded = []
    indices = set()
    for room in sorted(map(int, data["maps"])):
        for line, row in enumerate(data["maps"][str(room)]["special"]):
            commands = [c["Entry"]["parameters"] for c in row["contents"]
                        if c.get("Entry", {}).get("kind") == "[monster]"]
            if not commands:
                continue
            obj = row["index"]
            definition = data["objects"][str(obj)]
            initial = definition["initial"] or {}
            if not (line <= 255 and definition["registered"] and definition["admitted"]
                    and not initial.get("dead") and (initial.get("hp") or 0) > 0
                    and initial.get("boxes", 0) > 0 and definition["int"][:2] == [1, 1]):
                raise ValueError(f"MAP {room} 特殊行 {line} OBJ {obj} 请复查绑定和破坏条件")
            rows.append((room, obj, len(commands)))
            for command in commands:
                mob, level, numerator, denominator, _ = command
                indices.add(mob)
                # rewards/buildings.rs 的参数范围。此处不执行随机抽取。
                if not (1 <= level <= 200 and numerator >= 0 and denominator > 0):
                    excluded.append((room, line, obj, command))
            if details:
                print(f"MAP {room} box_index {line} OBJ {obj} {row['position']} "
                      f"普通布局 {sorted(normal.get(room, ()))} [monster] {commands}")
    check_monsters(pvf, indices)
    for label, group in [("登记图", rows), ("普通入口的布局", [r for r in rows if r[0] in normal])]:
        print(label, "MAP", len({r[0] for r in group}), "特殊行", len(group),
              "指令", sum(r[2] for r in group), "各行条数分布", dict(sorted(Counter(r[2] for r in group).items())))
    print("OBJ 及行数", dict(sorted(Counter(r[1] for r in rows).items())), "MOB 种数", len(indices))
    print("普通布局 DGN", sorted({d for room, _, _ in rows for d in normal.get(room, ())}))
    print("服务端参数范围外", excluded)
    if excluded != [(16101, i, 8496, [1, 50, 100, -1, -1]) for i in range(5)]:
        raise ValueError("参数范围外的声明有变化，请复核参考服的处理")
    if (len(data["maps"]), len({r[0] for r in rows}), len(rows), sum(r[2] for r in rows),
            len(indices)) != (1354, 321, 709, 821, 36):
        raise ValueError("登记图或箱内怪物覆盖范围有变化，请复核")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--example", type=Path, help="使用已构建的 dungeon_object_audit 可执行文件")
    parser.add_argument("--details", action="store_true", help="逐行列出绑定位置、普通布局及原始指令")
    parser.add_argument("--dungeon", nargs="+", type=int, default=[], help="另列指定 DGN 的全部特殊物件指令分布")
    args = parser.parse_args()
    pvf, data = load_inputs(args.example)
    audit(pvf, data, args.details)
    for dungeon in args.dungeon:
        dungeon_commands(data, dungeon)
