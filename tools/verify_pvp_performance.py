"""用隔离频道与隐藏窗口测量决斗场不同阶段的更新、绘制和真实提交。"""
import argparse
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import statistics
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tests"))
from test_options import click
from test_pvp import Pvp, request, until, chars
from viewport import SIZE

STAGES = ("early", "late", "score", "reward")


def summarize(rows):
    """按连续成功提交之间的墙钟间隔复算，包含事件循环等待。"""
    intervals = [b["elapsed_wall_ns"] - a["elapsed_wall_ns"] for a, b in zip(rows, rows[1:])]
    return dict(fps=round(len(intervals) * 1e9 / sum(intervals), 1),
                p95_ms=round(sorted(intervals)[(len(intervals) * 95 - 1) // 100] / 1e6, 3),
                median_us={k: round(statistics.median(r[k + "_ns"] for r in rows) / 1000, 1)
                           for k in ("update", "render", "present")},
                controls=[min(r["controls"] for r in rows), max(r["controls"] for r in rows)])


def profile(case, folder, stage, frames):
    """房主由 Python 控制，另一名客户端在指定阶段由回放切换到实时窗口。"""
    with closing(sqlite3.connect(case.root / "characters.sqlite")) as db, db:
        db.execute("""CREATE TRIGGER duel_levels AFTER INSERT ON characters BEGIN
                      UPDATE characters SET level=60,grow_type=CASE slot_index WHEN 0 THEN 19 ELSE 17 END
                      WHERE character_id=NEW.character_id; END""")
    host, = case.players(1)
    owner = case.peer()
    owner.roster()
    case.assertEqual(owner.create("比试乙", 0)[0], b"\1")
    owner.close()
    case.assertEqual(request(host, 53, bytes(1) + chars.wire_string("比试") + bytes(4)), b"\1")
    case.assertEqual(request(host, 62, bytes([6, 0])), b"\1")

    def wait(name):
        """等待频道回包与对应窗口。"""
        return dict(type="wait_status", control=name)

    sync = dict(type="wait_server")
    actions = [sync, dict(type="key", key="ArrowRight"), dict(type="key", key="Enter"), sync,
               click("hud:navigation:2"), click("contents:pvp"), wait("game-window:pvp:channel:51"),
               click("game-window:pvp:channel:51"), wait("pvp:join:1"), click("pvp:join:1"),
               click("pvp:accept"), wait("pvp:ready"), dict(type="stream_inputs")]
    path = case.root / "duel.json"
    path.write_text(json.dumps(actions), encoding="utf8")
    output = folder / (stage + ".json")
    env = dict(os.environ, DNF_PASSWORD=chars.FIXTURE_PASSWORD, DNF_CONFIG_DIR=str(case.root),
               DNF_FRAME_PROFILE=str(output), DNF_FRAME_PROFILE_FRAMES=str(frames))
    command = [chars.CLIENT, "--characters", "--account", "test", "--server", "%s:%d" % case.address,
               "--events", path, "--window-smoke"]
    log = folder / (stage + ".log")
    with log.open("w", encoding="utf8") as errors, subprocess.Popen(
            command, cwd=ROOT, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=errors,
            text=True, encoding="utf8") as client:
        def tick(ms=40, **event):
            """仅经公开键鼠和时间回放接口推进。"""
            print(json.dumps(dict(ms=ms, **event)), file=client.stdin, flush=True)
            line = client.stdout.readline()
            if not line:
                raise RuntimeError(log.read_text("utf8")[-1400:])
            return json.loads(line)

        try:
            case.assertIsNone(tick())
            tick(click=[510, 400])
            # 进房和准备都会发 44，房主可能先收到自己的未准备状态。
            for _ in range(16):
                if until(host, 0, 44) == b"\1\1":
                    break
            else:
                case.fail("房主未收到对方准备通知")
            case.assertEqual(request(host, 209), b"\1")
            for _ in range(100):
                time.sleep(.016)
                state = tick(0)
                if state:
                    break
            case.assertIsNotNone(state)
            case.assertEqual(state["map_index"], 50037)
            duration = state["pvp"]["remaining_ms"]
            for _ in range(40):
                if state["pvp"]["playing"]:
                    break
                state = tick(200)
            case.assertTrue(state["pvp"]["playing"])
            age = 150000 if stage == "late" else 6000
            case.assertGreater(duration, age)
            # 回放到同一时刻再切换实时窗口。迟到的网络通知不能额外推进角色动作。
            for elapsed in range(duration - state["pvp"]["remaining_ms"], age, 200):
                state = tick(min(200, age - elapsed))
            case.assertEqual(state["pvp"]["remaining_ms"], duration - age)
            if stage in ("score", "reward"):
                case.assertEqual(request(host, 58, b"\xff\xff"), b"\1")
                until(host, 0, 47)
                for _ in range(100):
                    time.sleep(.01)
                    state = tick(0)
                    if state["pvp"]["finished"]:
                        break
                case.assertTrue(state["pvp"]["finished"])
                state = tick((5300 if stage == "score" else 10300) - state["pvp"]["result_ms"])
            capture = folder / (stage + ".png")
            state = tick(0, screenshot=str(capture))
            client.communicate("null\n", timeout=90)
            case.assertEqual(client.returncode, 0, log.read_text("utf8")[-1400:])
        finally:
            if client.poll() is None:
                client.kill()
                client.wait(timeout=10)
    report = json.loads(output.read_bytes())
    case.assertTrue(report["completed"])
    rows = report["frames"]
    case.assertEqual(len(rows), frames)
    case.assertEqual(set(tuple(r["surface"]) for r in rows), {SIZE})
    case.assertTrue(all(a["scene_elapsed_ms"] <= b["scene_elapsed_ms"] for a, b in zip(rows, rows[1:])))
    # 不把下一阶段混入成绩表、奖励或比赛的统计。
    window_ms = rows[-1]["scene_elapsed_ms"] - rows[0]["scene_elapsed_ms"]
    remaining = {"score": 9250 - 5300, "reward": 14250 - 10300}.get(stage, duration - age)
    case.assertLess(window_ms, remaining, "采样跨阶段，请减少 --frames")
    quarter = len(rows) // 4
    return dict(map=state["map_path"], pvp=state["pvp"], elapsed_ms=window_ms,
                screenshot_sha256=hashlib.sha256(capture.read_bytes()).hexdigest(),
                all_frames=summarize(rows), first_quarter=summarize(rows[:quarter]),
                last_quarter=summarize(rows[-quarter:]))


def main():
    """为每个阶段重新创建测试账号、房间和进程，避免跨局缓存干扰。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--frames", type=int, default=1200)
    parser.add_argument("--stages", nargs="+", choices=STAGES, default=STAGES)
    parser.add_argument("--compare", type=Path, help="逐阶段检查与基准目录中固定时刻的 PNG 完全相同")
    args = parser.parse_args()
    if args.frames < 8:
        parser.error("至少采集 8 帧")
    folder = args.output.resolve()
    folder.mkdir(parents=True, exist_ok=False)
    summary = dict(client_sha256=hashlib.sha256(chars.CLIENT.read_bytes()).hexdigest(),
                   frames=args.frames, stages={})
    for stage in args.stages:
        case = Pvp()
        case.setUp()
        try:
            result = profile(case, folder, stage, args.frames)
            print(stage, result["all_frames"], flush=True)
            summary["stages"][stage] = result
            (folder / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf8")
            if args.compare:
                expected = (args.compare / (stage + ".png")).read_bytes()
                case.assertEqual(result["screenshot_sha256"], hashlib.sha256(expected).hexdigest(), stage)
        finally:
            case.tearDown()


if __name__ == "__main__":
    main()
