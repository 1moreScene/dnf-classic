"""逐一回放 monster.lst，分别报告真实摆放、隔离出生、思考选槽和强制动作。"""
import argparse
import collections
import csv
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tests"))
from test_monster_ai_registry import OUT, EVIDENCE
from test_monster_audit import OUT as MAP, MonsterAudit
from reference_ani import parse as parse_ani
from reference_pvf import Archive


def read_rows(path):
    """检查每个测试样本都留下完整结果，拒绝只覆盖批次的一部分。"""
    rows = list(map(json.loads, path.read_text().splitlines()))
    errors = [r for r in rows if "error" in r]
    if errors:
        raise ValueError(errors[:10])
    return rows


def replay(directory, cases, report_only, **options):
    """同一回放入口支持实际地图和隔离场地，复查已有输出时要求样本完全匹配。"""
    if not report_only:
        directory.mkdir(exist_ok=True, parents=True)
        (directory / "cases.json").write_text(json.dumps(cases))
        (directory / "combat.jsonl").unlink(missing_ok=True)
        program = os.environ.get("DNF_MONSTER_AI_TEST_PROGRAM")
        cmd = [program] if program else [
            "cargo", "test", "--offline", "--locked", "-p", "dnf-game", "--lib", "--"]
        subprocess.run([*cmd, "--ignored", "monster_action_audit"], check=True, cwd=ROOT,
                       env={**os.environ, "MONSTER_AUDIT": str(directory), **options})
    rows = read_rows(directory / "combat.jsonl")
    if [r["case"] for r in rows] != cases:
        raise ValueError(f"{directory} 样本不符")
    return rows


def numbers(values):
    """保留原槽号，空集合标记为横线。"""
    return ",".join(map(str, sorted(set(values)))) or "-"


def decision_check(index):
    """对应 ai/audit.rs 的独立条件选槽断言。只有四档测试均通过才会生成报告。"""
    if index in (61134, 61137, 61138, 61139):
        return "目标状态 8", {0}
    if index == 61329:
        return "命令 1", {3}
    if index in (*range(61513, 61520), 61521):
        return "区域内恰有一个敌方 61520", {0}
    return "-", set()


def slot_report(rows, names, selected, followups):
    """按编号和原槽合并不同出生类型。脚本单独选槽与实际回放观测分栏，未覆盖项保留入口分类。"""
    by_slot = {}
    for r in rows:
        n, rank = r["id"], r["difficulty"]
        config = r["instance"]
        for slot in config["skills"]:
            item = by_slot.setdefault((n, slot), {"enabled": [], "action": [], "event": [],
                                                 "script": config["script"], "witness": {}, "sources": set()})
            for origin in config["sources"].get(str(slot), ()):
                item["sources"].add(origin)
            if slot in config["enabled"]:
                item["enabled"].append(rank)
            if config["script"]:
                for k, root in (("action", 2), ("event", 0)):
                    if slot in r["roots"][root]["returns"]:
                        item[k].append(rank)
        for slot, *witness, cooling in config["probes"]:
            key = (*witness, numbers(cooling))
            by_slot[n, slot]["witness"].setdefault(key, []).append(rank)
    count = collections.Counter()
    with (OUT / "monster-ai-slots.tsv").open("w") as file:
        table = csv.writer(file, delimiter="\t", lineterminator="\n")
        table.writerow(["编号", "名称", "原槽", "初始启用难度", "攻击树返回难度", "事件树返回难度",
                        "回放或专项选取", "独立选槽输入（难度 入口 HP 上限 横距 纵距 目标状态 首次随机值 冷却原槽）",
                        "强制播放其他槽后也出现本槽（起始槽）", "已装入 ACT 声明的自身换招来源", "未观察到选取的原槽分类"])
        for (n, slot), item in sorted(by_slot.items()):
            observed = (n, slot) in selected
            other = item["witness"]
            if observed or other:
                label = "-"
            elif not item["script"]:
                label = "原生初始开启" if item["enabled"] else "原生初始关闭"
            elif item["action"]:
                label = "攻击树有返回"
            elif item["event"]:
                label = "仅事件树有返回"
            else:
                label = "两树都无返回"
            count[label] += 1
            detail = " / ".join(numbers(ranks) + " " + " ".join(map(str, w))
                                for w, ranks in other.items())
            table.writerow([n, names[n], slot, *[numbers(item[k]) for k in ("enabled", "action", "event")],
                            int(observed), detail or "-", numbers(followups[n, slot]),
                            " / ".join(sorted(item["sources"])) or "-", label])
    print("包含四档独立选槽的不同原槽数", count.pop("-"))
    print("剩余原槽的入口", dict(count))


