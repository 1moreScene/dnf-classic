"""在当前主工作区跑桌面回放，核验同一组 854×480 帧并生成静态对比图和可选帧页面。"""
import argparse
import base64
from datetime import datetime
from html import escape
import json
import os
from pathlib import Path
import struct
import subprocess
from xml.etree import ElementTree

ROOT = Path(__file__).resolve().parents[1]
WEAPONS = [(31090, "左轮"), (31337, "自动手枪"), (31951, "步枪"), (32257, "手炮"), (31709, "手弩")]
CASES = [(6, 0), (6, 1), (47, 0), (47, 1), (30, 0), (33, 0), (37, 0),
         (3, 0), (4, 0), (7, 0), (8, 0), (12, 0), (13, 0), (14, 0), (56, 0), (27, 0)]
CASES = [(s, v, "") for s, v in CASES] + [(47, 0, "-down"), (47, 1, "-down"), (12, 0, "-up")]
EVENT = {
    6: "第一发枪口", 47: "第一发枪口", 30: "装填后平射", 33: "增益后跳射", 37: "浮空铲附层",
    3: "首次攻击框", 4: "首次攻击框", 7: "首次攻击框", 8: "起身后的首次攻击框",
    12: "机枪弹和弹壳", 13: "火焰持续段", 14: "首次空中射击", 56: "手雷爆炸", 27: "自爆和碎片",
}


def record(directory, female):
    """不复用历史画面。只有战斗与客户端测试都成功才发布新页面。"""
    directory.mkdir(parents=True, exist_ok=False)
    female.mkdir(parents=True, exist_ok=False)
    for package in ("dnf-game", "dnf-client"):
        subprocess.run(["cargo", "test", "--locked", "--offline", "-p", package, "--lib", "--",
                        "gunner_", "--test-threads=3"], env={**os.environ, "RUST_MIN_STACK": "16777216",
                        "DNF_GUNNER_FRAMES": str(directory), "DNF_AT_GUNNER_FRAMES": str(female)}, cwd=ROOT, check=True)


