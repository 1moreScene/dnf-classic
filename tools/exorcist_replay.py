"""本机驱魔师、龙斗士两个游戏场景、UDP 重发、武器和原版指令对照。"""
import argparse
from collections import defaultdict
import json
import math
import os
from pathlib import Path
import re
import sys
import tempfile

from priest_common_replay import ROOT, run


def rust(output, package, binary, env):
    """从同工作区构建测试，显式指定测试文件时也检查实际执行了对应的分组。"""
    command = [binary.resolve()] if binary else [
        'cargo', 'test', '--offline', '--locked', '-j2', '-p', package, '--lib',
        '--config', 'profile.test.debug=0',
        '--config', 'profile.test.package.dnf-game.opt-level=0',
        '--config', 'profile.test.package.dnf-client.opt-level=0', '--']
    filters = ['exorcist']
    if package == 'dnf-client':
        filters.append('priest_throw_weapon')
        required = ('priest_throw_weapon', 'exorcist_party_weapon_touch', 'exorcist_physical_touch_and_peer',
                    'exorcist_fields_party_touch', 'exorcist_fields_party_children', 'exorcist_magic_party_touch',
                    'exorcist_fighting_aura_udp', 'exorcist_home_run_player_contact', 'exorcist_home_run_duel',
                    'exorcist_mastery_duel', 'exorcist_party_throw_exchange', 'exorcist_baekho_udp',
                    'exorcist_baekho_udp_retirement',
                    'exorcist_cutting_ring', 'exorcist_cutting_touch_release')
    else:
        required = ('exorcist_home_run_cross_seat', 'exorcist_field_party_aura',
                    'exorcist_field_hyunmoo_monster', 'exorcist_mastery_two_seats',
                    'exorcist_magic_party_kill', 'charge_room_cleanup', 'force_finisher_charged_quake',
                    'exorcist_simultaneous_baekho', 'exorcist_baekho_live_team',
                    'exorcist_baekho_body_retirement', 'exorcist_baekho_live_dispatch',
                    'exorcist_baekho_flight_schedule', 'exorcist_baekho_late_removal',
                    'exorcist_baekho_controller_lookup', 'exorcist_baekho_in_flight_exit',
                    'exorcist_baekho_collected_order', 'exorcist_throw_switch',
                    'exorcist_magic_command_charge', 'exorcist_magic_hotbar', 'repeated_jump_exit', 'command_hold_and_hit_pause', 'weapon_costs_equipment_and_pvp')
    result = run(output, package, [*command, '--test-threads=1', *filters], env=env)
    passed = re.findall(r'^test (\S+) \.\.\. ok$', result, re.M)
    missing = set(required).difference(test.split('::')[-1] for test in passed)
    if missing:
        raise RuntimeError(f'缺少回放 {sorted(missing)}')
    return len(passed)


def timing(output):
    """核对各画布每张图的实测记录，统计本机渲染微秒数，不把离屏耗时换算成手机帧率。"""
    rows = defaultdict(list)
    pictures = {p.name for p in output.glob('*.png')}
    for row in (output / 'render-us.tsv').read_text().splitlines():
        width, kind, phase, full, retained = row.split('\t')
        pictures.remove(f'{width}-{kind}-{phase}.png')
        rows[width].append((int(full), int(retained)))
    if pictures or set(rows) != {'854', '1067'}:
        raise ValueError(f'画布或渲染记录不完整 {sorted(pictures)}')
    result = {}
    for width, values in rows.items():
        table = result[width] = {'frames': len(values)}
        for i, label in enumerate(('full_us', 'retained_us')):
            ordered = sorted(pair[i] for pair in values)
            table[label] = {f'p{p}': ordered[math.ceil(len(ordered) * p / 100) - 1] for p in (50, 95)}
    return result


def main():
    """同一批离屏样本交技能、符咒、子物件和觉醒校验，各组原指令用本地 PE 执行。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--game-binary', type=Path)
    parser.add_argument('--client-binary', type=Path)
    parser.add_argument('--output', type=Path)
    args = parser.parse_args()
    root = ROOT / 'artifacts'
    root.mkdir(exist_ok=True)
    output = args.output.resolve() if args.output else Path(tempfile.mkdtemp(prefix='exorcist-', dir=root))
    output.mkdir(exist_ok=True, parents=True)
    if any(output.iterdir()):
        parser.error(f'请指定新的空目录 {output}')
    env = dict(os.environ, PYTHONPATH=os.pathsep.join(map(str, [ROOT / 'tools', ROOT / 'tests'])),
               RUST_MIN_STACK=str(16 << 20), DNF_EXORCIST_FRAMES=str(output),
               DNF_EXORCIST_PHYSICAL=str(output), DNF_EXORCIST_WEAPONS=str(output))
    summary = {package: rust(output, package, binary, env) for package, binary in (
        ('dnf-game', args.game_binary), ('dnf-client', args.client_binary))}
    tests = run(output, 'python', [sys.executable, '-B', '-m', 'unittest', '-v', 'test_exorcist',
                'test_exorcist_mastery', 'test_exorcist_magic', 'test_exorcist_projectile', 'test_exorcist_field',
                'test_status_original_priest_field'], env=env)
    summary['python'] = int(re.search(r'Ran (\d+) tests', tests).group(1))
    run(output, 'magic', [sys.executable, '-B', 'tests/test_exorcist_magic.py', '--frames', output], env=env)
    run(output, 'resources', [sys.executable, '-B', 'tools/exorcist_resources.py', '--check'], env=env)
    summary['render'] = timing(output)
    report = json.dumps(summary, ensure_ascii=False, indent=2)
    (output / 'summary.json').write_text(report + '\n')
    print(output)
    print(report)


if __name__ == '__main__':
    main()