def summarize(report_only):
    """从登记全集扣除地图已验证的怪物。领主 APC 的编号不占用 MOB 的登记位。"""
    rows = read_rows(OUT / "registry.jsonl")
    registry = {r["id"]: r for r in rows if r["difficulty"] == 0}
    with EVIDENCE.open() as file:
        names = {int(r["编号"]): r["名称"] for r in csv.DictReader(file, delimiter="\t")}
    if names.keys() != registry.keys() or len(rows) != 4 * len(names) or {
        (r["id"], r["difficulty"]) for r in rows
    } != {(n, rank) for n in names for rank in range(4)}:
        raise ValueError("登记表或四档结果不全")
    cases = json.loads((MAP / "cases.json").read_text())
    catalog = json.loads((MAP / "catalog.json").read_text())
    MonsterAudit().check_plays(catalog, cases)
    actual = [r for r in read_rows(MAP / "combat.jsonl") if r["case"][5] != 8]
    seen = {r["case"][3] for r in actual}
    room = next(r for r in cases if r[3] == 1 and r[5] == 0)
    todo = [[r.get("table_key", room[0]), *room[1:3], n, r["level"], 0]
            for n, r in registry.items() if n not in seen]
    extra = replay(OUT / "extra", todo, report_only, MONSTER_ISOLATED="1")
    targets = {61419: {0}, 61420: {0}, 61520: {0, 1, 2}}
    hp = replay(OUT / "hp", [r for r in cases if r[3] in targets], report_only, CHARNAK_REACTIONS="1")
    reactions = {r["case"][3]: {k for p in r["reactions"] for k in p["states"]} for r in hp}
    if reactions != targets:
        raise ValueError(f"血量变化选槽 {reactions}")
    pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
    report = OUT / "monster-ai-replay.tsv"
    observed, forced, dormant, selected = set(), set(), [], set()
    followups = collections.defaultdict(set)
    with report.open("w") as file:
        table = csv.writer(file, delimiter="\t", lineterminator="\n")
        table.writerow(["编号", "名称", "场地", "地下城键", "MAP", "行", "等级", "类型", "初始启用",
                        "自然选槽", "距离与种子补测", "降血补测", "受击事件", "单独改变条件", "条件选槽", "双向强制回放", "本场景未选槽", "启用槽未退出"])
        for r in sorted(actual + extra, key=lambda x: x["case"][3]):
            dungeon, room_id, line, n, level, kind = r["case"]
            observed.add(n)
            enabled = {s["slot"] for s in r["slots"] if s["enabled"]}
            slots = {s["slot"] for s in r["slots"]}
            if slots != set(registry[n]["instance"]["skills"]):
                raise ValueError((n, "原槽不一致", slots, registry[n]["instance"]["skills"]))
            forced.update((n, k) for k in slots)
            natural = set(r["natural"]["states"])
            probes = {k for p in r["probes"] for k in p["states"]}
            events = {v[-1] for v in r["counters"]}
            low = reactions.get(n, set())
            condition, check = decision_check(n)
            decided = natural | probes | events | low | check
            if not decided <= slots:
                raise ValueError((n, "选槽不在动作表内", decided - slots))
            selected.update((n, k) for k in decided)
            if slots and not decided:
                dormant.append(n)
            loops = set()
            for skill in r["slots"]:
                # 强制动作退场后可能继续处理独立物件。这一列只记录先后关系，不断言直接调用。
                for play in skill["plays"]:
                    for other in set(play["states"]) - {skill["slot"]}:
                        followups[n, other].add(skill["slot"])
                if len(skill["plays"]) != 2:
                    raise ValueError((n, skill["slot"], "缺失回放方向"))
                if skill["enabled"] and any(not p["exited"] for p in skill["plays"]):
                    params = parse_ani(pvf.read(skill["body"]))["global_parameters"]
                    if not any(p["tag"] == "[LOOP]" and p["value"]["value"] for p in params):
                        raise ValueError((n, skill["slot"], "非循环动作未退出"))
                    loops.add(skill["slot"])
            table.writerow([n, names[n], "实际摆放" if n in seen else "隔离", dungeon, room_id, line,
                            level, kind, *map(numbers, (enabled, natural, probes, low, events)), condition,
                            *map(numbers, (check, slots, slots - decided, loops))])
    if observed != names.keys():
        raise ValueError(("回放编号不全", observed ^ names.keys()))
    print(f"{len(observed)} 个登记编号，实际摆放 {len(seen)}，隔离 {len(extra)}，双向回放 {len(forced)} 个不同原槽")
    print(f"观察到选取的原槽 {len(selected)}，未观察到选取的原槽 {len(forced - selected)}")
    print("有动作但在这些场景中未选槽", numbers(dormant))
    slot_report(rows, names, selected, followups)
    print(report)


def main():
    """默认重新运行登记和地图检查。只汇总时使用当前工作目录下同一轮生成的结果。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--report-only", action="store_true", help="校验并汇总本轮现有的全部回放")
    args = parser.parse_args()
    if not args.report_only:
        for script in ("test_monster_ai_registry.py", "test_monster_audit.py"):
            subprocess.run([sys.executable, ROOT / "tests" / script], cwd=ROOT, check=True)
    summarize(args.report_only)


if __name__ == "__main__":
    main()
