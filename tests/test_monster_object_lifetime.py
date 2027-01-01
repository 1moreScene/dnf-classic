"""用现有 MOB 目录逐槽检查落空后的对象和攻击框，输出需回查原程序的候选。"""
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import csv
import json
import os
import re
from pathlib import Path
import subprocess
import unittest

from reference_passive_action import PassiveActionMachine

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "target/mob-skill-audit"
EVIDENCE = ROOT / "docs/pvf-script/evidence"


def cases():
    """一个编号可同时有普通、精英或领主摆放，保留原目录中的每一种。"""
    with (EVIDENCE / "monster-ai-replay.tsv").open(encoding="utf-8-sig") as file:
        for row in csv.DictReader(file, delimiter="\t"):
            yield ([int(row[key]) for key in ("地下城键", "MAP", "行", "编号", "等级", "类型")],
                   row["场地"] == "隔离")


def binary():
    """由 Cargo 提供当前工作区的测试可执行文件名。"""
    log = subprocess.check_output(["cargo", "test", "--offline", "--locked", "-p", "dnf-game",
                                   "--lib", "--no-run", "--message-format=json"], cwd=ROOT, text=True)
    return next(record["executable"] for record in map(json.loads, log.splitlines())
                if record.get("executable") and record["target"]["name"] == "dnf_game")


def run(exe, data, part, *, airborne=False):
    """各分组独立装入 PVF，确保计时、对象身份和随机状态互不影响。"""
    path = OUT / str(part)
    path.mkdir(parents=True, exist_ok=True)
    (path / "cases.json").write_text(json.dumps(data))
    env = dict(os.environ, MONSTER_OBJECT_AUDIT=str(path), MONSTER_ROOM_REPLAY="1")
    env.pop("MONSTER_AUDIT_AIRBORNE", None)
    if airborne:
        env["MONSTER_AUDIT_AIRBORNE"] = "1"
    subprocess.run([exe, "monster_object_lifetime", "--ignored", "--nocapture"], env=env,
                   cwd=ROOT / "crates/game", check=True)
    return [json.loads(line) for line in (path / "combat.jsonl").read_text().splitlines()]


def write_inventory(rows, path):
    """每个实际观察到物件的原槽占一行，保留两次回放各自的实例及攻击结果。"""
    with (EVIDENCE / "monster-ai-replay.tsv").open(encoding="utf-8-sig") as file:
        info = {(int(r["编号"]), int(r["类型"])): (r["名称"], r["场地"])
                for r in csv.DictReader(file, delimiter="\t")}

    def ids(objects, field=None):
        """仅合并同一槽的重复编号，不能从同批的另一个物件推定命中。"""
        return ",".join(str(n) for n in sorted({o["obj"] for o in objects if not field or o[field]})) or "-"

    with path.open("w", encoding="utf-8", newline="") as file:
        writer = csv.writer(file, delimiter="\t", lineterminator="\n")
        writer.writerow(["编号", "名称", "场地", "地下城键", "MAP", "行", "等级", "类型", "原槽",
                         "实例数", "OBJ", "有效攻击框", "最后一次取样仍在场", "受击复测 OBJ",
                         "受击复测有命中历史的 OBJ", "受击复测整场观察到扣血"])
        for row in rows:
            first = row["play"]["lifetime"]
            if not first:
                continue
            dgn, room, placement, mob, level, kind = row["case"]
            other = row["contact"]
            writer.writerow([mob, *info[mob, kind], dgn, room, placement, level, kind, row["slot"],
                             len(first), ids(first), ids(first, "active"), ids(first, "live"),
                             ids(other["lifetime"]), ids(other["lifetime"], "history"),
                             int(other["player_hp_loss"] > 0)])


