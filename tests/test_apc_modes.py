"""按 SKL 声明的四种场景分别回放 APC。实际塔层另按 154、155 和玩家战斗循环核对。"""
import csv
import json
import re
import os
import struct
import subprocess
import unittest
from concurrent.futures import ThreadPoolExecutor

from test_apc_coverage import ROOT, game_tests
from reference_pvf import Archive
from test_monster_control import OriginalMaster
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI,
                               UC_X86_REG_ESP)


class NativeApcModes(unittest.TestCase):
    """原映像只执行算术与跳转，输入模拟已读出的属性和生成点。"""

    def test_fighter_zero(self):
        """验证 BC7406 的两个端点重合、6E3421 不创建和 6E3650 结束。"""
        u = OriginalMaster()
        c = u.cpu
        c.reg_write(UC_X86_REG_EBP, u.stack)
        c.reg_write(UC_X86_REG_EBX, u.obj)
        for elapsed, limit, end in [(0, 0, 0xbc740b), (0, 1, 0xbc7410), (1, 1, 0xbc740b)]:
            c.reg_write(UC_X86_REG_EAX, elapsed)
            u.write(u.stack + 0x14, limit)
            c.emu_start(0xbc7406, end, count=2)
            self.assertEqual(c.reg_read(UC_X86_REG_EIP), end)
        for count, start, advance in [(0, 0x6e35ba, 0x6e36cc), (1, 0x6e3432, 0x6e3663)]:
            u.write(u.obj + 0x39f0, count)
            u.write(u.obj + 0x39ec, 0)
            c.emu_start(0x6e3421, start, count=4)
            self.assertEqual(c.reg_read(UC_X86_REG_EIP), start)
            c.emu_start(0x6e3650, advance, count=6)
            self.assertEqual(c.reg_read(UC_X86_REG_EIP), advance)

    def test_key_state(self):
        """5434DA 已取得状态。第一种检查额外接受跳跃，不在击退和受击时越过检查。"""
        u = OriginalMaster()
        c = u.cpu
        for state in (0, 3, 4, 6, 8, 11):
            c.reg_write(UC_X86_REG_EAX, state)
            end = 0x5434e3 if state in (0, 6, 11) else 0x5434c0
            c.emu_start(0x5434da, end, count=7)
            self.assertEqual(c.reg_read(UC_X86_REG_EIP), end)

    def test_spawn_position(self):
        """4951CB 计算随机行下标，49524B 以十二字节步长取平面坐标并压入高度零。"""
        u = OriginalMaster()
        c = u.cpu
        base = 0x2060000
        rows = [(27, 42, 8), (15, 68, 15), (52, 55, 25)]
        for i, row in enumerate(rows):
            c.mem_write(base + i * 12, struct.pack("<3i", *row))
        u.write(u.obj + 0x214, base)
        u.write(u.obj + 0x218, base + 12 * len(rows))
        for index in (64, 65, 66, 67, 68, 127):
            c.reg_write(UC_X86_REG_EBX, u.obj)
            c.reg_write(UC_X86_REG_ESI, u.obj)
            c.reg_write(UC_X86_REG_ESP, u.stack)
            c.reg_write(UC_X86_REG_EDI, index)
            c.emu_start(0x4951cb, 0x49522a, count=50)
            self.assertEqual(c.reg_read(UC_X86_REG_EIP), 0x49522a)
            c.emu_start(0x49524b, 0x495266, count=20)
            self.assertEqual(c.reg_read(UC_X86_REG_EIP), 0x495266)
            xyz = struct.unpack("<3i", c.mem_read(u.stack - 12, 12))
            self.assertEqual(xyz, (*rows[(index - 64) % len(rows)][:2], 0))


