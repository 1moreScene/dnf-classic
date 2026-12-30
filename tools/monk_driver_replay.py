"""回放意念驱动的双端收发与触控，独立核对实际桌面、手机宽屏的八个取样时点。"""
import argparse
from itertools import product
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tests'))
from test_ui_runtime import png
from viewport import SIZE


def check_frames(folder):
    """按装备和原时钟组织画面，以各自行距解码。短按重插取 6B4062 的起点、中点和落地点。"""
    for weapon, (width, height) in product((35000, 35001, 35300, 35600, 35900, 36200), (SIZE, (1067, 480))):
        frames = {}
        for path in folder.glob(f'driver-{weapon}-{width}-*.png'):
            time = int(path.stem.rsplit('-', 1)[1])
            w, h, rows = png(path)
            assert (w, h) == (width, height), path
            assert len(rows) == h and all(len(row) == 3 * w for row in rows), path
            frames[time] = rows
        times = sorted(frames)
        assert len(times) == 8 and times[:2] == [1200, 1210] and times[-3:] == [13000, 25200, 25500], (weapon, times)
        assert [t - times[2] for t in times[2:5]] == [0, 35, 70], (weapon, times)
        for a, b in zip(times, times[1:]):
            assert frames[a] != frames[b], (weapon, a, b)
        print(f'{weapon}  {width}×{height}  {times}')


def run():
    """可复用最新测试二进制，或直接检查合并测试已保存的画面和日志。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('frames', type=Path)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument('--log', type=Path, nargs='+')
    source.add_argument('--binary', type=Path)
    args = parser.parse_args()
    if args.binary:
        env = dict(os.environ, RUST_MIN_STACK=str(32 << 20),
                   DNF_MONK_DRIVER_FRAMES=str(args.frames.resolve()))
        result = subprocess.run([str(args.binary.resolve()), 'monk_driver', '--test-threads=1'],
                                env=env, cwd=ROOT, text=True, stdout=subprocess.PIPE)
        print(result.stdout)
        result.check_returncode()
        report = result.stdout
    else:
        report = '\n'.join(path.read_text() for path in args.log)
    for test in ('monk_driver_udp', 'monk_driver_render'):
        assert f'::{test} ... ok' in report, test
    check_frames(args.frames)


if __name__ == '__main__':
    run()