def verify(directory):
    """按技能、武器、弹种和朝向核对集合，检查末帧、回收状态、PNG 尺寸和帧序。"""
    rows = {}
    files = set()
    for skill, silver, aim in CASES:
        for kind, (weapon, _) in enumerate(WEAPONS):
            for right in (0, 1):
                key = f"{skill}-{kind}-{silver}-{right}{aim}"
                row = json.loads((directory / f"{key}.json").read_bytes())
                assert [row[n] for n in ("skill", "kind", "silver", "right", "weapon")] == [
                    skill, kind, silver, right, weapon], key
                assert aim == row.get("direction", ""), key
                frames = row["frames"]
                times = [f["t"] for f in frames]
                assert times == sorted(set(times)) and len(times) >= 3, key
                assert row["focus"] in times[1:-1], key
                assert row["end"] == frames[-1]["counts"] == [0] * 4, key
                assert row["generators_end"] == frames[-1]["generators"] == 0, key
                assert all(0 <= n <= m for f in frames for n, m in zip(f["counts"], row["peak"])), key
                assert row["layers_end"] == frames[-1]["layers"] == 0, key
                assert times[-1] - row["settled"] >= 200, key
                assert max(f["counts"][1] for f in frames) == row.get("visible_peak", row["peak"][1]), key
                assert all(0 <= f["generators"] <= row["generators"] for f in frames), key
                if skill == 27:
                    assert row["generators"] > 0 and next(f for f in frames if f["t"] == row["focus"])["generators"] > 0, key
                    assert row["summons"] == 1 and row["summons_end"] == frames[-1]["summons"] == 0, key
                    assert all(row["peak"][:2]), key
                else:
                    templates = set(map(int, row["objects"]))
                    if skill in (6, 30, 33, 47):
                        shot = 22001 + 3 * kind + (2 if skill == 33 else int(aim == "-down"))
                        assert shot in templates and row["flash"] in times, (key, templates)
                        assert len(row["objects"][str(shot)]) == (5 if skill == 6 else 1), key
                    if skill == 33 or aim == "-down":
                        impact = next(f for f in frames if f["t"] == row["impact"])
                        assert row["focus"] < row["impact"] < times[-1] and not impact["objects"], key
                        if kind == 4:
                            arrow = "silverbowgun" if silver else "normalbowgun"
                            assert sum(e.endswith(f"/hiteffect/{arrow}.ani") for e in impact["effects"]) == 1, key
                    if skill == 6:
                        if "job" in row:
                            # 70E2D0 仅自动手枪和步枪抛壳或扬尘。只有自动手枪使用 PTL 发射器。
                            assert bool(row["peak"][1]) == (kind in (1, 2)), key
                            assert bool(row["generators"]) == (kind == 1), key
                        if silver:
                            hits = row.get("silver_hits")
                            if hits is None:
                                # 兼容早期只记录全命中的回放，不能放宽这类记录的原检查。
                                assert len(row["objects"]["42006"]) == len(row["objects"][str(shot)]), key
                            else:
                                assert sorted(i for i, _ in hits) == sorted(row["objects"][str(shot)]), key
                                assert len(row["objects"].get("42006", [])) == sum(not stuck for _, stuck in hits), key
                        else:
                            assert 42006 not in templates, key
                    required = {6: 22207, 12: 22202 if aim else 22200, 13: 22201, 14: 22217, 56: 22219}
                    if skill in required:
                        assert required[skill] in templates, (key, templates)
                        if skill in (6, 13, 56):
                            assert len(row["objects"][str(required[skill])]) == 1, key
                        if skill == 14:
                            assert len(row["objects"]["22217"]) == 10, key
                    if skill in (12, 14):
                        assert row["peak"][1] > 0, key
                        if row.get("job") == 5:
                            # 71D98C、450D40 的女枪弹壳在第一次更新时已退场。
                            assert row["visible_peak"] == 0, key
                    if skill == 30 or (skill == 47 and silver):
                        assert bool(row["peak"][1]) == bool(row["generators"]) == (kind != 3), key
                        # 取弹体尚在的中间采样帧，粒子计数到达峰值时子弹可能已经离开可见区域。
                        live = [f["t"] for f in frames if f["objects"] and f["t"] >= row["focus"]]
                        row["flight"] = live[len(live) // 2]
                for t in times:
                    name = f"{key}-{t}.png"
                    with (directory / name).open("rb") as f:
                        head = f.read(24)
                    assert head[:8] == b"\x89PNG\r\n\x1a\n" and head[12:16] == b"IHDR", name
                    assert struct.unpack(">II", head[16:]) == (854, 480), name
                    files.add(name)
                rows[key] = row
            pair = [rows[f"{skill}-{kind}-{silver}-{right}{aim}"] for right in (0, 1)]
            assert pair[0]["focus"] == pair[1]["focus"], key
            if skill in (6, 30, 33, 47):
                assert all(r["flash"] == r["focus"] for r in pair), key
            if skill != 27:
                # 左右分别掷出 STUCK，银弹的派生次数以本侧命中通知为准。
                exclude = {"42006"} if skill == 6 and silver else set()
                assert set(pair[0]["objects"]) - exclude == set(pair[1]["objects"]) - exclude, key
    assert files == {p.name for p in directory.glob("*.png")}, "截图目录含其他批次的帧"
    assert set(rows) == {p.stem for p in directory.glob("*.json")}, "回放记录与矩阵不符"
    jobs = {row.get("job", 2) for row in rows.values()}
    assert jobs in ({2}, {5}), "混入其他职业的截图"
    return rows, len(files)


def sheet(directory, rows, skill, silver, aim, title, phase, job, caption):
    """每个方向嵌入该武器的原始 PNG 字节，图外标注动作时刻和各自的场景峰值。"""
    width, height = 1780, 2932
    svg = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" '
           f'viewBox="0 0 {width} {height}" font-family="Microsoft YaHei, sans-serif">',
           '<rect width="100%" height="100%" fill="#101822"/>']

    def label(x, y, msg, size=22, color="#bbccdb", bold=False):
        """标题和指标都绘制在客户端画幅以外。"""
        weight = 700 if bold else 400
        svg.append(f'<text x="{x}" y="{y}" font-size="{size}" fill="{color}" '
                   f'font-weight="{weight}">{escape(msg)}</text>')

    label(24, 49, f"{job}    /    {title}", 35, "#ffffff", True)
    event = {"focus": caption, "impact": "原弹退场", "peak": "更新后粒子峰值，无粒子取关键帧",
             "flight": "弹体飞行与拖尾"}[phase]
    label(24, 91, f"854 × 480     ·     {event}     ·     左图朝左，右图朝右     ·     时间从本组回放开始计算")
    label(1375, 51, "五类实装武器    /    双向对照", 24, "#facb82")
    for kind, (weapon, name) in enumerate(WEAPONS):
        y = 118 + kind * 551
        for right in (0, 1):
            x = 24 + right * 878
            key = f"{skill}-{kind}-{silver}-{right}{aim}"
            row = rows[key]
            if phase == "peak":
                frame = max(row["frames"], key=lambda f: f["counts"][1])
                t = frame["t"] if frame["counts"][1] else row["focus"]
            else:
                t = row[phase]
            peak = row["peak"]
            label(x, y + 35, f"{name}   {weapon}", 25, "#ffcd83", True)
            label(x + 265, y + 34, f"{t} ms", 23, "#ffffff")
            after = row.get("visible_peak", peak[1])
            label(x + 420, y + 34, f"峰值   OBJ {peak[0]}   粒子 {peak[1]}   更新后 {after}", 21)
            png = base64.b64encode((directory / f"{key}-{t}.png").read_bytes()).decode()
            svg.append(f'<image x="{x}" y="{y + 52}" width="854" height="480" href="data:image/png;base64,{png}"/>')
    label(24, 2905, "桌面离屏回放    /    所有组合的 OBJ、图形粒子、物件特效、跟随动画和粒子发射器均已退场。", 21)
    svg.append("</svg>")
    result = "\n".join(svg)
    assert len(ElementTree.fromstring(result).findall("{http://www.w3.org/2000/svg}image")) == 10
    return result