def audit(exe, data):
    """按原攻击号和每个存活实例记录证据，观察超时只列候选。"""
    with ThreadPoolExecutor(max_workers=3) as pool:
        jobs = [pool.submit(run, exe, data[i::3], i) for i in range(3)]
        rows = [row for job in jobs for row in job.result()]
    rows.sort(key=lambda r: (r["case"][3], r["case"][5], r["slot"]))
    (OUT / "combat.jsonl").write_text("".join(json.dumps(row) + "\n" for row in rows))
    objects = [o for row in rows for o in row["play"].get("lifetime", [])]
    print(len(rows), "个槽", len(objects), "个实例", len({o["obj"] for o in objects}), "种物件")
    print("窗口末帧仍在", Counter(o["obj"] for o in objects if o["live"]))
    contacts = [r["contact"] for r in rows if r.get("contact")]
    print(len(contacts), "个槽复测受击", sum(c.get("player_hp_loss", 0) > 0 for c in contacts),
          "个槽观察到扣血", len({o["obj"] for c in contacts for o in c.get("lifetime", [])
                                   if o["history"]}), "种物件有命中记录")
    return rows


class NativeLifetime(unittest.TestCase):
    """执行同版虚表的更新入口，只隔离已有独立验证的公共更新、场景与网络写入。"""

    def test_pooled_last_frame(self):
        """对照 4AAB70 未声明和声明动画结束注销两条分支，再核对长驻末帧的原始攻击框。"""
        from audit_death_actions import registry, relative
        from reference_ani import parse
        from reference_pvf import Archive
        from version_manifest import load_sources

        m = PassiveActionMachine()
        table = 0xD4CB04
        m.write(0xD0128C, m.stop + 0x520)
        m.stub(m.stop + 0x520, 0, result=1000)
        m.write(m.obj, table)
        m.write(m.obj + 0x5A4, m.last)
        m.write(m.last, 0)
        m.stub(m.read(table + 0x100), 0, result=m.action)
        m.stub(0x4A8E70, 0, result=1)
        m.stub(m.read(table + 0x170), 1, 1)
        m.write(m.action + 0x168, 32)
        for mode, expected in [(0xFFFFFFFF, []), (0, [[0]])]:
            m.write(m.obj + 0x554, mode)
            m.log.clear()
            m.call(0x4AAB70, m.obj)
            self.assertEqual([args for pc, _, args in m.log if pc == 0x4ABA40], expected)

        pvf = Archive.open(load_sources()["client"] / "Script.pvf")
        paths = registry(pvf, "passiveobject")
        factory = json.loads((EVIDENCE / "passive-lifecycle-exe.json").read_text())
        for index in (8370, 8846, 8375, 8849, 8700, 8597, 8561):
            self.assertIn(index, factory["allocated_constructors"]["0x5edff0"])
            script = paths[index]
            body = pvf.read(script).decode("cp949").lower()
            self.assertNotIn("[on end of animation]", body)
            act = re.search(r"\[basic action\]\s*`([^`]+)`", body)
            if act:
                script = relative(script, act[1])
                body = pvf.read(script).decode("cp949").lower()
                self.assertNotIn("[destroy]", body)
            base = re.search(r"\[(?:basic motion|base ani)\]\s*`([^`]+)`", body)
            self.assertIsNotNone(base, script)
            frames = parse(pvf.read(relative(script, base[1])))["frames"]
            self.assertFalse(frames[-1]["boxes"], script)

    def test_throw_without_particle_timer(self):
        """逐个按原 MOB 的根目录或相对路径解析投掷，核查由自身爆炸动画终止的 PTL。"""
        from audit_death_actions import registry, relative
        from reference_pvf import Archive
        from version_manifest import load_sources, sha256

        source = load_sources()["client"] / "Script.pvf"
        self.assertEqual(sha256(source), "5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230")
        pvf = Archive.open(source)
        missing_timer = set()
        for mob, path in registry(pvf, "monster").items():
            text = pvf.read(path).decode("cp949", "replace").lower()
            for group in re.findall(r"\[throw attack\](.*?)\[/throw attack\]", text, re.S):
                for row in group.split("`[attack index]`")[1:]:
                    obj = re.search(r"\[passive object index\]`\s+(\d+)", row)
                    kind = re.search(r"\[object type\]`\s+(\d+)", row)
                    for name in re.findall(r"`([^`]+\.ptl)`", row):
                        self.assertIsNotNone(obj, path)
                        self.assertIsNotNone(kind, path)
                        particle = name if kind[1] == "0" else relative(path, name)
                        self.assertIn(particle, pvf.by_path, path)
                        if b"[life time]" not in pvf.read(particle).lower():
                            missing_timer.add((mob, int(obj[1])))
        self.assertEqual(missing_timer, {(1082, 30536), (1084, 30544), (1085, 30544)})

    def test_fire_missile(self):
        """6B94B0 → 4FA8F0 实际传给定点创建的方向已转换；PTL 先失效不能再派生。"""
        for controller, pending, direction in [(1, 0, 0), (1, 0, 1), (0, 0, 1), (1, 1, 1)]:
            m = PassiveActionMachine()
            table = 0xD4FFAC
            m.write(m.obj, table)
            m.write(m.obj + 0x1BC, pending)
            m.write(m.obj + 0x884, 33)
            for slot, result in [(0x68, 1), (0x98, 320), (0x9C, 215), (0xA0, 0),
                                 (0xCC, direction), (0x174, 0)]:
                m.stub(m.read(table + slot), 0, result=result)
            m.stub(0x4AAE90, 0)
            m.stub(0x4A8E70, 0, result=controller)
            m.stub(0x4FA3A0, 0, 12)
            m.stub(0x4ABA40, 1, 1)
            for index, child in [(30047, 30048), (30049, 30050), (30263, 40003),
                                 (30266, 40003), (40001, 40003)]:
                m.log.clear()
                m.write(m.obj + 0x1D8, index)
                m.call(m.read(table + 0x194), m.obj)
                submitted = [(pc, args) for pc, _, args in m.log if pc in (0x4FA3A0, 0x4ABA40)]
                creation = [m.obj, child, 33, 320, 215, 0, direction, 0, 0, 0, 0, 0]
                expected = [(0x4FA3A0, creation)] if controller else []
                expected.append((0x4ABA40, [0]))
                self.assertEqual(submitted, [] if pending else expected)

    def test_moth(self):
        """6CAD90 按主 ANI 的结束标志提前请求注销，未结束的循环动画交给公共 PTL。"""
        m = PassiveActionMachine()
        table = 0xD90F94
        m.write(m.obj, table)
        m.stub(m.read(table + 0x100), 0, result=m.action)
        m.stub(0x4AAE90, 0)
        m.stub(0x4ABA40, 1, 1)
        for flag in (0, 32):
            m.write(m.action + 0x168, flag)
            m.log.clear()
            m.call(m.read(table + 0x194), m.obj)
            calls = [(pc, args) for pc, _, args in m.log if pc in (0x4AAE90, 0x4ABA40)]
            self.assertEqual(calls, ([(0x4ABA40, [0])] if flag else []) + [(0x4AAE90, [])])

    def test_guard_reverse(self):
        """607F30 继承 607DC0 的更新和退出，但 6D19C0 和 6D1A30 对同队拒绝保护。"""
        m = PassiveActionMachine()
        table = 0xD97104
        self.assertEqual(m.read(table + 0x194), 0x6D1CE0)
        self.assertEqual(m.read(0xD96D64 + 0x194), 0x6D1CE0)
        m.write(m.obj, table)
        m.write(m.obj + 0x8B0, 100)
        m.write(m.last, m.slots)
        m.write(m.slots + 0xA0, m.stop + 0x300)
        m.stub(m.read(table + 0x1D0), 0, result=100)
        m.stub(m.read(table + 8), 2, result=100)
        m.stub(m.read(m.slots + 0xA0), 0, result=150)
        for i, team in enumerate((100, 200)):
            addr = m.stop + 0x340 + i*16
            m.write(m.slots + 0x1D0, addr)
            m.stub(addr, 0, result=team)
            for slot in (0x390, 0x394):
                self.assertEqual(m.call(m.read(table + slot), m.obj, m.last) & 255, int(team != 100))


