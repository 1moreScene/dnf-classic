"""自动复验本地 Citris-60 圣职者的共享技能、组队 UDP 回环及宽屏帧。"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
GAME = ('priest_common_', 'priest_blessing_', 'priest_area_', 'priest_physical_',
        'jobs::priest::physical::tests::', 'weapon_sub_type_transitions',
        'priest_field_weapons_and_spacing', 'field_shortcuts_and_peer_actions')
CLIENT = ('priest_common_party_touch', 'priest_common_fountain_party_touch',
          'priest_common_touch_directions', 'priest_area_party_touch',
          'priest_blessing_render',
          'priest_physical_touch_and_render', 'priest_physical_touch_and_render_smasher',
          'at_spitfire_support_party',
          'gunner_spitfire_support_party')


def run(root, name, command, **kwargs):
    """记录实际输出与失败位置，复用已完成的编译产物时同样核对执行的测试名。"""
    log = root / f'{name}.log'
    print(' '.join(map(str, command)), flush=True)
    with log.open('w') as stream:
        result = subprocess.run(command, cwd=ROOT, stdout=stream, stderr=subprocess.STDOUT,
                                **kwargs)
    output = log.read_text(errors='replace')
    if result.returncode:
        raise RuntimeError(f'{log}\n{output[-3500:]}')
    return output


def native(root):
    """仅从本机脚本和映像读取证据，不下载其他游戏包。"""
    paths = os.pathsep.join(map(str, (ROOT / 'tools', ROOT / 'tests')))
    tests = ('test_priest_common', 'test_priest_fountain_release.PriestFountain.test_native_release_cost',
             'test_priest_fountain', 'test_priest_physical', 'test_priest_area',
             'test_priest_blessing', 'test_status_original_priest_bless',
             'test_status_original_priest_field', 'test_status_audit_gunner_priest',
             'test_priest_protection.PriestProtection.test_priest_check_skill_on',
             'test_at_spitfire_support', 'test_weapon_sub_type.WeaponSubType.test_virtual_dispatch',
             'test_weapon_sub_type.WeaponSubType.test_hit_info')
    result = run(root, 'native', [sys.executable, '-B', '-m', 'unittest', '-v', *tests],
                 env=dict(os.environ, PYTHONPATH=paths))
    return int(re.search(r'Ran (\d+) tests', result).group(1))


def suite(root, package, binary, filters):
    """选择同工作区 Rust 测试或明确提供的测试程序，避免过滤器失配时误报成功。"""
    cmd = [binary.resolve()] if binary else [
        'cargo', 'test', '--locked', '--offline', '-j2',
        '--config', 'profile.test.debug=0',
        '--config', 'profile.test.package.dnf-game.opt-level=0',
        '--config', 'profile.test.package.dnf-client.opt-level=0',
        '-p', package, '--lib', '--']
    result = run(root, package, [*cmd, '--test-threads=1', *filters],
                 env=dict(os.environ, DNF_PRIEST_COMMON_FRAMES=str(root),
                          DNF_PRIEST_AREA_FRAMES=str(root)))
    passed = re.findall(r'^test ([^ ]+) \.\.\. ok$', result, flags=re.M)
    required = filters if package == 'dnf-client' else (
        'priest_common_conversion_command', 'priest_common_cast_lifecycle',
        'priest_common_weapon_gate', 'priest_common_heal_commit',
        'priest_common_fountain_use', 'priest_common_fountain_interrupted',
        'priest_common_fountain_limit', 'priest_common_fountain_switches',
        'priest_common_fountain_remote', 'priest_common_fountain_pvp',
        'priest_common_fountain_target_lost',
        'priest_common_recipient_departure', 'priest_field_weapons_and_spacing',
        'field_shortcuts_and_peer_actions',
        'priest_common_weapons_and_personal_cast', 'priest_common_conversion',
        'priest_common_personal_distance_and_timeout', 'priest_common_cure_multi_target',
        'priest_area_release_and_peer', 'priest_area_after_will_driver',
        'priest_blessing_restore_owner', 'priest_blessing_restore_notification',
        'priest_blessing_recipient_query',
        'priest_physical_cross_seat_grab', 'antiair_weapon_change_and_armor',
        'quake_landing_and_wave_peer', 'straight_last_hit', 'dash_upper_extended_and_reset')
    missing = set(required) - {test.rsplit('::', 1)[-1] for test in passed}
    if missing:
        raise RuntimeError(f'{package} 没有执行 {sorted(missing)}')
    return passed


def frames(root):
    """按实际 PNG 行宽和阶段核对输出。原始像素与裁剪重绘在 Rust 绘制器中逐帧检查。"""
    result = {}
    for ident, width, weapon in [(7, 854, 0), (53, 1067, 1), (51, 854, 2), (55, 1067, 3),
                                 (52, 854, 4), (7, 1067, 0), (10, 1067, 3),
                                 (21, 854, 0), (21, 1067, 1), (21, 1067, 2),
                                 (21, 854, 3), (21, 854, 4), (21, 1067, 0),
                                 (64, 854, None), (64, 1067, None), (99, 854, None),
                                 (99, 1067, None)]:
        if weapon is None:
            prefix, phases = f'{ident}-{width}', ('prepare', 'release', 'contact', 'end')
        else:
            prefix = f'{ident}-{width}-{weapon}'
            phases = ('begin', 'release') if ident in (52, 10) else ('begin', 'select', 'release')
        hashes = {}
        for phase in phases:
            path = root / f'{prefix}-{phase}.png'
            data = path.read_bytes()
            if (data[:8] != b'\x89PNG\r\n\x1a\n'
                    or struct.unpack('>II', data[16:24]) != (width, 480)):
                raise ValueError(f'画布尺寸错误 {path}')
            hashes[phase] = hashlib.sha256(data).hexdigest()
        if hashes[phases[0]] == hashes['release']:
            raise ValueError(f'准备、出手画面完全相同 {prefix}')
        result[prefix] = hashes
    return result


def main():
    """每次单建会话目录，拒绝用上一轮旧图补足本轮缺失的阶段。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--game-binary', type=Path)
    parser.add_argument('--client-binary', type=Path)
    parser.add_argument('--only', choices=('native', 'game', 'client'))
    options = parser.parse_args()
    base = ROOT / 'artifacts/priest-common'
    base.mkdir(parents=True, exist_ok=True)
    directory = Path(tempfile.mkdtemp(dir=base))
    print(directory, flush=True)
    report = {}
    if options.only in (None, 'native'):
        report['native'] = native(directory)
    if options.only in (None, 'game'):
        report['game'] = suite(directory, 'dnf-game', options.game_binary, GAME)
    if options.only in (None, 'client'):
        report['client'] = suite(directory, 'dnf-client', options.client_binary, CLIENT)
        report['frames'] = frames(directory)
    (directory / 'report.json').write_text(json.dumps(report, ensure_ascii=False, indent=2)+'\n')
    print({name: value if isinstance(value, int) else len(value) for name, value in report.items()})


if __name__ == '__main__':
    main()