def publish(directory):
    """只引用本轮通过核对的画面。发布后直接打开本地 HTML 即可切换帧。"""
    rows, total = verify(directory)
    out = directory.parent
    female = next(iter(rows.values())).get("job", 2) == 5
    job = "女神枪手" if female else "男神枪手"
    evidence = "at-gunner-common.json" if female else "gunner-common.json"
    data = json.loads((ROOT / "docs/pvf-script/evidence" / evidence).read_bytes())
    names = {row["id"]: row["name"] for row in data["skills"]}
    cases = []
    charts = out / (directory.name + "-sheets")
    charts.mkdir(exist_ok=True)
    for skill, silver, aim in CASES:
        title = ("银弹 · " if silver else "") + names[skill] + {"": "", "-up": " · 上射", "-down": " · 下射"}[aim]
        caption = "首枚机枪弹" if female and skill == 12 else EVENT[skill]
        phases = {"focus": ""}
        if skill == 30 or (skill == 47 and silver):
            phases["flight"] = "-flight"
        if skill == 33 or aim == "-down":
            phases["impact"] = "-impact"
        if any(frame["counts"][1] for k in range(len(WEAPONS)) for right in (0, 1)
               for frame in rows[f"{skill}-{k}-{silver}-{right}{aim}"]["frames"]):
            phases["peak"] = "-peak"
        paths = {}
        for phase, suffix in phases.items():
            path = charts / f"{skill}-{silver}{aim}{suffix}.svg"
            path.write_text(sheet(directory, rows, skill, silver, aim, title, phase, job, caption), encoding="utf-8")
            paths[phase] = path.relative_to(out).as_posix()
        cases.append([skill, silver, title, caption, paths, aim])
    report = dict(cases=cases, weapons=WEAPONS, rows=rows, frames=total, folder=directory.name)
    page = Path(__file__).with_suffix(".html").read_text(encoding="utf-8")
    page = (page.replace("__JOB__", job).replace("__RISE__", names[8])
            .replace("__KICK__", names[3]).replace("__GRAB__", names[6]))
    shell = "女枪手的格林机枪和 BBQ 弹壳在创建当帧退场，关键帧显示机枪弹。" if female else ""
    page = page.replace("__SHELL__", shell)
    (out / "index.html").write_text(page.replace("__REPORT__", json.dumps(report, ensure_ascii=False,
                                     separators=(",", ":"))), encoding="utf-8")
    print(out / "index.html", len(rows), "组", total, "帧", sum(len(c[4]) for c in cases), "张对比图")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--frames", type=Path, help="只核验指定目录并发布，跳过重新录制")
    args = parser.parse_args()
    if args.frames:
        publish(args.frames.resolve())
    else:
        dest = ROOT / "artifacts/gunner-common" / datetime.now().strftime("854-%Y%m%d-%H%M%S")
        female = ROOT / "artifacts/at-gunner-common" / dest.name
        record(dest, female)
        publish(dest)
        publish(female)
