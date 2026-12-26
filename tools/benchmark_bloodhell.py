"""回放天帷禁地 6003 上门或 6005 双消化液，检查采样画面并统计离屏帧耗时。"""
import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess

from benchmark_map_layers import build

ROOT = Path(__file__).resolve().parents[1]
CASE = "dungeon::combat::bloodhell_gate::bloodhell_profile"


def measure(binary, path, jitter, pair=False, step=2):
    """使用软件合成和同一份 PVF，固定粒子随机时钟并隔离外部绘制调试开关。"""
    frames = 3400 // step if pair else 1500
    env = dict(os.environ, DNF_RENDERER="software", DNF_MAP_PROFILE=str(path.resolve()),
               DNF_BLOODHELL_FRAMES=str(frames), DNF_BLOODHELL_JITTER=str(int(jitter)),
               DNF_BLOODHELL_PAIR=str(int(pair)), DNF_BLOODHELL_STEP=str(step),
               RUST_MIN_STACK="16777216")
    for key in ("DNF_DISABLE_DRAW_CACHE", "DNF_TEST_GPU", "DNF_VERIFY_DRAW_CACHE",
                "DNF_DRAW_PROFILE", "DNF_FRAME_PROFILE"):
        env.pop(key, None)
    subprocess.run([str(binary.resolve()), "--exact", CASE, "--ignored", "--quiet"],
                   check=True, cwd=ROOT, env=env)
    data = json.loads(path.read_bytes())
    if len(data["samples"]) != frames or len(data["hashes"]) != frames // 10:
        raise ValueError(f"{path} 采样不完整")
    if pair and (len(data["elapsed_ms"]) != frames or len(data["particles"]) != frames
                 or max(data["particles"]) < 2 * (700 // step - 1)):
        raise ValueError(f"{path} 未覆盖双机关持续发射")
    return data


def segments(data, pair):
    """6005 按游戏时钟分段，避免把发射结束后的密集旋转和烟雾消散混在一起。"""
    rows = data["samples"]
    if pair:
        for label, start, end in [("idle", 100, 650), ("emitting", 700, 1400),
                                  ("rotating", 1400, 2100), ("dense", 2100, 2600),
                                  ("fading", 2600, 3300)]:
            yield label, [row for ms, row in zip(data["elapsed_ms"], rows, strict=True)
                          if start <= ms < end]
    else:
        yield "both", rows[100:]
        yield "gate", rows[760:]


def timings(rows):
    """取整帧的中位数和慢帧分位数，单位毫秒，原始分段纳秒记录保留在输出目录。"""
    values = sorted(row[-1] / 1e6 for row in rows)
    return [statistics.median(values), values[len(values) * 95 // 100], values[len(values) * 99 // 100]]


def main():
    """每轮调换新旧程序顺序，按更新间隔分别核对画面和各轮计时中位数。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--current", type=Path)
    parser.add_argument("--trials", type=int, default=3)
    parser.add_argument("--pair", action="store_true", help="回放 6005 两处消化液同时喷烟")
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("至少运行一轮")
    args.output.mkdir(parents=True)
    runs = [("before", args.baseline)] if args.baseline else []
    runs.append(("current", args.current or build()))
    report = {}
    cases = [(False, "fixed", 2), (True, "variable", 2)]
    if args.pair:
        cases.extend([(False, "4ms", 4), (False, "stress", 1)])
    for jitter, label, step in cases:
        expected = None
        population = None
        groups = {}
        for trial in range(args.trials):
            for version, binary in (runs if trial % 2 == 0 else reversed(runs)):
                path = args.output / f"{label}-{version}-{trial}.json"
                data = measure(binary, path, jitter, args.pair, step)
                if expected is None:
                    expected = data["hashes"]
                    population = data.get("particles")
                if args.pair and population != data["particles"]:
                    raise ValueError(f"{path} 逐帧粒子数量改变")
                for i, (a, b) in enumerate(zip(expected, data["hashes"], strict=True)):
                    if a != b:
                        raise ValueError(f"{path} 第 {i * 10} 帧像素改变")
                for view, samples in segments(data, args.pair):
                    key = f"{label}-{version}-{view}"
                    groups.setdefault(key, []).append(timings(samples))
        for key, trials in groups.items():
            report[key] = {name: round(statistics.median(samples), 4)
                           for name, samples in zip(("p50_ms", "p95_ms", "p99_ms"), zip(*trials))}
    text = json.dumps(report, indent=2)
    (args.output / "summary.json").write_text(text + "\n", encoding="utf8")
    print(text)


if __name__ == "__main__":
    main()
