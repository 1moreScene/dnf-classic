"""检查职业目录、条件挂载、独立测试文件以及迁移前后的 Cargo 用例名。"""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[2]
SUITE = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT / 'tools'))
import skill_sources as rust

# 顶层只放职业调度与跨转职共享状态。分支下允许共通能力、技能及各自的子件。
BRANCHES = {
    'swordman': 'common weapon_master soul_bender berserker asura',
    'fighter': 'common nen_master striker brawler grappler',
    'gunner': 'common ranger launcher mechanic spitfire',
    'mage': 'common elementalist summoner battle_mage witch',
    'priest': 'common crusader monk exorcist',
    'at_gunner': 'common ranger launcher mechanic spitfire',
}
SHARED = {
    'swordman': 'attack.rs buff.rs defense.rs runtime.rs state.rs techniques',
    'fighter': 'objects.rs',
    'gunner': 'resources.rs shortcut.rs',
    'mage': 'objects.rs',
}
# 转职目录只直接持有模块入口及多个技能共同使用的处理。
BRANCH_SHARED = {
    ('gunner', 'mechanic'): {'commands.rs'},
    ('priest', 'crusader'): {'visual.rs'},
    ('priest', 'exorcist'): {'fields.rs', 'peer.rs'},
    ('priest', 'monk'): {'input.rs', 'motion.rs', 'objects.rs'},
}
CASE = re.compile(r'#\s*\[\s*(?:\w+::)*test\s*(?:\([^]]*\))?\s*\]')
ITEM = re.compile(r'\b(?:fn|impl|struct|enum|trait|type|static|const|macro_rules!)\s+\w|\bmod\s+\w+\s*\{')
INDEX = re.compile(r'(?:\s*mod\s+\w+\s*;)+\s*')


def layout():
    """只审查真实文件。跨职业入口和共用测试可以留在其最近的共同父模块。"""
    directory = ROOT / 'crates/game/src/jobs'
    result = {}
    for job, branches in BRANCHES.items():
        allowed = set(branches.split()) | set(SHARED.get(job, '').split()) | {'mod.rs', 'callbacks.rs'}
        files = [p.relative_to(directory / job) for p in (directory / job).rglob('*.rs')
                 if not p.name.endswith('_test.rs')]
        assert files and Path('mod.rs') in files, job
        for path in files:
            branch = path.parts[0]
            assert branch in allowed, f'技能未归入转职或职业共通目录 {job}/{path}'
            if branch in branches.split() and len(path.parts) == 2 and path.name != 'mod.rs':
                assert path.name in BRANCH_SHARED.get((job, branch), ()), f'技能缺少独立目录 {job}/{path}'
        result[job] = len(files)
    return result


def integrations():
    """以工作区各包的 Cargo 清单为准，保留原有独立测试目标名。"""
    paths = set()
    for manifest in ROOT.glob('crates/*/Cargo.toml'):
        package = manifest.parent
        config = tomllib.loads(manifest.read_text())
        for item in config.get('test', []):
            path = package / item.get('path', 'tests/' + item['name'] + '.rs')
            assert path.is_file() and path not in paths, path
            paths.add(path)
        if config['package'].get('autotests', True):
            paths.update((package / 'tests').glob('*.rs'))
    return paths


