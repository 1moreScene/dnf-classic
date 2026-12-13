"""验证已实现的公共角色机制；不把函数级比较报告为完整动作或原客户端验收。"""
from __future__ import annotations
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def main():
    """构建隔离目标并运行 Python 来源、边界及原机器码比较，保留每个阶段的完整日志。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--target-dir', default='target/town-review')
    args = parser.parse_args()
    target = (ROOT / args.target_dir).resolve()
    output = ROOT / 'artifacts/character-actions/verification'
    output.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    suffix = '.exe' if os.name == 'nt' else ''
    env['PVF_TOOL'] = str(target / 'debug' / ('pvf-tool' + suffix))
    env['GAME_PHYSICS_PROBE'] = str(target / 'debug/examples' / ('physics_probe' + suffix))
    env['GAME_COMMAND_PROBE'] = str(target / 'debug/examples' / ('command_probe' + suffix))
    env['PEER_PROBE'] = str(target / 'debug/examples' / ('peer_probe' + suffix))
    env['GAME_WORLD_PROBE'] = str(target / 'debug/examples' / ('world_probe' + suffix))
    env['GAME_ANIMATION_PROBE'] = str(target / 'debug/examples' / ('animation_probe' + suffix))
    env['GAME_ANIMATION_OPERATIONS_PROBE'] = str(target / 'debug/examples' / ('animation_operations_probe' + suffix))
    env['GAME_COLLISION_PROBE'] = str(target / 'debug/examples' / ('collision_probe' + suffix))
    env['GAME_MOVEMENT_PROBE'] = str(target / 'debug/examples' / ('movement_probe' + suffix))
    env['GAME_NUMERIC_PROBE'] = str(target / 'debug/examples' / ('numeric_probe' + suffix))
    env['GAME_SKILL_PROBE'] = str(target / 'debug/examples' / ('skill_probe' + suffix))
    env['GAME_ACTION_CONTROL_PROBE'] = str(target / 'debug/examples' / ('action_control_probe' + suffix))
    env['GAME_VIRTUAL_CHARACTER_PROBE'] = str(target / 'debug/examples' / ('virtual_character_probe' + suffix))
    env['GAME_ACTION_LIFECYCLE_PROBE'] = str(target / 'debug/examples' / ('action_lifecycle_probe' + suffix))
    env['GAME_JOB_PROBE'] = str(target / 'debug/examples' / ('job_probe' + suffix))
    env['GAME_RANDOM_PROBE'] = str(target / 'debug/examples' / ('random_probe' + suffix))
    env['GAME_ATTACK_INFO_PROBE'] = str(target / 'debug/examples' / ('attack_info_probe' + suffix))
    env['GAME_CRITICAL_PROBE'] = str(target / 'debug/examples' / ('critical_probe' + suffix))
    env['GAME_DEFENSE_PROBE'] = str(target / 'debug/examples' / ('defense_probe' + suffix))
    env['GAME_OFFENSE_PROBE'] = str(target / 'debug/examples' / ('offense_probe' + suffix))
    env['GAME_INDEPENDENT_PROBE'] = str(target / 'debug/examples' / ('independent_probe' + suffix))
    env['GAME_DAMAGE_PROBE'] = str(target / 'debug/examples' / ('damage_probe' + suffix))
    env['GAME_DAMAGE_RULES_PROBE'] = str(target / 'debug/examples' / ('damage_rules_probe' + suffix))
    env['GAME_BINDING_INPUT_PROBE'] = str(target / 'debug/examples' / ('binding_input_probe' + suffix))
    env['GAME_HIT_HISTORY_PROBE'] = str(target / 'debug/examples' / ('hit_history_probe' + suffix))
    env['GAME_HIT_ATTEMPT_PROBE'] = str(target / 'debug/examples' / ('hit_attempt_probe' + suffix))
    env['GAME_HIT_DIRECTION_PROBE'] = str(target / 'debug/examples' / ('hit_direction_probe' + suffix))
    env['GAME_HIT_DISPATCH_PROBE'] = str(target / 'debug/examples' / ('hit_dispatch_probe' + suffix))
    env['GAME_DAMAGE_MOTION_PROBE'] = str(target / 'debug/examples' / ('damage_motion_probe' + suffix))
    env['GAME_STUCK_DEFENSE_PROBE'] = str(target / 'debug/examples' / ('stuck_defense_probe' + suffix))
    env['GAME_RELATION_PROBE'] = str(target / 'debug/examples' / ('relation_probe' + suffix))
    env['GAME_MP_PROBE'] = str(target / 'debug/examples' / ('mp_probe' + suffix))
    env['GAME_HP_PROBE'] = str(target / 'debug/examples' / ('hp_probe' + suffix))
    env['GAME_SKILL_USE_PROBE'] = str(target / 'debug/examples' / ('skill_use_probe' + suffix))
    env['GAME_PHYSICS_CONTROL_PROBE'] = str(target / 'debug/examples' / ('physics_control_probe' + suffix))
    env['GAME_MOVEMENT_CONTROL_PROBE'] = str(target / 'debug/examples' / ('movement_control_probe' + suffix))
    env['GAME_ACTION_ENTRY_PROBE'] = str(target / 'debug/examples' / ('action_entry_probe' + suffix))
    env['GAME_SKILL_COMMANDS_PROBE'] = str(target / 'debug/examples' / ('skill_commands_probe' + suffix))
    env['GAME_SKILL_AVAILABILITY_PROBE'] = str(target / 'debug/examples' / ('skill_availability_probe' + suffix))
    env['GAME_SKILL_INPUT_PROBE'] = str(target / 'debug/examples' / ('skill_input_probe' + suffix))
    env['CHARACTER_MOTION_PROBE'] = str(target / 'debug/examples' / ('character_motion_probe' + suffix))
    env['GAME_CHARACTER_MOTION_PLAYER_PROBE'] = str(target / 'debug/examples' / ('character_motion_player_probe' + suffix))
    env['GAME_CHARACTER_RESOURCES_PROBE'] = str(target / 'debug/examples' / ('character_resources_probe' + suffix))
    env['SCENE_GAME_ANIMATION_PROBE'] = str(target / 'debug/examples' / ('scene_game_animation_probe' + suffix))
    env['SCENE_ANIMATION_INHERITANCE_PROBE'] = str(target / 'debug/examples' / ('scene_animation_inheritance_probe' + suffix))
    env['GAME_SWORDMAN_INPUT_PROBE'] = str(target / 'debug/examples' / ('swordman_input_probe' + suffix))
    env['GAME_UPPER_SLASH_PROBE'] = str(target / 'debug/examples' / ('upper_slash_probe' + suffix))
    env['GAME_BACK_STEP_PROBE'] = str(target / 'debug/examples' / ('back_step_probe' + suffix))
    env['GAME_HIT_REACTION_PROBE'] = str(target / 'debug/examples' / ('hit_reaction_probe' + suffix))
    env['DNF_TEST_CLIENT'] = str(target / 'debug' / ('dnf-client' + suffix))
    env['DNF_TEST_SERVER'] = str(target / 'debug' / ('dnf-server' + suffix))
    stages = [('fmt', ['cargo', 'fmt', '--all', '--check']),
              ('production-clippy', ['cargo', 'clippy', '--workspace', '--all-targets', '--target-dir', str(target), '--', '-D', 'warnings']),
              ('clippy', ['cargo', 'clippy', '--workspace', '--all-targets', '--features', 'dnf-game/probe', '--target-dir', str(target), '--', '-D', 'warnings']),
              ('build', ['cargo', 'build', '--workspace', '--all-targets', '--features', 'dnf-game/probe', '--target-dir', str(target)])]
    stages += [(name, [sys.executable, '-X', 'utf8', '-m', 'unittest', 'discover', '-s', 'tests', '-p', name + '.py', '-v'])
               for name in ['test_chr', 'test_combat_scripts', 'test_character_action_assets', 'test_character_motion_player', 'test_character_physics', 'test_character_physics_control', 'test_character_commands', 'test_character_bindings', 'test_character_binding_input', 'test_character_state_protocol', 'test_character_skill_protocol', 'test_town_movement_protocol', 'test_virtual_character', 'test_character_world', 'test_character_animation', 'test_character_animation_operations', 'test_character_collision', 'test_character_hit_history', 'test_character_hit_attempt', 'test_character_hit_direction', 'test_character_hit_dispatch', 'test_character_damage_motion', 'test_character_stuck_defense', 'test_character_relation', 'test_character_movement', 'test_character_movement_control', 'test_character_numeric', 'test_character_skills', 'test_character_skill_commands', 'test_character_skill_availability', 'test_character_skill_input', 'test_character_skill_use', 'test_character_action_control', 'test_character_action_entry', 'test_character_ground_motion', 'test_character_entry', 'test_character_action_lifecycle', 'test_character_jobs', 'test_swordman_input', 'test_upper_slash', 'test_character_random', 'test_character_attack_info', 'test_character_critical', 'test_character_defense', 'test_character_offense', 'test_character_independent', 'test_character_damage', 'test_character_damage_rules', 'test_character_mp', 'test_town', 'test_characters']]
    stages += [(name, [sys.executable, '-X', 'utf8', '-m', 'unittest', 'discover', '-s', 'tests', '-p', name + '.py', '-v']) for name in ['test_character_resource_tables', 'test_scene_game_animation', 'test_scene_animation_inheritance', 'test_back_step', 'test_character_runtime', 'test_character_mirroring']]
    stages += [(name, [sys.executable, '-X', 'utf8', '-m', 'unittest', 'discover', '-s', 'tests', '-p', name + '.py', '-v']) for name in ['test_hit_reaction', 'test_hit_feedback', 'test_job_actions', 'test_job_feedback', 'test_feedback_review', 'test_normal_attack_movement']]
    stages.append(('test_character_hp', [sys.executable, '-X', 'utf8', '-m', 'unittest', 'discover', '-s', 'tests', '-p', 'test_character_hp.py', '-v']))
    stages.append(('character-attributes-hp-evidence', [sys.executable, '-X', 'utf8', 'tools/character_attributes_hp_evidence.py', '--check']))
    stages.append(('original-evidence', [sys.executable, '-X', 'utf8', 'tools/character_runtime_evidence.py', '--check']))
    stages.append(('hit-feedback-evidence', [sys.executable, '-X', 'utf8', 'tools/hit_feedback_evidence.py', '--check']))
    stages.append(('vscode-launch-profiles', [sys.executable, '-X', 'utf8', '-m', 'unittest', 'discover', '-s', 'tests', '-p', 'test_vscode_launch.py', '-k', 'test_profiles_use_registered_builtin_terminal_launcher', '-v']))
    if os.name == 'nt':
        stages.append(('hit-feedback-window', [str(target / 'debug' / ('dnf-client' + suffix)), '--hit-test', '--window-smoke']))
    report = dict(scope='Movement, running, jump, normal and jump attacks, and Slayer Z UpperSlash with directly used mechanisms. Independent original x86 comparisons cover shared components, actual six-job CHR motion instances, ANI frame geometry, typed states and job substate boundaries. Local client replay covers the composed initial Slayer actor, physical input, motion, jump/landing, combo, dash attack, MP, cooldown, effect rendering and repeated actions. Actor-only pixels check visibility; town direction mirroring compares every pixel. Local dual-character replay also covers equipment ANI attack boxes, hit history, 25-byte hit notification serialization, hit pause, living-character knockback, lift, landing bounce, down and stand-up. These checks do not establish running-original-client parity, sound output, hit particles, inventory, complete HP settlement or online peer combat.',
                  exe_sha256=hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(), stages=[])
    try:
        for name, command in stages:
            result = subprocess.run(command, cwd=ROOT, env=env, capture_output=True, timeout=600)
            (output / (name + '.stdout.txt')).write_bytes(result.stdout)
            (output / (name + '.stderr.txt')).write_bytes(result.stderr)
            report['stages'].append(dict(name=name, command=command, returncode=result.returncode))
            print(json.dumps(report['stages'][-1], ensure_ascii=False), flush=True)
            if result.returncode:
                raise RuntimeError(f'{name} failed; see {output}')
    finally:
        (output.parent / 'verification.json').write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')


if __name__ == '__main__':
    main()
