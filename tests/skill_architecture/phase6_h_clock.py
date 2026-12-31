"""在隔离副本把粒子、观察角色等共享随机源的系统时钟一起固定，逐次记录真实抽取。"""
import argparse
from contextlib import contextmanager
import difflib
import os
from pathlib import Path
import shutil
from unittest.mock import patch

import phase6_h_build as build
import phase6_h_net as net
import run

RANDOM = 'crates/game/src/random.rs'
DAMAGE = 'crates/game/src/character/damage.rs'
TEST = 'tests/skill_architecture/phase6/controlled/random_test.rs'
base_inputs, base_entries = build.inputs, build.entries


def inputs():
    """在原始轨迹输入清单上增加共享时钟观测文件。"""
    return {**base_inputs(), **run.manifest(run.ROOT, [TEST, 'tests/skill_architecture/phase6_h_clock.py'])}


def entries(root):
    """额外变更只在临时树内，抽取调用前后的状态直接存盘。"""
    result, diff = base_entries(root)
    for path in (RANDOM, DAMAGE):
        src = (root / path).read_text()
        if path == DAMAGE:
            line = 'pub fn system_milliseconds() -> u32 {'
            assert src.count(line) == 1
            data = src.replace(line, line + '\n    if std::env::var_os("DNF_H_FREEZE").is_some() { return 0; }')
        else:
            start = 'pub fn next_time_random('
            old = '    global.seed = global.seed.wrapping_add(clock());\n    global.next_value()'
            assert src.count(start) == src.count(old) == 1
            data = src.replace(start, '#[track_caller]\n' + start).replace(old, '''    let before = global.seed;
    let elapsed = clock();
    global.seed = global.seed.wrapping_add(elapsed);
    let result = global.next_value();
    record_draw(std::panic::Location::caller(), global, before, elapsed, result);
    result''')
            data += '\n' + (run.ROOT / TEST).read_text()
        result[path] = data
        diff += ''.join(difflib.unified_diff(src.splitlines(True), data.splitlines(True), path, path))
    return result, diff


@contextmanager
def fixed(mode):
    """两种观测共用一套测试程序。保留仅固定己方时钟的诊断场。"""
    assert 'DNF_H_FREEZE' not in os.environ
    assert mode in ('all', 'local')
    with (patch.object(build, 'entries', entries), patch.object(build, 'inputs', inputs),
          patch.dict(os.environ, {'DNF_H_FREEZE': '1'} if mode == 'all' else {})):
        yield


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binaries', type=Path)
    parser.add_argument('--check', action='store_true')
    parser.add_argument('--run', nargs=4, metavar=('DEST','VERSION','SEED','TRACK'))
    parser.add_argument('--mode', choices=['all','local'], default='all')
    args = parser.parse_args()
    bins = args.binaries.resolve()
    with fixed(args.mode):
        if args.run:
            folder, version, seed, track = args.run
            dest = Path(folder).resolve()
            net.collect(bins, dest, version, seed, track)
            net.live.dump(dest / 'random.json', dict(mode=args.mode, files=run.manifest(dest, ['draws-*.tsv'])))
        else:
            if not args.check:
                bins.mkdir()
                for f in (__file__, TEST, build.TRACK, build.__file__):
                    shutil.copy2(f, bins)
            for version in build.TAGS:
                if not args.check:
                    build.build(bins / version, version)
                print(version, build.verify(bins / version, version), flush=True)
