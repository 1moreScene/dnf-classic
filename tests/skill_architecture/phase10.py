"""用同版 EXE、真实职业表与房间入口复核第十阶段，允许单独重跑任一组。"""
import argparse
import json
import os
from pathlib import Path
import re
import struct
import sys
from tempfile import TemporaryDirectory

from run import OUTPUT, ROOT, SUITE, cargo, execute

OUT = OUTPUT / 'phase10' / 'regression'
CASES = {
    'game': """
        contact_and_field_pulls pvp_damage_and_sub_pull interrupted_or_room_change
        swordman_original_hold swordman_hold_rejected swordman_hold_interrupted
        swordman_hop_attack_timer swordman_repeat_boundaries swordman_wave_spin_timer
        fighter_grappler_storm_group fighter_grappler_storm_finish fighter_grappler_storm_party_apc
        phase8_effect_recipient_and_width fighter_projectiles_party_and_retirement
        phase10_common_entry_preserves_preparation phase10_priest_physical_without_smasher
        phase10_exit_uses_own_profession phase10_dragon_exit_requires_owner fighter_nen_attack_dragon
        fighter_brawler_overstrain_after_use mage_state_roundtrip_and_gap
        skill_documents_for_job_and_preview normalized_power_boundaries
        exorcist_field_target_kinds priest_field_wire oppression_receivers hyunmoo_grab_and_release
        summoner_support_cross_mark summoner_support_duel_mark mechanic_ground_peer
        gunner_mechanic_air_weapons at_mechanic_air_weapons gunner_mechanic_air_missile
        passive_object_tail_layers fighter_nen_spiral_tail_relative_motion
        gunner_launcher_bomb_stinger at_ranger_twin_party priest_awakening_peer_sequence
    """,
    'client': 'monk_room_pull tower_material_info summoner_support_controlled_position',
    'frames': 'noirpera_enhanced_actual_peer_canvas at_mechanic_g0_wide_render',
    'server': 'fighter_brawler_channel_throw summoner_sandor_gold summoner_material_transaction',
}


def original():
    """沿用本地映像加载器的哈希检查，分别记录原指令与隔离分支结果。"""
    for part in ('room', 'swordman', 'objects', 'entry', 'tower'):
        execute(ROOT, OUT, 'original-' + part, [sys.executable, '-B', SUITE / 'phase10' / (part + '.py')])


def recordings():
    """显式选择本机保存的三份双席实录，逐席验证控制端发射和观察端收件。"""
    paths = [OUTPUT / case / 'objects/session.json' for case in (
        'wave-dance/live', 'phase7/result/net-after', 'phase9/network/run2/live/net-after',
    )]
    for path in paths:
        if not path.is_file():
            raise FileNotFoundError(path)
    cmd = [*cargo('test'), '-p', 'dnf-game', '--lib', 'random_shoot_free_recording',
           '--', '--ignored', '--nocapture']
    log = execute(ROOT, OUT, 'recordings', cmd, DNF_RANDOM_SHOOT_SESSIONS=os.pathsep.join(map(str, paths)))
    [results] = [json.loads(line.removeprefix('RANDOM_SHOOT ')) for line in log.splitlines()
                 if line.startswith('RANDOM_SHOOT ')]
    assert [(row['session'], row['seat']) for row in results] == [
        (str(path), seat) for path in paths for seat in (0, 1)]
    print('实录席位', len(results))


def check_frames(directory):
    """桌面固定为 854×480，移动画布单独计数。两个方向与各阶段都必须有实际产物。"""
    counts = {}
    for image in directory.glob('*/*.png'):
        with image.open('rb') as stream:
            header = stream.read(24)
        assert header[:8] == b'\x89PNG\r\n\x1a\n', image
        width, height = struct.unpack('>II', header[16:])
        if image.parent.name == 'enhanced' or image.name.startswith('96-854-'):
            assert (width, height) == (854, 480), image
        else:
            assert width * 3 > height * 4 and image.name.startswith(f'96-{width}-'), image
        counts[width, height] = counts.get((width, height), 0) + 1
    for facing in ('true', 'false'):
        for stage in ('start', 'flight', 'familiar', 'end'):
            assert (directory / 'enhanced' / f'{facing}-{stage}.png').is_file()
    for direction in ('left', 'right'):
        assert any((directory / 'g0').glob(f'96-854-{direction}-*.png'))
        assert any(p.name.endswith(f'-{direction}.json') and not p.name.startswith('96-854-')
                   for p in (directory / 'g0').glob('*.json'))
    print('画布与帧数', counts)


def regression(group):
    """执行真实模块并逐名检查通过记录，防止 Cargo 子串过滤器在用例改名后漏跑。"""
    names = CASES[group].split()
    crate = 'client' if group == 'frames' else group
    target = ['--bin', 'dnf-server'] if crate == 'server' else ['--lib']
    threads = 3 if crate == 'game' else 1
    command = [*cargo('test'), '-p', 'dnf-' + crate, *target, '--', *names, f'--test-threads={threads}']
    with TemporaryDirectory(dir=OUT) as folder:
        frames = Path(folder)
        env = {'DNF_TEST_PYTHON': sys.executable}
        if group == 'frames':
            env.update(DNF_ENHANCED_RENDER_DIR=str(frames / 'enhanced'), DNF_AT_MECHANIC_FRAMES=str(frames / 'g0'))
        log = execute(ROOT, OUT, group, command, **env)
        passed = re.findall(r'^test (\S+) \.\.\. ok$', log, re.M)
        missing = set(names).difference(case.split('::')[-1] for case in passed)
        assert not missing, (group, sorted(missing))
        print(group, '通过', len(passed))
        if group == 'frames':
            check_frames(frames)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    groups = ['original', *CASES]
    parser.add_argument('groups', nargs='*', help=' '.join(groups) + '，另可指定 recordings 回放既有实录')
    selected = parser.parse_args().groups or groups
    OUT.mkdir(parents=True, exist_ok=True)
    for group in selected:
        if group == 'recordings':
            recordings()
        elif group == 'original':
            original()
        elif group in CASES:
            regression(group)
        else:
            parser.error('未知组 ' + group)
