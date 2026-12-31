"""沿用前一次完整随机观测，另在逐帧战斗入口固定同一抽取起点。"""
import argparse
from contextlib import contextmanager
import difflib
from pathlib import Path
import shutil
from unittest.mock import patch

import phase6_h_build as build
import phase6_h_clock as clock
import phase6_h_net as net
import run

TEST = 'tests/skill_architecture/phase6/controlled/step_test.rs'


def inputs():
    """登记追加的输入，保留仅固定时钟的独立对照。"""
    return {**clock.inputs(), **run.manifest(run.ROOT, [TEST, 'tests/skill_architecture/phase6_h_step.py'])}


def entries(root):
    """原判交和所有抽取调用保持不变。差异以临时树的全部内容重建。"""
    result, _ = clock.entries(root)
    src = result[build.BATTLE]
    marker = 'self.resolve_ordered_monster_contacts(player, others, seat, now)?;'
    assert src.count(marker) == 1 and src.endswith('}\n')
    result[build.BATTLE] = src[:-2].replace(marker, 'phase6_replay::start_frame(player)?;\n        ' + marker
                                      ) + (run.ROOT / TEST).read_text() + '}\n'
    return result, ''.join(''.join(difflib.unified_diff((root / p).read_text().splitlines(True),
        text.splitlines(True), p,p)) for p,text in result.items())


@contextmanager
def fixed():
    """同时固定所有系统毫秒读数和每帧战斗起点。"""
    with (clock.fixed('all'), patch.object(build,'inputs',inputs), patch.object(build,'entries',entries)):
        yield


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binaries',type=Path)
    parser.add_argument('--check',action='store_true')
    parser.add_argument('--run',nargs=4,metavar=('DEST','VERSION','SEED','TRACK'))
    args = parser.parse_args()
    bins = args.binaries.resolve()
    with fixed():
        if args.run:
            folder,version,seed,track = args.run
            dest = Path(folder).resolve()
            assert track in build.TAGS
            net.collect(bins, dest, version, seed, track)
            net.live.dump(dest/'random.json', dict(mode='all',files=run.manifest(dest,['draws-*.tsv'])))
            net.live.dump(dest/'starts.json',run.manifest(dest,['frames-*.tsv']))
        else:
            if not args.check:
                bins.mkdir()
                for f in (__file__,TEST,clock.__file__,clock.TEST,build.TRACK,build.__file__):
                    shutil.copy2(f,bins)
            for tag in build.TAGS:
                if not args.check:
                    build.build(bins/tag,tag)
                print(tag,build.verify(bins/tag,tag),flush=True)
