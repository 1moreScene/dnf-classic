"""离屏回放 6805，分段对照 40 只幼虫聚集、互食和成长时的帧耗时与画面。"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys

from benchmark_map_layers import build


def measure(binary, backend, path):
    """运行真实房间更新、界面构建与绘制，保留每两秒一组的原始统计。"""
    env = os.environ.copy()
    for name in ('DNF_DISABLE_DRAW_CACHE', 'DNF_TEST_GPU', 'DNF_DRAW_PROFILE', 'DNF_FRAME_PROFILE'):
        env.pop(name, None)
    env['DNF_RENDERER'] = backend
    with path.open('x') as log:
        subprocess.run([str(binary.resolve()), '--ignored', '--exact',
                        'dungeon::combat::last_actions::screaming_cave_swarm_profile', '--nocapture'],
                       check=True, env=env, stdout=log, stderr=subprocess.STDOUT)
    rows = [line.split(' ns(avg,p95,p99,max) ') for line in path.read_text().splitlines()
            if line.startswith('swarm ')]
    if len(rows) != 6:
        raise ValueError(f'{path} 未完成 12 秒回放')
    return [(state, json.loads(stats)) for state, stats in rows]


def main():
    """交替执行两版程序，画面和存活数一致时才汇总各阶段耗时中位数。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--baseline', type=Path)
    parser.add_argument('--current', type=Path)
    parser.add_argument('--trials', type=int, default=3)
    backends = ['software', 'metal'] if sys.platform == 'darwin' else ['software']
    parser.add_argument('--backends', nargs='+', choices=backends, default=backends)
    args = parser.parse_args()
    if args.trials < 1 or len(set(args.backends)) != len(args.backends):
        parser.error('至少运行一轮，后端不可重复')
    versions = {'before': args.baseline} if args.baseline else {}
    versions['current'] = args.current or build()
    digests = {name: hashlib.sha256(binary.read_bytes()).hexdigest()
               for name, binary in versions.items()}
    if len(set(digests.values())) != len(versions):
        parser.error('两份程序完全相同，请在独立构建目录中重新编译')
    args.output.mkdir(parents=True)
    runs = [(f'{name}-{backend}', binary, backend)
            for backend in args.backends for name, binary in versions.items()]
    samples = {}
    expected = {}
    for i in range(args.trials):
        for name, binary, backend in runs if i % 2 == 0 else reversed(runs):
            path = args.output / f'{name}-{i}.log'
            for state, stats in measure(binary, backend, path):
                time = state.split()[1]
                if expected.setdefault(time, state) != state:
                    raise ValueError(f'{path} 回放发生差异，预期 {expected[time]}，实际 {state}')
                samples.setdefault(name, {}).setdefault(time, []).append(stats)
    summary = {}
    for name, stages in samples.items():
        summary[name] = {}
        for time, rows in stages.items():
            summary[name][time] = {
                f'{phase}_{metric}_us': round(statistics.median(row[j][k] for row in rows) / 1000, 2)
                for j, phase in enumerate(('update', 'scene', 'draw', 'total'))
                for k, metric in enumerate(('mean', 'p95', 'p99', 'max'))}
        print(name, '各阶段平均帧耗时（微秒）', [v['total_mean_us'] for v in summary[name].values()])
    (args.output / 'summary.json').write_text(json.dumps(dict(sha256=digests, states=expected, results=summary), indent=2))


if __name__ == '__main__':
    main()
