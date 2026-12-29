"""对照原始脚本、实际窗口控件和隔离 MySQL 频道，生成逐任务、逐等级审计表。"""
import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tests"))
from reference_pvf import Archive

OUT = ROOT / "artifacts/quest-audit"
JOBS = ("swordman", "fighter", "gunner", "mage", "priest", "at gunner")
GROWTH = (0, 1, 2, 3, 4, 17, 18, 19, 20)


def fields(text):
    """保留重复段和引号中的空格，特别是女枪手、奖励种类和并列前置。"""
    for key, body in re.findall(r"(?ms)^\[([^/\]\r\n][^\]\r\n]*)\](.*?)(?=^\[|\Z)", text):
        yield key, re.findall(r"\x60[^\x60]*\x60|\S+", body)


def scripts(pvf, kind):
    """独立读取索引中的脚本，只读需要的宠物装备。"""
    for key, raw in re.findall(rb"(?m)^\s*(\d+)\s+\x60([^\x60]+)\x60", pvf.read(f"{kind}/{kind}.lst")):
        path = raw.decode("cp949").lower()
        if kind == "equipment" and not path.startswith("creature/"):
            continue
        yield int(key), pvf.read(kind + "/" + path).decode("cp949")


def pairs(numbers):
    """配对物品编号、数量并拒绝残缺数据。"""
    return [list(p) for p in zip(numbers[::2], numbers[1::2], strict=True)]


