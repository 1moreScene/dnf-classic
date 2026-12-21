"""在同一机器上交替运行优化前后的 Rust 测试程序，校验预热周期每一帧。"""
import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys


def build():
    """构建当前工作区的 Release 测试程序，使用 Cargo 报告定位可执行文件。"""
    result = subprocess.run(
        ["cargo", "test", "--locked", "-p", "dnf-client", "--release", "--lib",
         "--no-run", "--message-format=json"], check=True, stdout=subprocess.PIPE, text=True)
    return next(Path(item["executable"]) for item in map(json.loads, result.stdout.splitlines())
                if item.get("executable") and item["target"]["name"] == "dnf_client")


def measure(binary, backend, path):
    """隔离后端和调试开关，保留原始逐帧计时。"""
    env = os.environ.copy()
    for key in ("DNF_DISABLE_DRAW_CACHE", "DNF_TEST_GPU", "DNF_TRACE_UPLOAD",
                "DNF_VERIFY_DRAW_CACHE", "DNF_DRAW_PROFILE", "DNF_FRAME_PROFILE"):
        env.pop(key, None)
    env.update(DNF_RENDERER=backend, DNF_MAP_PROFILE=str(path.resolve()))
    subprocess.run([str(binary.resolve()), "--ignored", "--exact",
                    "dungeon::render_benchmark::map_profile::map_layers", "--nocapture"],
                   env=env, check=True)
    return json.loads(path.read_text())


def summarize(case):
    """单位为微秒、条、像素和字节。GPU 尾帧回读仅计入整段均值。"""
    rows = case["samples"]
    fields = ("scene_us", "record_us", "compose_submit_us", "commands", "pixels",
              "textures_B", "commands_B", "indices_B")
    result = {key: statistics.mean(col) / (1000 if i < 3 else 1)
              for i, (key, col) in enumerate(zip(fields, zip(*rows)))}
    times = sorted(sum(row[:3]) / 1000 for row in rows)
    result.update(mean_us=case["elapsed_ns"] / len(rows) / 1000,
                  p50_us=statistics.median(times), p95_us=times[len(times) * 95 // 100],
                  warm_textures_B=case["warm_upload"][0], frames=len(rows))
    return result


def main():
    """各轮倒置次序，比较所有后端与基线软件画布的像素摘要。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--current", type=Path)
    parser.add_argument("--trials", type=int, default=3)
    hardware = {"darwin": ["metal"], "win32": ["dx11", "dx12", "vulkan"]}.get(sys.platform, ["vulkan"])
    parser.add_argument("--backends", nargs="+", choices=["software", *hardware],
                        default=["software", hardware[0]])
    args = parser.parse_args()
    if args.trials < 1 or len(set(args.backends)) != len(args.backends):
        parser.error("至少运行一轮，后端不可重复")
    args.output.mkdir(parents=True)
    versions = {"before": args.baseline} if args.baseline else {}
    versions["current"] = args.current or build()
    runs = [(v, b) for b in args.backends for v in versions]
    expected = {}
    groups = {}
    for trial in range(args.trials):
        for version, backend in (runs if trial % 2 == 0 else reversed(runs)):
            name = f"{version}-{backend}"
            data = measure(versions[version], backend, args.output / f"{name}-{trial}.json")
            for case, result in data.items():
                hashes = result["hashes"]
                ref = expected.setdefault(case, hashes)
                if ref != hashes:
                    diff = next((i for i, (a, b) in enumerate(zip(ref, hashes)) if a != b), "length")
                    raise ValueError(f"{name} {case} {trial} 像素不一致，帧 {diff}")
                groups.setdefault(f"{name}-{case}", []).append(summarize(result))
    summary = {name: {k: round(statistics.median(row[k] for row in rows), 3)
                      for k in rows[0]} for name, rows in groups.items()}
    checks = {case: len(hashes) for case, hashes in expected.items()}
    (args.output / "verification.json").write_text(json.dumps(
        {"frames_per_cycle": checks, "trials": args.trials, "backends": args.backends,
         "versions": list(versions), "pixel_hashes_match": True}, indent=2) + "\n")
    text = json.dumps(summary, indent=2)
    (args.output / "summary.json").write_text(text + "\n")
    print(text)


if __name__ == "__main__":
    main()
