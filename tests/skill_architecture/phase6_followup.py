"""冻结两版生产源码，复用第六阶段缓存，只在隔离副本接入独立测试。"""
import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess

import run

P = run.OUTPUT / 'phase6'
CODE = ['crates/**/*.rs', 'crates/**/Cargo.toml']
JOBS = 'crates/game/src/jobs/'
SUITE = 'tests/skill_architecture/phase6_followup/'
SAMPLES = ('old-net', 'old-repeat', 'formal-1', 'formal-2')
TESTS = ('dance', 'common', 'guns', 'mage')


def sha(text):
    """登记注入文本本身的摘要。"""
    return hashlib.sha256(text.encode()).hexdigest()


def register(names):
    """乱射探针需要读取私有发射时钟，其他探针仅使用职业模块入口。"""
    entries = {}
    for name in names:
        path = JOBS + ('gunner/at_ranger_dance/tests.rs' if name == 'dance' else 'mod.rs')
        entries.setdefault(path, '')
        if name != 'dance':
            entries[path] += (f'\n#[cfg(test)]\n#[path = "../../../../{SUITE}{name}_test.rs"]\n'
                              f'mod followup_{name};\n')
            continue
        entries[path] += (f'\n#[cfg(test)]\nmod followup_{name} {{\n'
                          f'    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../{SUITE}{name}_test.rs"));\n}}\n')
    return entries


def inputs(names):
    """核对四场原始可靠报文、席位、客户端输入与采样记录。包括没有进入正式对照的旧版复跑。"""
    with (P / 'net-final/random-shoot.tsv').open() as f:
        rows = list(csv.DictReader(f, delimiter='\t'))
    assert [(r['场次'], int(r['席'])) for r in rows] == [(n, s) for n in SAMPLES for s in (0, 1)]
    for r in rows:
        assert run.digest(P / r['场次'] / 'party/objects/session.json') == r['原件指纹']
    paths = [SUITE + n + '_test.rs' for n in names]
    paths += ['tests/skill_architecture/phase6_followup.py', 'tests/skill_architecture/phase6/fixtures/party.json',
              'tests/skill_architecture/run.py', 'dnf-client/Script.pvf']
    paths += [str((P / n / 'party/objects/session.json').relative_to(run.ROOT)) for n in SAMPLES]
    paths += ['tests/skill_architecture/jobs/**/*.rs', 'tests/skill_architecture/skills/**/*.rs',
              'tests/skill_architecture/skills/**/input.json', 'Cargo.lock', 'Cargo.toml', 'rust-toolchain.toml']
    result = run.manifest(run.ROOT, paths)
    assert all(k in result for k in paths if '*' not in k)
    assert result['dnf-client/Script.pvf'] == run.compare.read(P / 'entry/baseline.json')['inputs']['dnf-client/Script.pvf']
    return result


def sources(tag):
    """仅接受原始登记和最终全目标登记两版。"""
    if tag == 'before':
        record = run.compare.read(P / 'entry/baseline.json')
        assert record['head'] == run.REVISION
        root = P / 'original'
    else:
        record = run.compare.read(P / 'b6f/check.json')
        root = run.ROOT
    assert record['sources'] == run.manifest(root, CODE)
    return root, record['sources']


def capture(out, tag, names, fixed):
    """保存实际执行的程序与指纹，发生编译或业务断言失败时原样留下日志。"""
    dest = out / tag
    dest.mkdir()
    home = dest / 'source'
    home.mkdir()
    root, original = sources(tag)
    shutil.copytree(root / 'crates', home / 'crates')
    for name in ('config', 'tools', 'tests', 'dnf-client', 'raw-exe', 'docs'):
        (home / name).symlink_to(run.ROOT / name, target_is_directory=True)
    for name in ('Cargo.lock', 'Cargo.toml', 'rust-toolchain.toml'):
        assert run.digest(root / name) == fixed[name]
        shutil.copy2(root / name, home / name)
    assert run.manifest(home, CODE) == original
    additions = register(names)
    for path, text in additions.items():
        with (home / path).open('a') as f:
            f.write(text)
    expected = {**original, **run.manifest(home, additions)}
    assert run.manifest(home, CODE) == expected
    cmd = [*run.cargo('test'), '-p', 'dnf-game', '--lib', '--no-run']
    rustc = subprocess.check_output(['rustc', '-Vv'], text=True, cwd=home)
    assert rustc == run.compare.read(P / 'entry/baseline.json')['rustc']
    record = dict(names=names, inputs=fixed, rustc=rustc, command=cmd, sources=original,
                  injection={k: sha(v) for k, v in additions.items()}, entries=run.manifest(home, additions))
    (dest / 'inputs.json').write_text(json.dumps(record, indent=1))
    log = run.execute(home, dest, 'compile', cmd)
    assert 'Compiling dnf-game ' in log and str(home / 'crates/game') in log
    exe = home / re.search(r'Executable unittests .*? \((.+)\)', log)[1]
    binary = dest / 'game-tests'
    shutil.copy2(exe, binary)
    record['program'] = run.digest(exe)
    assert run.digest(binary) == record['program']
    (dest / 'program.json').write_text(json.dumps(record, indent=1))
    run.execute(home, dest, 'probe', [binary, '--test-threads=1', '--nocapture', 'phase6_followup_'],
                PHASE6_CAPTURE=str(P))
    assert inputs(names) == fixed and run.manifest(home, CODE) == expected
    return verify(dest, names, fixed)


def verify(dest, names, fixed):
    """复核独立登记、实际执行文件、生产树及每个完整测试名，不接受仅有输出而测试失败。"""
    root, original = sources(dest.name)
    data = run.compare.read(dest / 'program.json')
    assert data['inputs'] == fixed and data['program'] == run.digest(dest / 'game-tests')
    assert data['sources'] == original and data['names'] == names
    assert data['injection'] == {k: sha(v) for k, v in register(names).items()}
    home = dest / 'source'
    assert run.manifest(home, CODE) == {**original, **data['entries']}
    for path, text in register(names).items():
        assert (home / path).read_bytes() == (root / path).read_bytes() + text.encode()
    log = (dest / 'probe.log').read_text()
    tests = re.findall(r'^test (\S+::phase6_followup_\w+) \.\.\. ', log, re.M)
    count = sum((run.ROOT / SUITE / (n + '_test.rs')).read_text().count('#[test]') for n in names)
    assert len(set(tests)) == len(tests) == count and f' {count} passed; 0 failed;' in log
    events = re.findall(r'PROBE [^\n]+', log)
    assert events
    return dict(tests=tests, program=data['program'], events=events)


def main():
    """试运行可只编译一个模块，正式比较必须核对旧、新两套完整输出。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--check', action='store_true')
    parser.add_argument('--trial', nargs='+', choices=TESTS)
    args = parser.parse_args()
    out = args.output.resolve()
    names = args.trial or list(TESTS)
    fixed = inputs(names)
    os.environ.setdefault('CARGO_TARGET_DIR', str(P / 'target'))
    os.environ['CARGO_INCREMENTAL'] = '0'
    if not args.check:
        out.mkdir()
    results = []
    for tag in (['after'] if args.trial else ['before', 'after']):
        result = verify(out / tag, names, fixed) if args.check else capture(out, tag, names, fixed)
        print(tag, len(result['tests']), len(result['events']), result['program'], flush=True)
        results.append(result)
    if args.trial:
        return
    before, after = results
    assert before['program'] != after['program']
    assert before['tests'] == after['tests']
    assert before['events'] == after['events']
    print('逐项一致', sha('\n'.join(after['events'])))


if __name__ == '__main__':
    main()
