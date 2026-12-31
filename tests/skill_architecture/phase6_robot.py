"""仅在独立测试目录接入机械师上限对照，共用依赖缓存。默认不写工作树及冻结源码。"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import sys

import run
import probe_paths as probes


TEST = 'tests/skill_architecture/phase6/robot_limit_test.rs'
REGISTER = '\n#[cfg(test)]\ninclude!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../' + TEST + '"));\n'
CODE = ['crates/**/*.rs', 'crates/**/Cargo.toml']


def capture(root, folder, tag):
    """只允许已有测试入口增加 include，分别确认实际程序与执行输出。"""
    directory = folder / tag
    directory.mkdir()
    home = directory / 'source'
    home.mkdir()
    shutil.copytree(root / 'crates', home / 'crates')
    for name in ['config', 'tools', 'tests', 'dnf-client', 'raw-exe', 'docs']:
        (home / name).symlink_to(run.ROOT / name, target_is_directory=True)
    for name in ['Cargo.lock', 'Cargo.toml', 'rust-toolchain.toml']:
        shutil.copy2(root / name, home / name)
    original = run.manifest(root, CODE)
    assert run.manifest(home, CODE) == original
    entry = probes.ROBOT.select(home)
    relative = str(entry.relative_to(home))
    assert (root / relative) == probes.ROBOT.select(root)
    probes.ROBOT.append(home, REGISTER)
    inputs = run.manifest(home, [TEST])
    assert inputs and entry.read_text().removesuffix(REGISTER) == (root / relative).read_text()
    expected = {**original, relative: run.digest(entry)}
    assert run.manifest(home, CODE) == expected
    cmd = [*run.cargo('test'), '-p', 'dnf-game', '--lib', '--', '--test-threads=1',
           '--nocapture', 'phase6_robot_limit_both_jobs']
    record = dict(sources=original, injected=run.digest(entry), inputs=inputs, command=cmd,
                  registration=hashlib.sha256(REGISTER.encode()).hexdigest())
    (directory / 'inputs.json').write_text(json.dumps(record, indent=1))
    log = run.execute(home, directory, 'robot', cmd)
    assert 'Compiling dnf-game ' in log and str(home / 'crates/game') in log
    assert '1 passed; 0 failed' in log and run.manifest(home, CODE) == expected
    assert run.manifest(home, [TEST]) == inputs and original == run.manifest(root, CODE)
    exe = home / re.search(r'Running unittests .*? \((.+)\)', log)[1]
    shutil.copy2(exe, directory / 'game-tests')
    record['program'] = run.digest(exe)
    assert record['program'] == run.digest(directory / 'game-tests')
    rows = re.findall(r'(?:设置|拒绝) \d+/\d+/\d+[^\n]*', log)
    assert len(rows) == 16
    record['events'] = rows
    (directory / 'result.json').write_text(json.dumps(record, indent=1))
    return record


def main():
    """指定新目录，按旧版、最终版顺序调度两次独立编译。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path)
    args = parser.parse_args()
    directory = args.directory.resolve()
    directory.mkdir()
    os.environ.setdefault('CARGO_TARGET_DIR', str(directory / 'target'))
    os.environ['CARGO_INCREMENTAL'] = '0'
    frozen = directory / 'original'
    frozen.mkdir()
    run.original(frozen)
    before = capture(frozen, directory, 'before')
    after = capture(run.ROOT, directory, 'after')
    for key in ('inputs', 'registration', 'events'):
        assert before[key] == after[key], key
    assert before['program'] != after['program']
    print(*before['events'], sep='\n')


if __name__ == '__main__':
    main()
