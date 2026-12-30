"""复测圣职者的跨席交付、附加顺序和魔法记忆入场，逐项核对测试名，避免过滤后漏跑。"""
import argparse
import os
from pathlib import Path
import re
import sys
import tempfile

from priest_common_replay import ROOT, run

GAME = (
    'priest_fountain_raw_hp_requests', 'priest_fountain_poison_in_flight',
    'priest_fountain_peer_clock', 'priest_fountain_late_angel',
    'edge_cut_confirmation_and_cancel', 'edge_long_frame',
    'edge_throw_gear_precedes_packet', 'edge_throw_mixed_equipment',
    'exorcist_baekho_cross_fire', 'exorcist_baekho_third_seat',
    'exorcist_baekho_live_count', 'exorcist_baekho_live_team',
    'exorcist_simultaneous_baekho', 'exorcist_baekho_body_retirement',
    'technical_hold_order', 'technical_reenter', 'edge_monk_order',
)
CLIENT = (
    'edge_burn_party', 'edge_equipment_after_standing', 'edge_equipment_identity_collision',
    'exorcist_baekho_udp', 'exorcist_baekho_udp_retirement',
    'technical_party_entry', 'technical_pvp_entry', 'edge_monk_town',
    'elementalist_memory_entry',
)
NATIVE = (
    'test_priest_protection.PriestProtection.test_fountain_lock',
    'test_priest_protection.PriestProtection.test_fountain_angel_clock',
    'test_exorcist_projectile.Projectile.test_cut_release',
    'test_exorcist_projectile.Projectile.test_throw_exit',
    'test_exorcist_projectile.Projectile.test_creation_dispatch',
    'test_exorcist_field.ExorcistField.test_baekho_next_by_age',
    'test_exorcist_field.ExorcistField.test_baekho_delivery',
    'test_monk_order.MonkOrder.test_rat_hold_order',
    'test_monk_order.MonkOrder.test_town_projection',
    'test_monk_order.MonkOrder.test_memory_projection',
)


def rust(folder, package, binary, names, env):
    """同一进程中的客户端测试串行使用画布，失败、缺项或忽略均不能通过。"""
    command = [binary.resolve()] if binary else [
        'cargo', 'test', '--offline', '--locked', '-j2', '-p', package, '--lib',
        '--config', 'profile.test.debug=0',
        '--config', 'profile.test.package.dnf-game.opt-level=0',
        '--config', 'profile.test.package.dnf-client.opt-level=0', '--']
    output = run(folder, package, [*command, '--test-threads=1', *names], env=env)
    passed = re.findall(r'^test (\S+) \.\.\. ok$', output, re.M)
    missing = set(names).difference(test.split('::')[-1] for test in passed)
    if missing:
        raise RuntimeError(f'{package} 缺少通过记录 {sorted(missing)}')


def main():
    """原指令与项目执行使用同一组本地资源。汇总仅计入要求的具名用例。"""
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('game', 'client'):
        parser.add_argument(f'--{name}-binary', type=Path)
    args = parser.parse_args()
    (ROOT / 'artifacts').mkdir(exist_ok=True)
    folder = Path(tempfile.mkdtemp(prefix='priest-regression-', dir=ROOT / 'artifacts'))
    print(folder, flush=True)
    env = dict(os.environ, PYTHONPATH=os.pathsep.join(map(str, (ROOT / 'tools', ROOT / 'tests'))),
               RUST_MIN_STACK=str(32 << 20))
    output = run(folder, 'native', [sys.executable, '-B', '-m', 'unittest', '-v', *NATIVE], env=env)
    if f'Ran {len(NATIVE)} tests' not in output or not output.rstrip().endswith('OK'):
        raise RuntimeError(f'原版指令用例未全部执行，请检查 {folder}')
    rust(folder, 'dnf-game', args.game_binary, GAME, env)
    rust(folder, 'dnf-client', args.client_binary, CLIENT, env)
    print(f'已通过原版指令 {len(NATIVE)} 项，游戏 {len(GAME)} 项，客户端 {len(CLIENT)} 项。')


if __name__ == '__main__':
    main()
