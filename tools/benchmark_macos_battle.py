"""用实时怪物与四属性命中测量 macOS 前台游戏的最低一秒帧率。"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

from benchmark_macos_tutorial import ROOT, summarize


def run(args):
    """在独立配置目录中运行主线程窗口，核验画面、负载、连续提交时间和验收下限。"""
    out = args.output.resolve()
    out.mkdir(parents=True)
    profile = out/'window.json'
    build = 'debug' if args.dev else 'release'
    command = [ROOT/'target'/build/'examples/battle_benchmark']
    if args.visible:
        command.append('--visible')
    with tempfile.TemporaryDirectory() as config, (out/'window.log').open('wb') as log:
        env = {k: v for k, v in os.environ.items() if not k.startswith('DNF_')}
        env.update(DNF_CONFIG_DIR=config, DNF_FRAME_PROFILE=str(profile),
                   DNF_FRAME_PROFILE_FRAMES=str(args.frames), DNF_FRAME_PROFILE_PNG=str(out/'frame.png'))
        proc = subprocess.run(command, env=env, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT,
                              timeout=30)
    log = (out/'window.log').read_text()
    if proc.returncode:
        raise RuntimeError(log[-1200:])
    return report(args, out, log)


def report(args, out, log):
    """从零时刻开始复算所有连续一秒窗口，并独立检查每次交付间隔。"""
    build = 'debug' if args.dev else 'release'
    data = json.loads((out/'window.json').read_bytes())
    if not data['completed'] or data['presented_frames'] != args.frames:
        raise RuntimeError('窗口提交未完成')
    if 'renderer=Metal' not in log:
        raise RuntimeError(f'默认启动未使用 Metal\n{log[-1200:]}')
    summary = summarize(data, args.warmup)
    summary.update(json.loads(next(s[7:] for s in log.splitlines() if s.startswith('battle='))))
    times = [0] + [f['elapsed_wall_ns'] for f in data['frames']]
    times = times[args.warmup:]
    intervals = [b - a for a, b in zip(times, times[1:])]
    if min(intervals) <= 0:
        raise RuntimeError('完成时间必须严格递增')
    worst = max(intervals)
    summary.update(build=build, worst_frame=args.warmup + intervals.index(worst) + 1,
                   over_500us=sum(dt > 500000 for dt in intervals),
                   samples_seconds=round((times[-1] - times[0]) / 1e9, 4),
                   copy_frames=sum(f['gpu']['copy'] for f in data['frames']))
    # 同时保留排除开窗阶段的区间，主判定仍使用指定的完整采样段。
    if args.frames > 250:
        steady = summarize(data, 250)
        steady_times = [f['elapsed_wall_ns'] for f in data['frames'][249:]]
        summary['after_250'] = dict(fps=steady['fps'], min_1s=steady['min_1s'],
                                    worst_us=round(max(b - a for a, b in zip(steady_times, steady_times[1:])) / 1000, 2))
    summary.update(frames=args.frames, warmup=args.warmup, verified='IOSurface verified=' in log,
                   visible=args.visible, worst_us=round(worst/1e3, 2), worst_fps=round(1e9/worst, 1))
    summary['valid'] = (args.visible and summary['verified'] and not summary['vsync']
                        and summary['map'].lower() == 'map/astraythief/s6201.map'
                        and summary['min_mobs'] >= 40 and summary['waves'] >= 2
                        and summary['min_layers'] >= 480
                        and summary['received_hits'] == 40 * summary['waves']
                        and not summary['player_dead'] and summary['updates'] >= args.frames
                        and times[-1]-times[0] >= 10**9)
    summary['pass_1s'] = summary['valid'] and summary['min_1s'] >= 2000
    summary['pass_every_frame'] = summary['valid'] and worst <= 500000
    (out/'summary.json').write_text(json.dumps(summary, indent=2)+'\n')
    print(json.dumps(summary), flush=True)
    return summary['pass_every_frame']


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--visible', action='store_true')
    parser.add_argument('--dev', action='store_true', help='运行与 VS Code 同一构建配置的探针')
    parser.add_argument('--frames', type=int, default=16500)
    parser.add_argument('--warmup', type=int, default=0, help='排除开头的提交次数，默认计入全部帧')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    if not 0 <= args.warmup < args.frames:
        parser.error('预热帧数必须非负且小于总帧数')
    raise SystemExit(0 if run(args) else 1)
