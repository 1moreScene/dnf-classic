"""常驻两个 Release 进程，交替回放同一组战斗帧，逐帧比较软件与硬件输出。"""
import argparse
from contextlib import ExitStack, contextmanager
import json
import os
from pathlib import Path
from statistics import mean, median
import subprocess
import sys

from benchmark_map_layers import build


@contextmanager
def worker(binary, backend):
    """每版只加载一次素材，阻塞等待下一轮指令时不参与渲染。"""
    env = os.environ.copy()
    for key in ("DNF_DISABLE_DRAW_CACHE", "DNF_TEST_GPU", "DNF_TRACE_UPLOAD",
                "DNF_VERIFY_DRAW_CACHE", "DNF_DRAW_PROFILE", "DNF_FRAME_PROFILE"):
        env.pop(key, None)
    env["DNF_RENDERER"] = backend
    args = [str(binary.resolve()), "--ignored", "--exact",
            "dungeon::render_benchmark::map_profile::battle_cycles", "--nocapture"]
    with subprocess.Popen(args, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True) as process:
        try:
            for line in process.stdout:
                if "READY " in line:
                    yield process
                    break
            else:
                raise RuntimeError(f"{args} 未启动战斗测试")
        finally:
            process.stdin.close()
            process.stdout.read()
        if process.wait():
            raise RuntimeError(f"{args} 退出异常")


def cycle(process, mode):
    """请求完整动画周期，仅校验轮逐帧读回。"""
    print(mode, file=process.stdin, flush=True)
    for line in process.stdout:
        if line.startswith("DATA "):
            return json.loads(line[5:])
    raise RuntimeError(f"{process.args} 未返回采样数据")


def summarize(data):
    """排队模式的整段均值含排空队列时间，逐帧分位数只含主线程工作。"""
    rows = data["samples"]
    times = sorted(sum(r[:3]) / 1000 for r in rows)
    return dict(mean_us=data["elapsed_ns"] / len(rows) / 1000,
                p50_us=median(times), p95_us=times[len(times) * 95 // 100],
                p99_us=times[len(times) * 99 // 100],
                record_us=mean(r[0] for r in rows) / 1000,
                compose_submit_us=mean(r[1] for r in rows) / 1000,
                wait_us=mean(r[2] for r in rows) / 1000,
                texture_bytes=sum(r[6] for r in rows))


def variation(cycles):
    """统计所有帧的长尾，以及同一动画帧跨轮次相对该帧中位数的偏差。"""
    times = sorted(t for cycle in cycles for t in cycle)
    deviations = []
    for frame in zip(*cycles):
        center = median(frame)
        deviations.extend(abs(t - center) for t in frame)
    deviations.sort()
    return dict(all_p95_us=round(times[len(times) * 95 // 100], 3),
                all_p99_us=round(times[len(times) * 99 // 100], 3),
                same_frame_deviation_p95_us=round(deviations[len(deviations) * 95 // 100], 3))


def compare(runs):
    """各列取每轮统计量的中位数，变化率先按同轮配对再取中位数。"""
    result = {name: {k: round(median(r[k] for r in rows), 3) for k in rows[0]}
              for name, rows in runs.items()}
    for key in ("mean_us", "p95_us", "p99_us"):
        ratios = [b[key] / a[key] for a, b in zip(runs["before"], runs["current"])]
        result[key] = dict(change_pct=round((median(ratios) - 1) * 100, 2),
                           faster=sum(v < 1 for v in ratios))
    return result


def main():
    """按后端分别比较，所有版本共用软件或首个后端的画面指纹。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--baseline", required=True, type=Path)
    parser.add_argument("--current", type=Path)
    parser.add_argument("--trials", type=int, default=20)
    devices = {"darwin": ["metal"], "win32": ["dx12", "vulkan"]}.get(sys.platform, ["vulkan"])
    parser.add_argument("--backends", nargs="+", default=["software", devices[0]],
                        choices=["software", *devices])
    args = parser.parse_args()
    if args.trials < 1 or len(set(args.backends)) != len(args.backends):
        parser.error("至少运行一轮，后端不可重复")
    args.output.mkdir(parents=True)
    binaries = {"before": args.baseline, "current": args.current or build()}
    hashes = None
    summary = {"trials": args.trials, "binaries": {k: str(v) for k, v in binaries.items()}}
    for backend in args.backends:
        with ExitStack() as stack:
            workers = {k: stack.enter_context(worker(v, backend)) for k, v in binaries.items()}
            for name, process in workers.items():
                data = cycle(process, "verify")
                (args.output / f"{backend}-{name}-verify.json").write_text(json.dumps(data))
                if hashes is None:
                    hashes = data["hashes"]
                if not hashes or hashes != data["hashes"] or len(hashes) != len(data["samples"]):
                    raise ValueError(f"{backend} {name} 画面或帧数不一致")
            for mode in (["queue"] if backend == "software" else ["queue", "sync"]):
                runs = {k: [] for k in workers}
                cycles = {k: [] for k in workers}
                for trial in range(args.trials):
                    for name in (workers if trial % 2 == 0 else reversed(workers)):
                        data = cycle(workers[name], mode)
                        file = args.output / f"{backend}-{mode}-{name}-{trial}.json"
                        file.write_text(json.dumps(data))
                        if data["last"] != hashes[-1] or len(data["samples"]) != len(hashes):
                            raise ValueError(f"{file} 尾帧或帧数不一致")
                        runs[name].append(summarize(data))
                        cycles[name].append([sum(r[:3]) / 1000 for r in data["samples"]])
                result = compare(runs)
                for name in workers:
                    result[name].update(variation(cycles[name]))
                summary[f"{backend}-{mode}"] = result
    summary["verified_frames"] = len(hashes)
    text = json.dumps(summary, indent=2)
    (args.output / "summary.json").write_text(text + "\n")
    print(text)


if __name__ == "__main__":
    main()
