"""核实第六阶段本机封存的旧、新程序和输入。只读，不覆盖历史失败或触发重建。"""
import argparse
import hashlib
from pathlib import Path
import re
import subprocess

from run import ROOT, OUTPUT, REVISION, compare, digest, manifest

# 以下为第六阶段构建时保存的相对位置。后续重排职业和测试目录不改变历史注入点。
JOBS = 'crates/game/src/jobs/'
GRAPPLER = JOBS + 'fighter/throw/tests/grappler_tests'
ROBOT_ENTRY = JOBS + 'at_gunner/at_mechanic/tests.rs'
ROBOT_TEST = 'tests/skill_architecture/phase6/robot_limit_test.rs'
ROBOT_REGISTER = '\n#[cfg(test)]\ninclude!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../' + ROBOT_TEST + '"));\n'
REGISTRATION = {
    JOBS + 'mod.rs': '\n#[cfg(test)]\n#[path = "../../../../tests/skill_architecture/jobs/mod.rs"]\nmod phase6_jobs;\n',
    GRAPPLER + '.rs': 'mod spike_clock_test;\nmod throw_target_test;\n',
}
PRODUCTION = ['crates/**/*.rs', 'crates/**/Cargo.toml']
SUITE = ['tests/skill_architecture/skills/**/*', 'tests/skill_architecture/fixtures/*',
         'tests/skill_architecture/drivers/*.py']


def passed(path):
    """按 Rust 全名提取已通过单项。忽略、过滤与失败均不计入。"""
    return set(re.findall(r'^test (\S+) \.\.\. ok$', path.read_text(), re.M))


def overlay(directory, snapshot, base, candidate):
    """回到冻结版，排除两个纯测试文件和两个精确注册片段后核对整棵源码。"""
    source = directory / 'overlay'
    before = compare.read(directory / 'old-final/game.json')
    assert before['sources'] == manifest(source, PRODUCTION)
    assert before['digest'] == digest(directory / 'old-final/game-tests')
    inputs = before['independent']
    assert inputs == candidate['independent']
    # overlay/tests 是指向开发目录的链接。独立测试用当时封存的 tests 目录，
    # overlay/crates 内另加的两个实际文件仍须逐字匹配。
    independent = ['tests/skill_architecture/jobs/**/*.rs']
    extensions = [GRAPPLER + '/*_test.rs']
    assert inputs['tests'] == manifest(snapshot, independent + extensions)
    assert inputs['tests'] == {**manifest(snapshot, independent), **manifest(source, extensions)}
    assert inputs['registration'] == manifest(snapshot, REGISTRATION)
    expected = {path: hashlib.sha256(text.encode()).hexdigest() for path, text in REGISTRATION.items()}
    assert inputs['injected_sha256'] == expected
    restored = before['sources'].copy()
    for path, text in REGISTRATION.items():
        body = (source / path).read_text()
        assert body.count(text) == 1
        restored[path] = hashlib.sha256(body.replace(text, '').encode()).hexdigest()
    for path in inputs['tests']:
        if path.startswith('crates/'):
            assert restored.pop(path) == inputs['tests'][path]
    assert restored == base['sources']
    old = passed(directory / 'old-final/game.log')
    new = passed(directory / 'b6f/game.log')
    assert old == set(before['passed']) and old <= new
    assert len(old) == sum((snapshot / p).read_text().count('#[test]') for p in inputs['tests'])
    print('独立测试', len(old), '文件', len(inputs['tests']), '登记', len(REGISTRATION))
    pull = compare.read(directory / 'old-pull.json')
    test = pull['test']
    assert test == JOBS + 'at_gunner/at_launcher/tests.rs'
    assert pull['sources'] == {**base['sources'], test: candidate['sources'][test]}
    assert pull['sources'] == manifest(directory / 'old-pull', PRODUCTION)
    assert passed(directory / 'old-pull.log') == {'jobs::at_gunner::at_launcher::tests::pvp_damage_and_sub_pull'} <= new
    print('女枪炮师原测试扩展', test, pull['sources'][test])


