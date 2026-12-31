"""分组复核第十一阶段。默认只核对本地原版映像，Rust 回放、全工作区和双席实测按需选择。"""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import sys
import tempfile
from unittest.mock import patch

import phase10
import run
from run import OUTPUT, ROOT, SUITE, cargo, digest, execute

OUT = OUTPUT / 'phase11' / 'regression'
BASELINE = '532c412942da1f77cf40a6077e1c0d7caa981328'
FILES = ('crates', 'Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', 'config')
LINKS = ('target', 'dnf-client', 'tests', 'tools', 'docs', 'raw-exe')
# 按实际测试函数名核对，避免改名、漏登记模块或意外跳过后仍报告整组通过。
REQUIRED = """
    phase11_attribute_keys phase11_profession_owns_one_body phase11_counter_equipment phase11_broken_weapon_and_set phase11_mastery_mp
    phase11_swordman_native_state phase11_king_wave_factory_and_refresh
    phase11_borrowed_skill_effect phase11_stationary_direction_and_secondary
    phase11_absent_object_effects_and_dual_hits
    pvp_area_participation pvp_area_receiver fighter_brawler_provocation_targets
    gunner_ranger_awakening_columns gunner_launcher_satellite_rejected_preparation_keeps_cursor
    crusader_judgement_rejected_release_keeps_channel casting_profession_installation
    casting_fighter_rejected_charge_keeps_pause casting_swordman_rejected_preparation_keeps_mark
    casting_ammo_rejected_target_keeps_selection
""".split()


def original():
    """先执行第十阶段的五项映像核对，再按领域单独保存本阶段的原指令日志。"""
    phase10.original()
    for part in ('scene', 'casting', 'equipment_mp', 'peer'):
        execute(ROOT, OUT, 'original-' + part, [sys.executable, '-B', SUITE / 'phase11' / (part + '.py')])


def magic():
    """核对职业号、技能原名、声明前的文档注释及直接填写数字的技能入口。"""
    execute(ROOT, OUT, 'magic', [sys.executable, '-B', SUITE / 'phase11/magic.py'])


def replay():
    """复用封存的第十阶段轨迹，或从同一提交重建。比较前核实工具链、原件和全部输入。"""
    base = OUT.parent / 'before'
    if not base.exists():
        with tempfile.TemporaryDirectory(dir=OUT) as temp, patch.object(run, 'REVISION', BASELINE):
            root = Path(temp)
            run.archive_sources(root, BASELINE, FILES, LINKS)
            snapshot = Path(tempfile.mkdtemp(dir=OUT))
            run.capture(root, snapshot, False)
            snapshot.rename(base)
    assert run.compare.read(base / 'source.json')['original'] == BASELINE
    dest = Path(tempfile.mkdtemp(prefix='replay-', dir=OUT))
    print('回放目录', dest, flush=True)
    run.capture(ROOT, dest, False)
    result = run.compare_runs(base, dest, False)
    (dest / 'comparison.json').write_text(json.dumps(result, indent=2))
    print(len(result['traces']), '条轨迹', sum(t['frames'] for t in result['traces'].values()), '帧')


def frames():
    """复用第十阶段的离屏渲染、方向与阶段检查，以及桌面和移动端宽屏尺寸核对。"""
    phase10.regression('frames')


def workspace():
    """全工作区跑完后逐名核对关键测试，保留每个包和文档测试的原始输出。"""
    command = [*cargo('test'), '--workspace', '--no-fail-fast', '--', '--test-threads=5']
    log = execute(ROOT, OUT, 'workspace', command, DNF_TEST_PYTHON=sys.executable)
    passed = re.findall(r'^test (\S+) \.\.\. ok$', log, re.M)
    missing = set(REQUIRED).difference(name.rsplit('::', 1)[-1] for name in passed)
    if missing:
        raise AssertionError('缺少通过记录 ' + ', '.join(sorted(missing)))
    print('已核对关键测试', len(REQUIRED))


def party():
    """从本次构建复制两端程序，每次独立保存副本、哈希、双席输入、截图和报文。"""
    dest = Path(tempfile.mkdtemp(prefix='party-', dir=OUT))
    print('双席目录', dest, flush=True)
    target = (ROOT / os.environ.get('CARGO_TARGET_DIR', 'target')).resolve()
    command = [*cargo('build'), '-p', 'dnf-client', '-p', 'dnf-server', '--bins']
    execute(ROOT, dest, 'build', command, CARGO_TARGET_DIR=str(target))
    env, hashes = {}, {}
    for name in ('server', 'client'):
        binary = dest / ('dnf-' + name + ('.exe' if os.name == 'nt' else ''))
        shutil.copy2(target / 'debug' / binary.name, binary)
        env['DNF_TEST_' + name.upper()] = str(binary)
        hashes[binary.name] = digest(binary)
    (dest / 'binaries.json').write_text(json.dumps(hashes, indent=2))
    execute(ROOT, dest, 'party', [sys.executable, '-B', SUITE / 'drivers/party.py', dest / 'party'], **env)
    cases = json.loads((SUITE / 'fixtures/party.json').read_text())
    if not cases or any(not (dest / 'party' / case / 'session.json').is_file() for case in cases):
        raise AssertionError(f'双席实录不完整 {dest}')
    print('双席用例', len(cases))


def main():
    """先核对全部组名，将复用脚本的产物重定向到本阶段，保留此前的回归证据。"""
    groups = dict(original=original, magic=magic, replay=replay, frames=frames, recordings=phase10.recordings, workspace=workspace, party=party)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('groups', nargs='*', help='可组合执行 ' + ' '.join(groups))
    selected = parser.parse_args().groups or ['original']
    for name in selected:
        if name not in groups:
            parser.error('未知组 ' + name)
    OUT.mkdir(parents=True, exist_ok=True)
    with patch.object(phase10, 'OUT', OUT):
        for name in selected:
            groups[name]()
            print(name, '通过', flush=True)


if __name__ == '__main__':
    main()
