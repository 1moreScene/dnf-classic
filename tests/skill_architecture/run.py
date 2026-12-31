"""在空目录采集两套 Rust 单元回放与双端频道，按完整输入表比较指定基线。"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

SUITE = Path(__file__).resolve().parent
ROOT = SUITE.parents[1]
OUTPUT = ROOT / 'artifacts/skill-architecture'
REVISION = '0ce793440105ef5e708a6dcb8b7fb8d3135782bc'
sys.path.insert(0, str(SUITE / 'drivers'))
import compare


def digest(path):
    """使用文件内容固定来源，包含被 Git 忽略的资源。"""
    with path.open('rb') as source:
        return hashlib.file_digest(source, 'sha256').hexdigest()


def manifest(root, patterns):
    """按相对路径收集输入或源码版本。"""
    return {str(p.relative_to(root)): digest(p) for glob in patterns for p in sorted(root.glob(glob)) if p.is_file()}


def archive_sources(root, revision, files, links):
    """只在临时目录导出指定版本。测试输入和游戏资源指向同一份文件。"""
    with tempfile.TemporaryFile() as archive:
        subprocess.run(['git', 'archive', revision, *files], cwd=ROOT, stdout=archive, check=True)
        archive.seek(0)
        subprocess.run(['tar', '-xf', '-'], cwd=root, stdin=archive, check=True)
    for name in links:
        (root / name).symlink_to(ROOT / name, target_is_directory=True)


def original(root):
    """使用第六阶段的原始模块登记，临时目录只引用同一份外部测试和资源。"""
    archive_sources(root, REVISION,
                    ('crates', 'Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', 'config', 'tools/wide_audit/source.rs'),
                    ('dnf-client', 'tests', 'raw-exe', 'docs'))
    for module, backend in [('client/src/action_effects_test.rs', 'client'),
                            ('game/src/dungeon/battle/peer.rs', 'game')]:
        source = (root / 'crates' / module).read_text()
        assert source.count('mod skills_test;') == 1
        assert f'tests/skill_architecture/skills/{backend}_test.rs' in source


def execute(root, dest, name, command, **variables):
    """每个命令独立保留日志和退出码，失败时输出末尾诊断。"""
    log = dest / (name+'.log')
    print(name, flush=True)
    with log.open('w') as stream:
        result = subprocess.run(command, cwd=root, stdout=stream, stderr=subprocess.STDOUT,
                                env=dict(os.environ, RUST_MIN_STACK=str(32 << 20), **variables))
    if result.returncode:
        raise RuntimeError(log.read_text()[-2400:])
    return log.read_text()


def cargo(action):
    """同一工具链和构建配置用于各版。"""
    profile = 'test' if action == 'test' else 'dev'
    options = ['debug=0', 'package.dnf-game.opt-level=0', 'package.dnf-client.opt-level=0']
    return ['cargo', action, '--locked', '--offline', '-j4',
            *(arg for opt in options for arg in ('--config', f'profile.{profile}.{opt}'))]


def capture(root, dest, network):
    """两个测试库分别运行，校验每个套件确实被发现并包含全部输入。"""
    inputs = manifest(ROOT, ['Cargo.lock', 'raw-exe/DNF.exe', 'dnf-client/Script.pvf', 'dnf-client/**/*.npk',
                             'dnf-client/*.json', 'tests/skill_architecture/skills/**/*', 'tests/skill_architecture/fixtures/*'])
    identity = dict(original=REVISION if root != ROOT else None, inputs=inputs,
                    rustc=subprocess.check_output(['rustc', '-Vv'], cwd=root, text=True),
                    sources=manifest(root, ['crates/**/*.rs', 'crates/**/Cargo.toml']))
    traces = dest/'traces'
    traces.mkdir()
    suites = sorted((SUITE/'skills').rglob('input.json'))
    expected = [case['name'] for path in suites for case in compare.read(path)]
    assert suites and len(set(expected)) == len(expected), '回放名称为空或重复'
    for crate in ['game', 'client']:
        log = execute(root, dest, crate, [*cargo('test'), '-p', 'dnf-'+crate, '--lib', '--',
                                        '--test-threads=1', 'skills_test::'], SKILL_TRACE_DIR=str(traces))
        # 枪手连射另有独立回放，不占 input.json。按输入清单逐一核对产出，保留漏跑检查。
        passed = re.findall(r'^test (\S+_replay) \.\.\. ok$', log, re.M)
        suites_run = [name for name in passed if not name.endswith('::gunner_test::phase6_gunner_volley_replay')]
        assert len(suites_run) == len(suites) and '0 failed' in log, (crate, suites_run)
        binary = re.search(r'Running unittests .*? \((.+)\)', log)[1]
        identity[crate] = digest(root / binary)
    assert sorted(expected) == sorted(p.stem for p in traces.glob('*.json'))
    if network:
        execute(root, dest, 'build', [*cargo('build'), '-p', 'dnf-client', '-p', 'dnf-server', '--bins'])
        env = {}
        for name in ('server', 'client'):
            path = dest / ('dnf-'+name)
            shutil.copy2(root/'target/debug'/path.name, path)
            identity[path.name] = digest(path)
            env['DNF_TEST_'+name.upper()] = str(path)
        execute(ROOT, dest, 'party', [sys.executable, '-B', SUITE/'drivers/party.py', dest/'party'], **env)
    (dest/'source.json').write_text(json.dumps(identity, indent=2))


def compare_runs(base, candidate, network):
    """仅比较原件、资源、用例和工具链一致的两次采集，保留所有采样差异。"""
    old, new = (compare.read(folder/'source.json') for folder in (base, candidate))
    for key in ('inputs', 'rustc'):
        assert old[key] == new[key], key
    before, after = base/'traces', candidate/'traces'
    traces = compare.frames(before, after)
    results = dict(traces=traces, png=compare.screenshots(before, after, traces))
    if network:
        results['party'] = compare.party(base/'party', candidate/'party')
    return results


def main():
    """默认重建原始版本、当前版本及对照。也可使用已封存的原始基线。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--base', type=Path)
    parser.add_argument('--local-only', action='store_true')
    args = parser.parse_args()
    OUTPUT.mkdir(parents=True, exist_ok=True)
    run = Path(tempfile.mkdtemp(prefix='replay-', dir=OUTPUT))
    print(run, flush=True)
    base = args.base.resolve() if args.base else run / 'original'
    if not args.base:
        base.mkdir()
        with tempfile.TemporaryDirectory(dir=run) as temp:
            original(Path(temp))
            capture(Path(temp), base, not args.local_only)
    if compare.read(base/'source.json')['original'] != REVISION:
        raise ValueError('旧版提交与本次基线不符')
    if args.base:
        previous = compare.read(base/'source.json')['inputs']
        cases = manifest(ROOT, ['tests/skill_architecture/skills/**/*', 'tests/skill_architecture/fixtures/*'])
        if cases != {k: v for k, v in previous.items() if k.startswith('tests/skill_architecture/')}:
            raise ValueError('基线未使用当前全部用例。请不传 --base 重建两版，旧目录会保留。')
        if not args.local_only and not (base/'party').is_dir():
            raise ValueError('该基线只含本地轨迹。请传 --local-only 或不传 --base 重建双端。')
    candidate = run / 'current'
    candidate.mkdir()
    capture(ROOT, candidate, not args.local_only)
    results = compare_runs(base, candidate, not args.local_only)
    (run/'comparison.json').write_text(json.dumps(results, indent=2))
    print(len(results['traces']), '条轨迹', sum(x['frames'] for x in results['traces'].values()), '帧')


if __name__ == '__main__':
    main()