def verify_sources():
    """沿 mod、path 和 include! 检查各平台候选。隔离注入用例无需挂入常规 Cargo 目标。"""
    units = rust.sources(ROOT, examples=True)
    standalone = integrations()
    tree = set(ROOT.glob('crates/*/src/**/*.rs')) | set(ROOT.glob('crates/*/tests/**/*.rs'))
    missing = tree - set(units) - standalone
    assert not missing, sorted(str(p.relative_to(ROOT)) for p in missing)
    stats = Counter()
    for path in sorted(set(units) | standalone | set(SUITE.rglob('*.rs'))):
        unit = units.get(path)
        code = unit.code if unit else rust.mask(path.read_text())
        name = path.relative_to(ROOT)
        n = len(CASE.findall(code))
        if path.name.endswith('_test.rs'):
            assert not unit or unit.targets == rust.TEST, f'测试进入非测试构建 {name}'
            if path.is_relative_to(ROOT / 'crates/game/src') and name.as_posix() != 'crates/game/src/archive_test.rs':
                assert not (re.search(r'\bArchive::open\s*\(', code) and 'dnf-client/Script.pvf' in path.read_text()), name
            stats['测试文件'] += 1
            stats['显式用例'] += n
            if not unit and path not in standalone:
                # 第六、七阶段探针仅注入指定版本的临时副本，不能把新丢失的普通用例归到这里。
                assert path.relative_to(SUITE).parts[0] in {
                    'phase6', 'phase6_followup', 'phase7', 'phase7_origin'}, name
                stats['隔离注入文件'] += 1
            continue
        assert not n, f'业务文件中含测试 {name}'
        if not unit or unit.targets == rust.TEST:
            assert path.name == 'mod.rs' and INDEX.fullmatch(code), f'测试实现须放在 *_test.rs 中 {name}'
            stats['纯登记索引'] += 1
            continue
        for role, line, block in unit.parts():
            if role == '测试':
                assert not ITEM.search(block), f'内嵌测试定义 {name} 第 {line} 行'
        stats['生产或工具文件'] += 1
    return stats


def record(folder):
    """用 Cargo 实际输出定位测试程序，在新目录记录每个目标的完整测试列表。"""
    folder.mkdir(parents=True)
    command = ['cargo', 'test', '--locked', '--offline', '--workspace', '--tests',
               '--no-run', '--message-format=json-render-diagnostics']
    env = dict(os.environ)
    env.setdefault('RUST_MIN_STACK', '33554432')
    result = subprocess.run(command, cwd=ROOT, env=env, stdout=subprocess.PIPE, text=True, check=True)
    programs = {}
    for line in result.stdout.splitlines():
        msg = json.loads(line)
        if msg['reason'] != 'compiler-artifact' or not msg.get('executable') or not msg['profile']['test']:
            continue
        target = msg['target']
        key = target['name'] + '_' + target['kind'][0]
        assert key not in programs, key
        programs[key] = str(Path(target['src_path']).relative_to(ROOT))
        listing = subprocess.check_output([msg['executable'], '--list'], cwd=ROOT, env=env, text=True)
        (folder / (key + '.txt')).write_text(listing)
    (folder / 'programs.json').write_text(json.dumps(programs, indent=2, sort_keys=True))
    print('已保存用例', sum(map(len, catalog(folder).values())))


def catalog(folder):
    """读取 cargo test --no-run 每个测试程序的 --list 输出，逐个核对摘要数量。"""
    items = {}
    for name in json.loads((folder / 'programs.json').read_text()):
        text = (folder / (name + '.txt')).read_text()
        tests = re.findall(r'^(.+): test$', text, re.M)
        count = re.search(r'^(\d+) tests?, \d+ benchmarks?$', text, re.M)
        assert count and int(count[1]) == len(tests) == len(set(tests)), name
        items[name] = set(tests)
    assert items, folder
    return items


def compare(before, after):
    """逐目标比较模块全名，任一旧名丢失都会失败。"""
    old, new = catalog(before), catalog(after)
    assert old.keys() <= new.keys(), old.keys() - new.keys()
    for key in old:
        assert old[key] <= new[key], (key, sorted(old[key] - new[key]))
    print('原有目标', len(old), '原有用例', sum(map(len, old.values())), '本轮用例', sum(map(len, new.values())))
    for key in sorted(new):
        for case in sorted(new[key] - old.get(key, set())):
            print('新增', key, case)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--lists', type=Path, nargs=2, metavar=('BEFORE', 'AFTER'))
    mode.add_argument('--record', type=Path, metavar='NEW_DIRECTORY')
    options = parser.parse_args()
    if options.record:
        record(options.record)
    else:
        print('职业实现文件', layout())
        print('挂载与分类', dict(verify_sources()))
        if options.lists:
            compare(*options.lists)
