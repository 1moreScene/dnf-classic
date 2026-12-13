"""验证收窄范围内的公共命中、HP 与死亡；不启动窗口、不扩展物品或战斗 P2P。"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT=Path(__file__).resolve().parents[1]


def main():
    """构建最终代码，运行原指令比较与实际角色组合，并保留每阶段完整日志。"""
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--build-root',type=Path,default=ROOT);args=parser.parse_args()
    build_root=args.build_root.resolve()
    output=ROOT/'artifacts/hit-receive/verification';output.mkdir(parents=True,exist_ok=True)
    env=os.environ.copy();env['CARGO_TARGET_DIR']=str(ROOT/'target');suffix='.exe' if os.name=='nt' else ''
    probes={'GAME_HP_PROBE':'hp_probe','GAME_ACTION_ENTRY_PROBE':'action_entry_probe','GAME_DAMAGE_PROBE':'damage_probe',
        'GAME_HIT_REACTION_PROBE':'hit_reaction_probe','GAME_ANIMATION_PROBE':'animation_probe','GAME_ANIMATION_OPERATIONS_PROBE':'animation_operations_probe',
        'GAME_HIT_HISTORY_PROBE':'hit_history_probe','GAME_HIT_ATTEMPT_PROBE':'hit_attempt_probe','GAME_HIT_DISPATCH_PROBE':'hit_dispatch_probe',
        'GAME_DAMAGE_MOTION_PROBE':'damage_motion_probe','GAME_STUCK_DEFENSE_PROBE':'stuck_defense_probe','PEER_PROBE':'peer_probe'}
    for key,name in probes.items():env[key]=str(ROOT/'target/debug/examples'/(name+suffix))
    env['PVF_TOOL']=str(ROOT/'target/debug'/('pvf-tool'+suffix));env['DNF_TEST_CLIENT']=str(ROOT/'target/debug'/('dnf-client'+suffix))
    stages=[('format',['cargo','fmt','--all','--check']),('production-clippy',['cargo','clippy','--workspace','--all-targets','--','-D','warnings']),
        ('probe-clippy',['cargo','clippy','--workspace','--all-targets','--features','dnf-game/probe','--','-D','warnings']),
        ('build',['cargo','build','--workspace','--all-targets','--features','dnf-game/probe']),
        ('evidence',[sys.executable,'-X','utf8','tools/character_hit_receive_evidence.py','--check'])]
    tests=['test_character_hp','test_character_hp_request','test_character_hit_receive','test_character_defense_response','test_character_hit',
        'test_character_damage','test_character_action_entry','test_character_animation','test_character_animation_operations',
        'test_character_hit_history','test_character_hit_attempt','test_character_hit_dispatch','test_character_damage_motion','test_character_stuck_defense',
        'test_hit_reaction','test_hit_feedback','test_character_runtime','test_character_state_protocol']
    stages += [(name,[sys.executable,'-X','utf8','-m','unittest','discover','-s','tests','-p',name+'.py','-v']) for name in tests]
    report=dict(scope='Common initial-character hit receive, HP and death only. Native component comparisons plus actual PVF actor composition. Growth/equipment/items/P2P transport and online settlement deferred; no original-client runtime or audio-device acceptance.',
        build_root=str(build_root),exe_sha256=hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest(),stages=[])
    try:
        for name,command in stages:
            result=subprocess.run(command,cwd=build_root if command[0]=='cargo' else ROOT,env=env,capture_output=True,timeout=600)
            for stream in ('stdout','stderr'):(output/(name+'.'+stream+'.txt')).write_bytes(getattr(result,stream))
            item=dict(name=name,command=command,returncode=result.returncode);report['stages'].append(item);print(json.dumps(item,ensure_ascii=False),flush=True)
            if result.returncode:raise RuntimeError(f'{name} failed: {output}')
    finally:(output.parent/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')


if __name__=='__main__':main()
