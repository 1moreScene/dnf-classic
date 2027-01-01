"""复查第一轮没有观察到角色 HP 下降的原槽，保留原场地、换站位和借用地形三组独立证据。"""
import csv
from concurrent.futures import ThreadPoolExecutor
import json
import os
import re
import subprocess
import unittest

from test_monster_object_lifetime import ROOT, EVIDENCE, OUT, binary

REPORT = OUT / "recheck"
BASELINE = EVIDENCE / "monster-object-lifetime.tsv"
REVIEW = EVIDENCE / "monster-object-recheck.tsv"
RESULTS = EVIDENCE / "monster-object-recheck-results.tsv"


def cases():
    """用上次报告选出固定的复查范围。已经修复的槽仍须复测。"""
    with BASELINE.open(encoding="utf-8-sig") as stream:
        return [r for r in csv.DictReader(stream, delimiter="\t") if r["受击复测整场观察到扣血"] == "0"]


def key(row):
    """按同编号的摆放类型和原攻击索引区分。"""
    return tuple(int(row[k]) for k in ("编号", "类型", "原槽"))


def original_slots():
    """逐项读原 MOB 的动作、OBJ 和同版工厂，保留怪物末动作自身的独立来源。"""
    from audit_death_actions import registry, relative
    from reference_pvf import Archive
    from version_manifest import load_sources, sha256

    path = load_sources()["client"] / "Script.pvf"
    if sha256(path) != "5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230":
        raise ValueError("复查需要 Citris-60 的原版 Script.pvf")
    pvf = Archive.open(path)
    mobs, objects = registry(pvf, "monster"), registry(pvf, "passiveobject")
    table = json.loads((EVIDENCE / "passive-lifecycle-exe.json").read_text())
    constructors = {i: address for address, ids in table["allocated_constructors"].items() for i in ids}
    # 有四份 [action list] 在原档用 [/attack action] 或 [/attack motion] 收尾。
    actions = re.compile(r"\[(?:attack action|attack motion|action list)\]\s*(.*?)"
                         r"\[/(?:attack action|attack motion|action list)\]", re.S)
    for number, row in enumerate(cases(), 1):
        mob, kind, slot = key(row)
        source = mobs[mob]
        script = pvf.read(source).decode("cp949", "replace").lower()
        group, = actions.findall(script)
        action = relative(source, re.findall(r"`([^`]*)`", group)[slot])
        if not pvf.read(action):
            raise ValueError((mob, slot, action))
        entries = []
        for i in map(int, row["OBJ"].split(",")):
            if i == mob and i not in objects:
                end = re.search(r"\[last action\]\s*`([^`]+)`", script)
                if not end or not pvf.read(relative(source, end[1])):
                    raise ValueError((mob, slot, i))
                entries.append(f"{i} MOB 末动作 {end[1]}")
            else:
                if not pvf.read(objects[i]):
                    raise ValueError((mob, slot, i))
                entries.append(f"{i} {constructors[i]} {objects[i]}")
        yield [str(number), str(mob), row["名称"], str(kind), str(slot), row["场地"],
               row["地下城键"], row["MAP"], row["行"], source, action, " | ".join(entries)]


def sample(exe, rows, shard, alternate, report):
    """只借 MAP 14 第 2 行的地形和坐标。926C86 仍要用原地下城键查战场及混沌表。"""
    directory = report / ("alternate" if alternate else "original") / str(shard)
    directory.mkdir(parents=True, exist_ok=True)
    entries = {}
    for row in rows:
        case = [int(row[k]) for k in ("地下城键", "MAP", "行", "编号", "等级", "类型")]
        if alternate:
            case[1:3] = [14, 2]
        entries[key(row)[:2]] = (case, alternate or row["场地"] == "隔离")
    (directory / "cases.json").write_text(json.dumps(list(entries.values())))
    (directory / "slots.json").write_text(json.dumps(list(map(key, rows))))
    env = dict(os.environ, MONSTER_OBJECT_AUDIT=str(directory), MONSTER_OBJECT_RECHECK="1",
               MONSTER_ROOM_REPLAY="1")
    env.pop("MONSTER_AUDIT_AIRBORNE", None)
    if alternate:
        env["MONSTER_AUDIT_AIRBORNE"] = "1"
    subprocess.run([exe, "monster_object_lifetime", "--ignored", "--nocapture"], check=True,
                   cwd=ROOT / "crates/game", env=env)
    output = [json.loads(line) for line in (directory / "combat.jsonl").read_text().splitlines()]
    result = {(r["case"][3], r["case"][5], r["slot"]): r["samples"] for r in output}
    if len(output) != len(rows) or result.keys() != set(map(key, rows)):
        raise AssertionError((shard, alternate, result.keys() ^ set(map(key, rows))))
    return result


