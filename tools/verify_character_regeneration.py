"""构建并验证公共 HP/MP 自动恢复、原时钟及真实活动对象消费者。"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def main():
    """Python 驱动固定版本原指令比较及 Rust 检查，不启动窗口或网络。"""
    output = ROOT/'artifacts/character-regeneration'
    output.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    suffix = '.exe' if os.name == 'nt' else ''
    for name in ['attributes', 'hp', 'mp', 'mp_receive', 'hp_request', 'skill_use', 'character_hit', 'damage', 'regeneration', 'regeneration_runtime']:
        env['GAME_'+name.upper()+'_PROBE'] = str(ROOT/'target/debug/examples'/(name+'_probe'+suffix))
    env['PVF_TOOL'] = str(ROOT/'target/debug'/('pvf-tool'+suffix))
    env['MP_PACKET_PROBE'] = str(ROOT/'target/debug/examples'/('mp_packet_probe'+suffix))
    stages = [('format', ['cargo', 'fmt', '-p', 'dnf-game', '-p', 'dnf-protocol', '--check']),
              ('clippy', ['cargo', 'clippy', '-p', 'dnf-game', '-p', 'dnf-protocol', '--all-targets', '--features', 'dnf-game/probe', '--', '-D', 'warnings']),
              ('build', ['cargo', 'build', '-p', 'dnf-game', '-p', 'dnf-protocol', '-p', 'dnf-tools', '--all-targets', '--features', 'dnf-game/probe']),
              ('evidence', [sys.executable, '-X', 'utf8', 'tools/character_regeneration_evidence.py', '--check'])]
    for name in ['test_character_regeneration', 'test_character_hp', 'test_character_mp', 'test_mp_packet', 'test_mp_receive', 'test_character_hp_request', 'test_character_attributes', 'test_character_skill_use', 'test_character_hit']:
        if not (ROOT/'tests'/(name+'.py')).is_file():
            raise FileNotFoundError(name)
        stages.append((name, [sys.executable, '-X', 'utf8', '-m', 'unittest', 'discover', '-s', 'tests', '-p', name+'.py', '-v']))
    stages.append(('workspace-build', ['cargo', 'build', '--workspace', '--all-targets', '--features', 'dnf-game/probe']))
    report = dict(scope='Intrinsic regeneration, MP 0D codec/receive/delayed flush and local/remote actor notification integration. No equipment, new scene rules, whole-object full pause, original-client or live online acceptance.',
                  native_cases=620, native_clock_samples=160, sender_bodies=200, receiver_cases=384, delayed_sequences=21, stages=[], sources={})
    for path in ['raw-exe/DNF.exe', 'dnf-client/Script.pvf', 'crates/game/src/character/regeneration.rs',
                 'crates/game/src/character/runtime_regeneration.rs', 'crates/game/src/character/runtime.rs',
                 'crates/game/src/jobs/swordman/runtime.rs', 'crates/game/src/combat/mp.rs',
                 'crates/game/src/character/player_skill_environment.rs', 'crates/protocol/src/peer.rs',
                 'tests/reference_mp_exe.py','tests/reference_mp_receive_exe.py']:
        report['sources'][path] = hashlib.sha256((ROOT/path).read_bytes()).hexdigest()
    try:
        for name, command in stages:
            result = subprocess.run(command, cwd=ROOT, env=env, capture_output=True, timeout=600)
            (output/(name+'.stdout.txt')).write_bytes(result.stdout)
            (output/(name+'.stderr.txt')).write_bytes(result.stderr)
            item = dict(name=name, command=command, returncode=result.returncode)
            report['stages'].append(item)
            print(json.dumps(item, ensure_ascii=False), flush=True)
            if result.returncode:
                raise RuntimeError(f'{name} failed: {output}')
    finally:
        (output/'verification.json').write_text(json.dumps(report, ensure_ascii=False, indent=2)+'\n', encoding='utf-8')


if __name__ == '__main__':
    main()