def profiles(f):
    """按 QST 职业元组及目标表逐一列出能通过条件的职业编码，包括用于边界测试的编码。"""
    change = int(f.get("job change quest", [0])[0])
    targets = f.get("target character", [])
    rows = list(zip(targets[::3], targets[1::3], targets[2::3], strict=True))
    job = f.get("job", [None])[0]
    grow = f["grow type"][0]
    if not rows or job or grow != "-1":
        rows.append((job, grow, "-1"))
    for j, name in enumerate(JOBS):
        for g in GROWTH:
            if (change == 1 and g) or (change == 2 and not 0 < g < 16):
                continue
            if any((not k or k[2:-2] in ("all", name)) and int(t) in (-1, g % 16)
                   and int(a) in (-1, g // 16) for k, t, a in rows):
                yield [j, g]


def catalog(pvf):
    """从 PVF 独立提取审计字段，隐藏与活动限制保留在总表中。"""
    pets = {}
    for key, src in scripts(pvf, "equipment"):
        f = dict(re.findall(r"\[([^\]]+)\]\s+(-?\d+)", src))
        if f.get("sub type") == "0" and "creature species" in f:
            pets.setdefault(int(f["creature species"]), key)
    params = dict(fields(pvf.read("quest/questparameter.etc").decode("cp949")))
    diff = params["difficulty"]
    weights = dict(zip(diff[::2], map(int, diff[1::2]), strict=True))
    rows = {}
    for key, src in scripts(pvf, "quest"):
        tags = list(fields(re.sub(r"//[^\r\n]*", "", src)))
        f = dict(tags)

        def numbers(tag):
            """读取可选的整数列表。"""
            return list(map(int, f.get(tag, [])))

        def number(tag, default=None):
            """缺失的单值保留未声明状态。"""
            return int(f[tag][0]) if tag in f else default

        alt = f.get("collision reward int data")
        if alt:
            i = alt.index("-1")
            alt = [list(map(int, alt[:i])), alt[i+1][2:-2] == "or", pairs(list(map(int, alt[i+2:])))]
        elif alt is not None:
            alt = [[], False, []]
        q = rows[key] = dict(
            pre=[list(map(int, v)) for k, v in tags if k == "pre required quest"],
            collision=numbers("collision quest"), levels=numbers("level") or None, data=numbers("int data"),
            reward=numbers("reward int data"), choices=pairs(numbers("reward selection int data")),
            supply=pairs(numbers("depend give item")), mail=pairs(numbers("mail enclose")),
            npc=number("npc index"), complete=number("complete npc index"), alt=alt,
            grade=f["grade"][0][2:-2], kind=f["type"][0][2:-2],
            reward_type=f["reward type"][0][2:-2] if "reward type" in f else "item",
            hidden=number("exposed by npc") == 0, event=number("event") == 1,
            pet=number("creature kind"), pet_level=number("creature level"),
            rank=number("PVP RANK", 0), change=number("job change quest"), letter=number("mail time"))
        if q["hidden"] or q["event"]:
            continue
        lo, hi = q["levels"]
        q["profiles"] = list(profiles(f))
        q["eligible"] = q["all"] = list(range(max(1, lo), min(hi, 60)+1))
        q["visible"] = [n for n in q["all"] if q["grade"] == "epic" or n-lo <= 10]
        q["pet_item"] = pets[q["pet"]] if q["pet"] else None
        q["exp"] = (0 if q["grade"] == "normaly repeat" else
                    int(params["exp reward table"][lo]) * weights.get(f.get("difficulty", [None])[0], 100) // 100)
        q["gold"] = int(params["gold reward table"][lo]) * number("gold multiple", 100) // 100
    return rows


def routes(rows):
    """按基础职业、转职和觉醒顺序生成前置见证。每个阶段只保留最早且最短的可用路径。"""
    live = {k: q for k, q in rows.items() if "profiles" in q}
    result = {}
    for job in range(6):
        grow = {q["reward"][0]: k for k, q in live.items()
                if q["reward_type"] == "grow type" and [job, 0] in q["profiles"]}
        paths = {}
        for stage in (0, *grow):
            # 从基础职业开始。各转职互不借用对方的完成记录。
            known = paths.copy()
            if stage and grow[stage] not in known:
                continue
            prefix = known[grow[stage]][1] if stage else ()
            valid = {k: q for k, q in live.items() if [job, stage] in q["profiles"]}
            while True:
                before = len(known)
                for k, q in valid.items():
                    if k in known:
                        continue
                    for group in q["pre"] or [[]]:
                        if not all(i in known for i in group):
                            continue
                        order = dict.fromkeys(i for p in group for i in known[p][1])
                        # 转职前的依赖必须先于转职本身，其他依赖在转职后完成。
                        chain = tuple(dict.fromkeys([i for i in order if i in paths] + list(prefix) + list(order) + [k]))
                        if any(set(live[i]["collision"]).intersection(chain[:n]) for n, i in enumerate(chain)):
                            continue
                        if any(live[i]["reward_type"] == "grow type" and i != grow.get(stage) for i in chain[:-1]):
                            continue
                        if any(live[i]["reward_type"] == "awakening type" for i in chain[:-1]) and q["change"] == 2:
                            continue
                        level = max(live[i]["levels"][0] for i in chain)
                        known[k] = (level, chain)
                        old = result.get(k)
                        if old is None or (level, len(chain)) < (old["level"], len(old["order"])):
                            result[k] = dict(level=level, order=chain, actor=[job, stage])
                        break
                if before == len(known):
                    break
            if not stage:
                paths = known
    return result


def cases(rows, paths):
    """用每条任务的一组前置隔离测试窗口和结算，链条可达性另算。"""
    for key, q in rows.items():
        if "profiles" not in q:
            continue
        group = min(q["pre"] or [[]], key=lambda g: (bool(set(g) & set(q["collision"])),
                                                     sum("profiles" not in rows.get(i, {}) for i in g)))
        job, grow = q["profiles"][0]
        rank = max(q["rank"], q["data"][0] if q["kind"] == "pvp rank" else 0)
        yield key, dict(actor=[job, grow, rank], done=group, pet=q["pet_item"], path=paths.get(key))


def save(name, value):
    """输出固定编码的机器可读结果。"""
    (OUT / name).write_text(json.dumps(value, ensure_ascii=False, separators=(",", ":")), encoding="utf8")


def run(target):
    """运行指定包的隔离测试；禁止下载新依赖。"""
    subprocess.run(["cargo", "test", "--offline", "-p", "dnf-" + target,
                    *(["--lib"] if target == "client" else ["--bin", "dnf-server"]),
                    "quest_catalog_audit", "--", "--ignored", "--nocapture"],
                   cwd=ROOT, env=dict(os.environ, DNF_QUEST_AUDIT=str(OUT)), check=True)


def earliest(rows):
    """忽略职业及互斥求等级下界，结合实际通过职业和互斥检查的路径证明最早等级。"""
    lower = {}
    while True:
        before = lower.copy()
        for k, q in rows.items():
            if "profiles" not in q:
                continue
            for group in q["pre"] or [[]]:
                if all(i in lower for i in group):
                    n = max([q["levels"][0]] + [lower[i] for i in group])
                    lower[k] = min(n, lower.get(k, n))
        if lower == before:
            return lower


def towns(pvf):
    """核对委托人、交付人和拜访目标在城镇地图中的登记，保留实际地图名。"""
    locations = {}
    for _, text in scripts(pvf, "town"):
        for kind, area in fields(text):
            if kind != "area":
                continue
            name = area[1][1:-1].lower()
            for tag, data in fields(pvf.read("map/" + name).decode("cp949")):
                if tag == "NPC":
                    for npc in data[::5]:
                        locations.setdefault(int(npc), []).append(name)
    return locations


def check(q, actual, runs, case, cap):
    """逐字段对照 Python 原文、客户端与频道三个来源，独立计算实际应发物品、金币和经验。"""
    for key in ("levels", "npc", "complete", "pre", "collision", "supply", "mail", "data",
                "reward", "choices", "alt", "eligible", "visible", "profiles", "all"):
        if q.get(key) != actual.get(key):
            yield key
    if not case:
        if runs or "profiles" in actual:
            yield "隐藏或活动任务进入目录"
        return
    if actual.get("error"):
        yield actual["error"]
    if not all(actual.get(k) for k in ("name", "offer", "solve", "condition")) or actual["icons_missing"]:
        yield "缺少名称、文本或奖励图标"
    if not runs or runs[0].get("levels") != q["eligible"]:
        yield "命令 33 与脚本等级不符"
    choices = q["choices"] or [None]
    if len(runs) != len(choices) * (2 if q["alt"] else 1):
        yield "缺少奖励分支"
    base = pairs(q["reward"]) if q["reward_type"] == "item" else []
    preview = [[k, n if k else q["gold"]] for k, n in base if (n if k else q["gold"])]
    if actual.get("preview") != preview:
        yield "奖励预览"
    popups = 0
    for index, run_case in enumerate(runs):
        alt, choice = divmod(index, len(choices))
        if run_case.get("error"):
            yield run_case["error"]
            continue
        if run_case["alt"] != bool(alt) or run_case["choice"] != choice:
            yield "奖励分支次序"
        if alt and set(q["collision"]).intersection(q["alt"][0]):
            if not run_case.get("collision"):
                yield "互斥任务错误开放"
            continue
        expected = list(q["alt"][2] if alt else base)
        if choices[choice]:
            expected.append(choices[choice])
        xp = min(q["exp"], cap)
        gold = q["gold"] if any(k == 0 for k, _ in expected) else 0
        if not run_case.get("accepted") or run_case.get("items") != expected:
            yield "未接受或奖励错误"
        if run_case.get("exp") != xp or run_case.get("gold") != gold:
            yield "金币或经验不符"
        popups += q["reward_type"] in ("item", "hell challenge")
    if actual.get("popups") != popups:
        yield "奖励窗口数量不符"


def report(pvf, rows, paths, fixtures, digest):
    """输出可检索的任务明细和逐级计数，并在测试出现差异时令进程失败。"""
    def read(name):
        """将 JSON 索引还原为任务编号。"""
        return {int(k): v for k, v in json.loads((OUT / name).read_text("utf8")).items()}

    client, server = read("client.json"), read("server.json")
    if set(client) != set(rows) or set(server) != set(fixtures):
        raise ValueError("客户端、频道和原始索引不一致")
    lower = earliest(rows)
    if lower != {i: r["level"] for i, r in paths.items()}:
        raise ValueError("未找到达到前置等级下界的职业路线")
    maps = towns(pvf)
    exp = [0] + list(map(int, pvf.read("character/exptable.tbl").split()))
    issues, missing_npcs = {}, {}
    for key, q in rows.items():
        c = client[key]
        level = q["levels"][0] if q["levels"] else 1
        errors = list(check(q, c, server.get(key, []), fixtures.get(key), exp[59] - exp[level-1] if key in fixtures else 0))
        if errors:
            issues[key] = sorted(set(errors))
        q.update(id=key, name=c["name"], mapped=c["mapped"], issues=errors)
        if key not in fixtures:
            q["state"] = "活动" if q["event"] else "隐藏"
            continue
        q.update({k: c.get(k) for k in ("offer", "solve", "condition", "npc_name", "complete_name",
                                        "preview", "result", "popups", "missing_attachments")})
        q["state"] = "有前置路径" if key in paths else "前置受阻"
        q["first"] = lower.get(key)
        q["order"] = paths.get(key, {}).get("order", [])
        q["missing"] = sorted({v for g in q["pre"] for v in g if v not in fixtures})
        q["branches"] = sum(bool(v.get("accepted")) for v in server[key])
        q["actual_exp"] = server[key][0].get("exp")
        q["locations"] = maps.get(q["npc"], [])
        targets = [q["npc"], q["complete"] if q["complete"] != -1 else q["npc"]]
        if q["kind"] == "meet npc":
            targets.append(q["data"][0])
        if any(i not in maps for i in targets):
            missing_npcs[key] = sorted(set(targets) - maps.keys())
        q["missing_npcs"] = missing_npcs.get(key, [])

    counts = []
    for n in range(1, 61):
        group = [i for i, v in lower.items() if v == n]
        possible = [i for i, v in lower.items() if v <= n and n in rows[i]["all"]]
        visible = [i for i in possible if n in rows[i]["visible"]]
        counts.append(dict(level=n, new=sorted(group), possible=len(possible), visible=len(visible),
                           marked=sum(rows[i]["levels"][0] == n for i in fixtures)))
    summary = dict(pvf=digest, total=len(rows), catalog=len(fixtures), paths=len(paths),
                   blocked=sorted(fixtures.keys() - paths.keys()), unmapped=sorted(i for i in fixtures if not rows[i]["mapped"]),
                   missing_npcs=missing_npcs, issues=issues, counts=counts,
                   missing_attachments={i: q["missing_attachments"] for i, q in rows.items() if q.get("missing_attachments")},
                   shifted={i: n for i, n in lower.items() if rows[i]["levels"][0] != n},
                   grades=Counter(rows[i]["grade"] for i in fixtures),
                   types=Counter(rows[i]["kind"] for i in fixtures),
                   rewards=Counter(rows[i]["reward_type"] for i in fixtures),
                   accepted=sum(q.get("branches", 0) for q in rows.values()),
                   popups=sum(q.get("popups") or 0 for q in rows.values()),
                   rejected=sum(v.get("collision", False) for runs in server.values() for v in runs))
    save("summary.json", summary)
    save("quests.json", rows)
    template = Path(__file__).with_suffix(".html").read_text("utf8")
    data = json.dumps([list(rows.values()), read("items.json"), summary], ensure_ascii=False, separators=(",", ":"))
    (OUT / "index.html").write_text(template.replace("/*DATA*/", data.replace("<", r"\u003c")), "utf8")
    print("前置路径", len(paths), "受阻", len(summary["blocked"]), "结算", summary["accepted"],
          "互斥", summary["rejected"], "差异", len(issues), flush=True)
    if issues:
        raise ValueError(list(issues.items())[:10])



def main():
    """生成独立输入，随后调用客户端与频道。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--only", choices=["prepare", "client", "server", "report"])
    args = parser.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    raw = (ROOT / "dnf-client/Script.pvf").read_bytes()
    pvf = Archive(raw)
    rows = catalog(pvf)
    paths = routes(rows)
    fixtures = dict(cases(rows, paths))
    save("cases.json", fixtures)
    print(len(rows), len(fixtures), hashlib.sha256(raw).hexdigest(), flush=True)
    for target in ("server", "client"):
        if args.only in (None, target):
            run(target)
    if args.only in (None, "report"):
        report(pvf, rows, paths, fixtures, hashlib.sha256(raw).hexdigest())


if __name__ == "__main__":
    main()