def robots(directory, snapshot, base, current):
    """独立的机械师计数探针在两版都只接入现有测试模块，核查每个职业和编号的输出。"""
    root = directory / 'robot-limit'
    records = []
    for tag, original in [('before', base), ('after', current)]:
        path = root / tag
        data = compare.read(path / 'result.json')
        entry = ROBOT_ENTRY
        assert data['sources'] == original['sources']
        assert data['inputs'] == manifest(snapshot, [ROBOT_TEST])
        assert data['registration'] == hashlib.sha256(ROBOT_REGISTER.encode()).hexdigest()
        assert data['program'] == digest(path / 'game-tests')
        assert manifest(path / 'source', PRODUCTION) == {**original['sources'], entry: data['injected']}
        injected = (path / 'source' / entry).read_text()
        assert injected.endswith(ROBOT_REGISTER)
        assert hashlib.sha256(injected.removesuffix(ROBOT_REGISTER).encode()).hexdigest() == original['sources'][entry]
        log = (path / 'robot.log').read_text()
        assert '1 passed; 0 failed' in log
        assert data['events'] == re.findall(r'(?:设置|拒绝) \d+/\d+/\d+[^\n]*', log)
        for job in [2, 5]:
            for skill in [27, 28, 29, 63]:
                assert log.count(f'设置 {job}/{skill}/29 ') == log.count(f'拒绝 {job}/{skill}/30') == 1
        records.append(data)
    assert records[0]['program'] != records[1]['program']
    assert records[0]['events'] == records[1]['events']
    print('机器人设置上限', len(records[0]['events']), '条')


def check(directory, snapshot=None):
    """对照原提交、程序、全目标、正式运行资源与固定套件，重新执行逐条对照。"""
    # 第七阶段开工副本同时保存第六阶段结束时的 crates 和测试，二者均需匹配摘要。
    snapshot = (snapshot or directory.parent / 'phase7/entry/original').resolve()
    for name in ('crates', 'tests'):
        assert (snapshot / name).resolve().is_relative_to(snapshot) and (snapshot / name).is_dir(), snapshot / name
    base = compare.read(directory / 'entry/baseline.json')
    assert base['head'] == REVISION
    assert base['rustc'] == subprocess.check_output(['rustc', '-Vv'], cwd=ROOT, text=True)
    assert base['sources'] == manifest(directory / 'original', PRODUCTION)
    for key in ['executables', 'records', 'inputs']:
        for path, sha in base[key].items():
            if key == 'inputs' and path.startswith('tests/'):
                # 旧驱动和旧套件在提交内，扩展后的统一输入另由两版测试程序记录。
                data = subprocess.check_output(['git', 'show', REVISION + ':' + path], cwd=ROOT)
                assert hashlib.sha256(data).hexdigest() == sha, path
            else:
                assert digest(ROOT / path) == sha, path
    current = compare.read(directory / 'b6f/check.json')
    formal = compare.read(directory / 'final-bin/identity.json')
    assert current['sources'] == manifest(snapshot, PRODUCTION)
    assert current['suite'] == manifest(snapshot, SUITE)
    print('封存来源', snapshot, '源码', len(current['sources']), '套件', len(current['suite']))
    assert all(formal[k] == v for k, v in current.items())
    assert all(base['inputs'][k] == v for k, v in formal['resources'].items())
    for name, sha in formal['executables'].items():
        assert digest(directory / 'final-bin' / name) == sha
        print(name, sha)
    for crate in ('game', 'client'):
        for tag in ('old-full', 'b6f'):
            path = directory / tag
            record = compare.read(path / (crate + '.json'))
            assert record['suite'] == current['suite']
            if tag == 'old-full':
                assert record['sources'] == base['sources']
            else:
                assert all(record[k] == v for k, v in current.items())
            assert record['digest'] == digest(path / (crate + '-tests'))
            print(tag, crate, record['digest'])
    overlay(directory, snapshot, base, current)
    robots(directory, snapshot, base, current)
    old, new = (directory / tag / 'traces' for tag in ('old-full', 'b6f'))
    records = compare.frames(old, new)
    images = compare.screenshots(old, new, records)
    review = compare.read(directory / 'b6f/review.json')
    assert records == review['traces'] and images == review['png']
    print('轨迹', len(records), '宽屏留图', len(images))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path, nargs='?', default=OUTPUT / 'phase6')
    parser.add_argument('--snapshot', type=Path, help='第六阶段结束时的冻结源码和测试，默认使用第七阶段开工副本')
    args = parser.parse_args()
    check(args.directory, args.snapshot)