class ApcModes(unittest.TestCase):
    """覆盖已登记模板和按难度分流的决策树。场景注入不代表该模板会在该模式自然出现。"""

    @classmethod
    def setUpClass(cls):
        """只构建一次。并发进程仅共享只读的本地档案。"""
        cls.program = game_tests()
        cls.output = ROOT / "artifacts/apc-modes"
        cls.output.mkdir(parents=True, exist_ok=True)

    def invoke(self, test, name, *, ignored=True, **env):
        """独立保留每个分片的日志，防止空筛选或运行失败被记为通过。"""
        flags = ["--ignored"] if ignored else []
        result = subprocess.run([self.program, test, *flags, "--nocapture"],
                                cwd=ROOT, env=dict(os.environ, RUST_MIN_STACK="16777216", **env),
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        (self.output / f"{name}.log").write_text(result.stdout)
        self.assertEqual(result.returncode, 0, result.stdout[-3000:])
        self.assertIn("1 passed", result.stdout)

    def test_floors(self):
        """两塔所有楼层都从 DGN、MAP 和真实生成报文加载。"""
        self.invoke("apc_tower_floors", "floors")

    def test_followup_keys(self):
        """在同一角色身上保留前置状态，检查派生技、共用用技号和原脚本状态检查。"""
        self.invoke("apc_followup_keys", "followup", ignored=False)

    def test_modes(self):
        """遍历每种独立 SKL 模式，每个 KEY 从初始状态执行，并额外执行每种难度入口的自主决策。"""
        workers = int(os.environ.get("APC_WORKERS", "4"))
        self.assertGreater(workers, 0)
        self.pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
        for mode in (3, 4, 6, 10):
            def run(part):
                """每条 KEY 都重建独立角色，避免上一条技能残留污染结果。"""
                name = f"mode{mode}-{part}"
                path = self.output / f"{name}.jsonl"
                self.invoke("apc_archive_playback", name, APC_MODE=str(mode),
                            APC_BATCH=f"{part}/{workers}", APC_REPORT=str(path))
                return [json.loads(line) for line in path.read_text().splitlines()]

            with self.subTest(mode=mode), ThreadPoolExecutor(workers) as pool:
                rows = sorted((r for batch in pool.map(run, range(workers)) for r in batch),
                              key=lambda r: r["id"])
                (self.output / f"mode{mode}.json").write_text(json.dumps(rows, ensure_ascii=False))
                self.assertEqual(len({r["id"] for r in rows}), 202)
                self.assertEqual({r["mode"] for r in rows}, {mode})
                errors = [(r["id"], trial) for r in rows for trial in r["runs"]
                          if "error" in trial or "load_error" in trial]
                self.assertFalse(errors, errors[:8])
                runs = [(r["id"], trial) for r in rows for trial in r["runs"][1:]]
                self.assertEqual(len(runs), 2178)
                self.assertEqual(sum(t["released"] is not None for _, t in runs), 2177)
                self.assertEqual(sum(bool(t["sequence"]) for _, t in runs), 1295)
                self.assertEqual(sum(len(t["sequence"]) > 1 for _, t in runs), 90)
                self.assertEqual(sum(len(t["used"]) > 1 for _, t in runs), 47)
                self.assertEqual([(i, trial["key"]) for i, trial in runs if trial["playing"]],
                                 [(10407, 13)])
                extra = sum(len(r["difficulty_runs"]) for r in rows)
                self.assertEqual(extra, 9)
                for row in rows:
                    for item in row["difficulty_runs"]:
                        self.assertNotIn("error", item["run"])
                self.write_key_report(mode, rows)
                self.write_shortcuts(mode, rows)
                self.check_sequences(mode, {r["id"]: r["runs"] for r in rows})
                print(f"场景 {mode}，自主 {len(rows)+extra}，按键 {len(runs)}，"
                      f"提交用技 {sum(bool(trial['used']) for _, trial in runs)}", flush=True)

    def write_key_report(self, mode, rows):
        """对照 KEY 明文 skill 输入与实际提交，包括无用技的移动、物件请求、按键导入和普通攻击。"""
        direct, missing = 0, set()
        with (self.output / f"keys{mode}.tsv").open("w", encoding="utf-8", newline="") as output:
            table = csv.writer(output, delimiter="\t")
            table.writerow(["APC", "职业", "等级", "KEY", "按键名", "AI直接返回", "文件内skill",
                            "用技顺序", "未见同号提交", "状态", "对象请求", "物件", "文件"])
            for row in rows:
                if row["id"] in (15402, 15404):
                    self.assertNotIn(55, dict(row["learned"]))
                    self.assertNotIn(4, row["candidates"])
                for run in row["runs"][1:]:
                    n = run["key"]
                    name, path = row["keys"][n]
                    ids = [int(v) for v in re.findall(rb"`skill:(\d+)`", self.pvf.read(path), re.I)]
                    direct += bool(ids)
                    gap = set(ids) - set(run["used"])
                    if gap:
                        missing.add((row["id"], n))
                    table.writerow([row["id"], row["job"], row["level"], n, name, int(n in row["candidates"]),
                                    ids, [v for _, v in run["sequence"]], sorted(gap),
                                    run["states"], run["requests"], run["objects"], path])
        self.assertEqual(direct, 186)
        self.assertEqual(missing, {
            (201, 9), (202, 9), (418, 9), (10404, 8), (15401, 10), (15402, 4), (15402, 6),
            (15404, 4), (15404, 6), (20301, 16), (20404, 12), (20405, 1), (20405, 4),
            (20405, 7), (20405, 8), (20405, 10), (20414, 16),
        })

    def write_shortcuts(self, mode, rows):
        """区分站立和自主回放已观察到、AI 直接选键、本表其它键、无直接字面输入四类槽位。"""
        totals = [0, 0, 0, 0]
        manual_only = {}
        with (self.output / f"shortcuts{mode}.tsv").open("w", encoding="utf-8", newline="") as output:
            table = csv.writer(output, delimiter="\t")
            table.writerow(["APC", "职业", "技能", "快捷键", "站立或自主已提交", "AI直接返回的键", "含输入的键",
                            "独立按快捷键用技", "独立按快捷键状态"])
            for row in rows:
                sent = {v for t in row["runs"] + [x["run"] for x in row["difficulty_runs"]] for v in t["used"]}
                raw = {t["key"]: self.pvf.read(row["keys"][t["key"]][1]).lower()
                       for t in row["runs"][1:]}
                manual = {t["slot"]: t for t in row["manual"]}
                self.assertEqual(set(manual), {i for i, v in enumerate(row["shortcuts"]) if v is not None})
                for i, (letter, skill) in enumerate(zip("asdfgh", row["shortcuts"])):
                    if skill is None:
                        continue
                    names = (f"`{letter}`".encode(), f"`skill:{skill}`".encode())
                    keys = [n for n, data in raw.items() if any(name in data for name in names)]
                    selected = sorted(set(keys).intersection(row["candidates"]))
                    category = 0 if skill in sent else 1 if selected else 2 if keys else 3
                    totals[category] += 1
                    if category == 3 and skill not in manual[i]["used"]:
                        manual_only[row["id"], skill] = manual[i]["used"]
                    table.writerow([row["id"], row["job"], skill, letter, int(skill in sent), selected, keys,
                                    manual[i]["used"], manual[i]["states"]])
        self.assertEqual(totals, [841, 40, 10, 71])
        # 另由 apc_followup_keys 给下列角色提供真实的受击和改装条件。回头一击复用 5。
        self.assertEqual(manual_only, {
            (610, 190): [], (5603, 190): [], (10613, 80): [], (10613, 81): [],
            (10614, 20): [5], (15207, 3): [],
        })

    def check_sequences(self, mode, runs):
        """只比较真实的 USE_SKILL 提交。两组有前置的连招都需要先通过原输入和职业状态。"""
        def skills(actor, key=None):
            """保留同技能连续提交，不能用去重集合代替按键顺序。"""
            trial = next(t for t in runs[actor] if t["key"] == key)
            return [skill for _, skill in trial["sequence"]]

        self.assertEqual(skills(10404, 8), [5])
        self.assertEqual(skills(20404, 14), [19, 24])
        for actor in (202, 418):
            self.assertEqual(skills(actor)[:2], [52, 88])
            self.assertNotIn(88, skills(actor, 9))
        self.assertEqual(skills(20301)[2:8], [2, 56, 2, 57, 2, 58])
        for actor in (611, 10609):
            self.assertFalse(any(t["sequence"] for t in runs[actor]))
            self.assertTrue(runs[actor][0]["requests"])
        if mode == 4:
            for actor in (5309, 5402, 5407):
                self.assertIn(54, skills(actor))
                self.assertEqual(skills(actor, 0), [54])
            for actor in (5201, 5202, 5404, 5408):
                self.assertEqual(skills(actor, 1), [76])
                self.assertEqual(runs[actor][2]["objects"], [])


if __name__ == "__main__":
    unittest.main()
