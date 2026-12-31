"""仅在临时副本登记独立 Rust 测试，核对第七阶段指定的开工快照及输出。"""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import run
import probe_paths as probes

P = run.OUTPUT / 'phase7'
BASE = P / 'entry/baseline.json'
DIGEST = 'c2e718d4afe603f3306ae5beb899f115a3a807dbbe71af7dbd5de159dc34572a'
CODE = ['crates/**/*.rs', 'crates/**/Cargo.toml']
TEST = 'tests/skill_architecture/phase7'
MODULES = {
    'aura': probes.PLAYER,
    'apc': probes.AIR,
    'pause': probes.PEER,
    'souls': probes.PLAYER,
    'contacts': probes.PLAYER,
    'gseries': probes.G_SERIES,
    'wall': probes.STORM,
    'baekho': probes.BAEKHO,
    'buff': probes.BUFF,
}


def write(path, obj):
    """新增记录禁止复用输出目录。"""
    with path.open('x') as f:
        json.dump(obj, f, ensure_ascii=False, indent=1)


def baseline():
    """只接受主会话封存的工作树、同版工具链、输入和原程序。"""
    assert run.digest(BASE) == DIGEST
    base = run.compare.read(BASE)
    assert subprocess.check_output(['rustc', '-Vv'], text=True) == base['rustc']
    for k in ('suite', 'executables'):
        assert run.manifest(run.ROOT, base[k]) == base[k]
    assert run.manifest(BASE.parent/'original', base['files']) == base['files']
    return base


def overlay(home, names):
    """把探针放入对应夹具的子模块，只修改副本。"""
    for name in names:
        source = f'{TEST}/{name}_test.rs'
        (home/TEST).mkdir(parents=True, exist_ok=True)
        shutil.copy2(run.ROOT/source, home/source)
        item = f'\n#[cfg(test)]\nmod phase7_{name} {{ include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../{source}")); }}\n'
        MODULES[name].append(home, item)


def probe(out, tag, names):
    """旧、新源码使用不同目录，保存登记差异、测试程序、执行命令和业务输出。"""
    base = baseline()
    src = BASE.parent/'original' if tag == 'before' else run.ROOT
    original = run.manifest(src, CODE)
    if tag == 'before':
        assert original == base['sources']
    for name in ('Cargo.lock', 'Cargo.toml', 'rust-toolchain.toml'):
        assert run.digest(src/name) == base['files'][name]
    dest = P/out
    dest.mkdir()
    home = dest/'source'
    # crates 中会直接引入 jobs 下的独立回归，所以使用与该版源码配套的测试树。
    shutil.copytree(BASE.parent/'original', home, ignore=shutil.ignore_patterns('crates', 'jobs', 'wide_audit'))
    # Assets 在单元测试中按固定路径载入原包读取器，必须配套使用同一版文件。
    wide, = re.findall(r'tools/wide_audit/source(?:_test)?\.rs', (src / 'crates/client/src/assets.rs').read_text())
    (home / wide).parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(src / wide, home / wide)
    jobs = Path('tests/skill_architecture/jobs')
    shutil.copytree(src / jobs, home / jobs)
    assert run.manifest(home, [str(jobs / '**/*.rs')]) == run.manifest(src, [str(jobs / '**/*.rs')])
    shutil.copytree(src/'crates', home/'crates')
    for name in ('dnf-client','raw-exe','docs/pvf-script','docs/resources'):
        (home/name).symlink_to(run.ROOT/name)
    assert run.manifest(home, CODE) == original
    overlay(home, names)
    entries = run.manifest(home, CODE)
    inputs = run.manifest(home, [f'{TEST}/{n}_test.rs' for n in names])
    cmd = [*run.cargo('test'), '-p', 'dnf-game', '--lib', '--no-run']
    info = dict(base=DIGEST, tag=tag, sources=original, names=names, inputs=inputs,
                registered={k:v for k,v in entries.items() if original.get(k)!=v}, command=cmd)
    write(dest/'source.json',info)
    log = run.execute(home, dest, 'build', cmd)
    assert str(home/'crates/game') in log
    exe = home/re.search(r'Executable unittests .*? \((.+)\)',log)[1]
    binary = dest/'game-tests'
    shutil.copy2(exe,binary)
    info['program'] = run.digest(binary)
    assert info['program'] == run.digest(exe)
    write(dest/'identity.json',info)
    log = run.execute(home,dest,'tests',[binary,'--test-threads=1','--nocapture','phase7_'])
    count = sum((home/n).read_text().count('#[test]') for n in inputs)
    assert count and f' {count} passed; 0 failed;' in log
    assert original == run.manifest(src,CODE) and entries == run.manifest(home,CODE)
    events = re.findall(r'P7 [^\n]+',log)
    assert events and all(f'::phase7_{n}::' in log for n in names)
    write(dest/'events.json',events)
    print(tag,count,len(events),info['program'])


def main():
    """分批可选部分测试，最终对照必须在两份程序执行相同探针。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('tag', choices=['before','after'])
    parser.add_argument('output')
    parser.add_argument('--only',nargs='+',choices=MODULES)
    parser.add_argument('--compare')
    args = parser.parse_args()
    os.environ.update(CARGO_TARGET_DIR=str(P/'target'), TMPDIR=str(P/'tmp'))
    probe(args.output,args.tag,args.only or list(MODULES))
    if args.compare:
        old, new = (P/n for n in [args.compare,args.output])
        a,b=(run.compare.read(d/'identity.json') for d in [old,new])
        assert a['tag']=='before' and b['tag']=='after'
        assert a['inputs']==b['inputs'] and a['names']==b['names']
        assert all(run.digest(d/'game-tests')==r['program'] for d,r in [(old,a),(new,b)])
        assert (old/'events.json').read_bytes()==(new/'events.json').read_bytes()
        print('逐项一致',args.compare,args.output)


if __name__=='__main__':
    main()
