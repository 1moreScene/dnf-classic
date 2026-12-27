"""逐个进入本版登记的地下城。同一副本每张不同首图各自完成一次加载。"""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

from reference_pvf import Archive
from viewport import HEIGHT, WIDTH, check_frame

ROOT = Path(__file__).resolve().parents[1]
PVF = ROOT / "dnf-client/Script.pvf"
CARGO = ["cargo", "--config", "profile.dev.package.dnf-game.opt-level=0",
         "--config", "profile.dev.package.dnf-pvf.opt-level=0",
         "--config", "profile.dev.package.dnf-client.opt-level=0"]


def write_report(pvf, rows, out):
    """按副本合并结果，名称取原版 DGN 和国服文本，地图编号链接至实测末帧。"""
    strings = (PVF.parent / "Strings/dungeon.txt").read_text(encoding="gbk")
    names = dict(re.findall(r"(?m)^(name_\d+)>(.*)$", strings))
    grouped = {}
    for row in rows:
        grouped.setdefault(row["id"], []).append(row)
    tickets = sum(bool(group[0]["item"]) for group in grouped.values())
    lines = [
        "# Citris-60 地下城首房离屏测试", "",
        f"{len(grouped)} 个副本编号，{len({r['map'] for r in rows})} 张不同首图，"
        f"{len(rows)} 组入口全部完成加载确认和绘制。其中 {tickets} 个副本声明入场材料，测试中不扣除。",
        "",
        f"60 级鬼剑士，普通难度。点击地图编号可查看 32 毫秒时的 {WIDTH} × {HEIGHT} 宽屏离屏截图。"
        "完整路径、材料原值和怪物数量见 [逐项记录](results.json)。", "",
        "离线重放不验证频道、解锁条件、组队或通关。特殊副本直接装入声明。"
        "战场及塔只装入战场地图或第一层。未登记在世界地图的独立版本只验证起始格，未验证完整迷宫。",
        "", "| 编号 | 副本 | 测试方式 | 材料编号 | 首图截图 |", "|---:|---|---|---|---|",
    ]
    routes = {"normal": "普通选图", "tutorial": "教程", "direct": "特殊副本直入",
              "start_only": "仅起始格"}
    for key, group in sorted(grouped.items()):
        row = group[0]
        raw = pvf.read("dungeon/" + row["dgn"])
        ref = re.search(rb"\[name\]\s*<2::([^>]+)>", raw)
        name = names[ref[1].decode()] if ref else re.search(rb"\[name\]\s*`([^`]+)`", raw)[1].decode("cp949")
        route = "战场或塔首层直入" if row["standalone"] else routes[row["route"]]
        item = row["item"][0] if row["item"] else "无"
        links = "、".join(f"[{r['map']}]({key}-{r['map']}.png)" for r in group)
        lines.append(f"| {key} | {name} | {route} | {item} | {links} |")
    (out / "report.md").write_text("\n".join(lines) + "\n", encoding="utf-8")


class DungeonEntryTests(unittest.TestCase):
    """直接重放房间通知，绕过账号、任务与门票结算，不读写服务端数据库。"""

    def test_all_entries(self):
        """独立核对登记表，逐个检查客户端确认入场后的离屏结果和图片。"""
        pvf = Archive.open(PVF)
        ids = {int(n) for n in re.findall(rb'(?m)^(\d+)\s+`[^`]+\.dgn`', pvf.read("dungeon/dungeon.lst"), re.I)}
        catalog = json.loads(subprocess.check_output(CARGO + [
            "run", "--offline", "--locked", "-q", "-p", "dnf-game", "--example",
            "dungeon_catalog", "--", PVF, "--entries"], cwd=ROOT))
        targets = catalog["dungeons"]
        self.assertEqual(set(map(int, targets)), ids)
        self.assertTrue(ids and all(targets.values()))
        parent = ROOT / "artifacts/dungeon-entry-all"
        parent.mkdir(parents=True, exist_ok=True)
        out = Path(tempfile.mkdtemp(dir=parent))
        print(out, flush=True)
        (out / "targets.json").write_text(json.dumps(targets), encoding="utf-8")
        result = subprocess.run(CARGO + [
            "test", "--offline", "--locked", "-p", "dnf-client", "--lib", "--features", "probe",
            "all_dungeon_entries", "--", "--ignored", "--nocapture"],
            cwd=ROOT, env={**os.environ, "DNF_ENTRY_OUT": str(out)})
        rows = []
        verified = 0
        for key, starts in targets.items():
            for index in starts:
                with self.subTest(dungeon=key, map=index):
                    file = out / f"{key}-{index}.json"
                    row = json.loads(file.read_bytes())
                    rows.append(row)
                    self.assertEqual((row["id"], row["map"]), (int(key), index))
                    self.assertIsNone(row["error"])
                    check_frame(file.with_suffix(".png"))
                    verified += 1
        (out / "results.json").write_text(json.dumps(rows, indent=2, ensure_ascii=False), encoding="utf-8")
        self.assertEqual(len(rows), sum(map(len, targets.values())))
        self.assertEqual(result.returncode, 0)
        if verified == len(rows):
            write_report(pvf, rows, out)


if __name__ == "__main__":
    unittest.main()