def replay(exe, rows=None, report=REPORT):
    """两种场地各试原始目标、近处、反向、高空和固定五种位置，分组仅隔离实例与随机状态。"""
    rows = cases() if rows is None else rows
    with ThreadPoolExecutor(max_workers=3) as pool:
        jobs = {(alt, i): pool.submit(sample, exe, rows[i::3], i, alt, report)
                for alt in (False, True) for i in range(3)}
        result = [{"index": i + 1, "slot": key(row),
                   "samples": jobs[False, i % 3].result()[key(row)] + jobs[True, i % 3].result()[key(row)]}
                  for i, row in enumerate(rows)]
    (report / "samples.jsonl").write_text("".join(json.dumps(row) + "\n" for row in result))
    return result


def direct(s):
    """只统计明确进入单物件受体回调并改变 HP 的攻击，不借用其他命中。"""
    return {h["obj"] for h in s["hits"] or () if h["loss"] > 0}


def observed(path):
    """按序号和原槽联结回放证据，防止错行或把借用场地的数据计入首轮场地。"""
    with path.open(encoding="utf-8-sig") as stream:
        return list(csv.DictReader(stream, delimiter="\t"))


def write_results(rows, path):
    """汇总观测事实，主攻击伤害、延迟伤害和异常变化不能从整场差值倒推。"""
    def text(values):
        """同一物件多次通过时只记录一次编号。"""
        return ",".join(map(str, sorted(set(values)))) or "-"

    with path.open("w", encoding="utf-8", newline="") as stream:
        writer = csv.writer(stream, delimiter="\t", lineterminator="\n")
        writer.writerow(["序号", "编号", "类型", "原槽", "原场地直接扣血OBJ", "借用场地直接扣血OBJ",
                         "有STUCK的OBJ", "有非STUCK接触但当次未扣血的OBJ", "两组观察到的召唤编号",
                         "原场地末帧仍在场的编号", "借用场地末帧仍在场的编号"])
        for r in rows:
            samples = r["samples"]
            hits = [h for s in samples for h in s["hits"]]
            groups = [samples[:5], samples[5:]]
            writer.writerow([r["index"], *r["slot"],
                             *(text(o for s in group for o in direct(s)) for group in groups),
                             text(h["obj"] for h in hits if h["stuck"]),
                             text(h["obj"] for h in hits if not h["stuck"] and not h["loss"]),
                             text(i for s in samples for i in s["summoned"]),
                             *(text(o["obj"] for s in group for o in s["lifetime"] if o["live"])
                               for group in groups)])


class Recheck(unittest.TestCase):
    """将原槽与逐个物件的接触分开核对。"""

    def test_sources(self):
        """每条结论都要能从原版入口重建，不能漏槽、错槽或把末动作当作另一个 OBJ。"""
        slots = list(original_slots())
        self.assertEqual(len(slots), 164)
        self.assertEqual(len(set(map(key, cases()))), len(slots))
        with REVIEW.open(encoding="utf-8-sig") as stream:
            header, *rows = csv.reader(stream, delimiter="\t")
        self.assertEqual([r[:12] for r in rows], slots)
        for row in rows:
            self.assertEqual(len(row), len(header), row[0])
            self.assertTrue(all(row), row[0])
        saved = observed(RESULTS)
        self.assertEqual([(r["序号"], *key(r)) for r in saved],
                         [(str(i), *key(r)) for i, r in enumerate(cases(), 1)])

    @unittest.skipUnless(os.environ.get("MONSTER_OBJECT_RECHECK"), "原槽多站位对照")
    def test_slots(self):
        """各槽必须保留两组场地的全部回放，原先零伤不作为重测期望。"""
        rows = replay(binary())
        self.assertEqual(len(rows), 164)
        write_results(rows, REPORT / RESULTS.name)
        missing = set()
        for original, row, saved in zip(cases(), rows, observed(RESULTS), strict=True):
            self.assertEqual(len(row["samples"]), 10)
            recorded = set()
            for s in row["samples"]:
                self.assertIsInstance(s["hits"], list, row["slot"])
                self.assertGreaterEqual(s["observed_ms"], 0)
                recorded.update(h["obj"] for h in s["hits"])
            for index in original["有效攻击框"].split(","):
                if index != "-" and int(index) not in recorded:
                    missing.add((row["slot"][0], row["slot"][2], int(index)))
            # 校验已确认的物件，不固定伤害数值、回避次数和抽选出来的怪物编号。
            for samples, column in [(row["samples"][:5], "原场地直接扣血OBJ"),
                                    (row["samples"][5:], "借用场地直接扣血OBJ")]:
                expected = {int(i) for i in saved[column].split(",") if i != "-"}
                actual = set().union(*(direct(s) for s in samples))
                self.assertFalse(expected - actual, (row["slot"], column, expected - actual))
            if saved["两组观察到的召唤编号"] != "-":
                self.assertTrue(any(s["summoned"] for s in row["samples"]), row["slot"])
        # 23001 的 Decoy.atk 只作用于自己和同队，最后一条 [attack enemy] 为 0。
        self.assertEqual(missing, {(61103, 7, 23001), (61115, 7, 23001), (61435, 7, 23001)})
        print("原场地物件直接扣血", sum(any(map(direct, r["samples"][:5])) for r in rows))
        print("任一场地物件直接扣血", sum(any(map(direct, r["samples"])) for r in rows))


if __name__ == "__main__":
    unittest.main()