class MonsterObjectLifetime(unittest.TestCase):
    """实际模板装载与单槽命令必须成功，攻击和销毁按对应类别分别检查。"""

    @unittest.skipUnless(os.environ.get("MONSTER_OBJECT_SWEEP"), "完整 MOB 目录逐槽回放")
    def test_all_slots(self):
        """核对原目录的编号覆盖，并逐条保留失败信息。"""
        data = list(cases())
        exe = binary()
        rows = audit(exe, data)
        self.assertFalse([(r["case"], r["slot"], group, r[group]["error"])
                          for r in rows for group in ("play", "contact")
                          if r[group] and "error" in r[group]])
        write_inventory(rows, OUT / "monster-object-lifetime.tsv")
        with (EVIDENCE / "monster-ai-registry.tsv").open(encoding="utf-8-sig") as file:
            expected = {int(r["编号"]): {int(v) for v in r["装入原槽"].split(",") if v != "-"}
                        for r in csv.DictReader(file, delimiter="\t")}
        self.assertEqual({c[3] for c, _ in data}, set(expected))
        self.assertEqual(Counter((tuple(c), slot) for c, _ in data for slot in expected[c[3]]),
                         Counter((tuple(r["case"]), r["slot"]) for r in rows))

        # 时长取样步长 20ms。只对有独立原版依据的对象断言，保留其他候选供复查。
        for mob, slot, ids in [(4, 0, {30047, 30048}), (61724, 0, {30266, 40003}),
                               (1077, 4, {30530}), (1082, 0, {30536}), (903, 2, {48021}),
                               (61135, 6, {8588}), (50062, 0, {30065}), (50062, 1, {30079}),
                               # 投射物本身可先命中。落空跨过地面时仍须生成有框且能回收的爆炸。
                               (61528, 0, {8387}), (61530, 0, {8400}), (61530, 2, {8400}),
                               (61813, 0, {8228}), (61813, 1, {8228}),
                               (61813, 8, {8228}), (61813, 12, {8228})]:
            objects = [o for r in rows if (r["case"][3], r["slot"]) == (mob, slot)
                       for o in r["play"]["lifetime"] if o["obj"] in ids]
            self.assertEqual(ids, {o["obj"] for o in objects}, (mob, slot))
            self.assertFalse(any(o["live"] for o in objects), objects)
            for o in objects:
                if o["obj"] == 8588:
                    self.assertEqual(o["age"], 4400 - 20)
                else:
                    self.assertTrue(o["active"], o)
                if o["obj"] == 30530:
                    self.assertEqual(o["age"], 2000 - 20)
        # HP 差值是整次回放的统计，另核对该物件自身的命中记录，避免把本体近战当成弹体攻击。
        for mob, slot, index in [(4, 0, 30048), (1077, 4, 30530), (1082, 0, 30536),
                                 (61303, 1, 8001), (61303, 2, 8002), (56450, 1, 8409),
                                 (50062, 0, 30065), (50062, 1, 30079)]:
            contact = next(r["contact"] for r in rows if (r["case"][3], r["slot"]) == (mob, slot))
            self.assertGreater(contact["player_hp_loss"], 0, (mob, slot))
            self.assertTrue(any(o["obj"] == index and o["history"] for o in contact["lifetime"]),
                            (mob, slot, index))

        # 保持原槽和等级，避开 MAP 10 的禁行格，区分预警后的落弹与爆炸物件。
        rockets = run(exe, [([1, 14, 2, 61414, 30, 0], True),
                            ([1, 14, 2, 61306, 55, 0], True)], "rockets")
        for mob, pair in [(61414, {8494, 8495}), (61306, {8174, 8030})]:
            contact = next(r["contact"] for r in rockets if r["case"][3] == mob and r["slot"] == 0)
            self.assertGreater(contact["player_hp_loss"], 0)
            self.assertLessEqual(pair, {o["obj"] for o in contact["lifetime"] if o["history"] and not o["live"]})

        # Gun7 从炮口斜向下发射，地面出生点的首个 20ms 步长已越地。
        air = run(exe, [r for r in data if r[0][3] == 61528], "airborne", airborne=True)
        shot = next(r for r in air if r["slot"] == 7)
        bullets = [o for o in shot["play"]["lifetime"] if o["obj"] == 8383]
        self.assertTrue(bullets and all(o["age"] > 0 and not o["live"] for o in bullets), bullets)
        self.assertTrue(any(o["obj"] == 8383 and o["history"] for o in shot["contact"]["lifetime"]))
        self.assertGreater(shot["contact"]["player_hp_loss"], 0)


if __name__ == "__main__":
    unittest.main()
