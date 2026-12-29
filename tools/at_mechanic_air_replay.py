"""真实按键与技能环施放 59、63、83，复核原画布行距、时钟、方向和各阶段变化。"""
from argparse import ArgumentParser
import json
import os
from pathlib import Path
import subprocess
import tempfile

from at_mechanic_replay import ROOT, read_frame


def verify(folder, comparison=None):
    """按实际画布宽度读回所有帧，比较同一方向的阶段和左右运动中的画面。"""
    summary = {}
    for width in (854, 1043):
        for skill in (59, 63, 83):
            stages = ['start', 'robot', 'flight', 'exit']
            if skill != 63:
                stages.insert(1, 'field')
            by_side = []
            for side in ('left', 'right'):
                prefix = f'air-{skill}-{width}-{side}'
                files = sorted((int(p.stem.rsplit('-', 1)[1]), p)
                               for p in folder.glob(f'{prefix}-*.png'))
                if len(files) != len(stages):
                    raise ValueError(f'{prefix} 缺少画面或目录中混入了其他运行结果')
                if comparison and width == 854:
                    for _, path in files:
                        if path.read_bytes() != (comparison / path.name).read_bytes():
                            raise ValueError(f'{prefix} 桌面回放出现差异 {path.name}')
                images = {stage: dict(ms=ms, digest=read_frame(p, width))
                          for stage, (ms, p) in zip(stages, files)}
                if len({v['digest'] for v in images.values()}) < 3:
                    raise ValueError(f'{prefix} 施放、持续、退场未见完整变化')
                if images['flight']['ms'] - images['robot']['ms'] < 1200:
                    raise ValueError(f'{prefix} 持续画面过早')
                by_side.append(images)
                summary[prefix] = images
            if all(by_side[0][key]['digest'] == by_side[1][key]['digest']
                   for key in ('robot', 'flight')):
                raise ValueError(f'{width} 技能 {skill} 两种方向的画面完全一致')
    return summary


def main():
    """复用当前已编译的客户端单测程序。指定已有帧目录时只读回和统计。"""
    args = ArgumentParser(description=__doc__)
    mode = args.add_mutually_exclusive_group(required=True)
    mode.add_argument('--binary', type=Path)
    mode.add_argument('--verify', type=Path)
    args.add_argument('--compare-desktop', type=Path, help='逐字节比对已保存的另一次桌面回放')
    opt = args.parse_args()
    if opt.binary:
        root = ROOT / 'artifacts' / 'at_mechanic_gseries'
        root.mkdir(parents=True, exist_ok=True)
        folder = Path(tempfile.mkdtemp(prefix='air-', dir=root))
        print(folder, flush=True)
        env = dict(os.environ, DNF_AT_MECHANIC_FRAMES=str(folder), RUST_MIN_STACK=str(16 << 20))
        subprocess.run([opt.binary.resolve(), 'at_mechanic_air_wide_render', '--test-threads=1',
                        '--nocapture'], env=env, cwd=ROOT, check=True)
    else:
        folder = opt.verify
    summary = verify(folder, opt.compare_desktop)
    (folder / 'air-summary.json').write_text(json.dumps(summary, indent=2) + '\n')
    print(len(summary), '组', sum(map(len, summary.values())), '帧通过')


if __name__ == '__main__':
    main()
