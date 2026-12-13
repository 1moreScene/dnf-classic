"""自动核对角色基础属性、HP 生命周期和相关动作/MP/受击回归，保存可复核报告。"""
from __future__ import annotations
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT=Path(__file__).resolve().parents[1]


def main():
    """使用实际生产模块和 Python 原指令参考，不启动桌面或改动原客户端。"""
    output=ROOT/'artifacts/attributes/verification';output.mkdir(parents=True,exist_ok=True)
    env=os.environ.copy();suffix='.exe' if os.name=='nt' else ''
    for key,name in [('GAME_HP_PROBE','hp_probe'),('GAME_MP_PROBE','mp_probe'),('GAME_NUMERIC_PROBE','numeric_probe'),('GAME_SKILL_USE_PROBE','skill_use_probe'),('GAME_HIT_REACTION_PROBE','hit_reaction_probe'),('GAME_MOVEMENT_CONTROL_PROBE','movement_control_probe')]:env[key]=str(ROOT/'target/debug/examples'/(name+suffix))
    env['PVF_TOOL']=str(ROOT/'target/debug'/('pvf-tool'+suffix));env['DNF_TEST_CLIENT']=str(ROOT/'target/debug'/('dnf-client'+suffix))
    tests=['test_character_hp','test_chr','test_character_numeric','test_character_mp','test_character_skill_use','test_character_movement_control','test_character_runtime','test_hit_reaction','test_hit_feedback']
    stages=[('format',['cargo','fmt','--all','--check']),
        ('clippy',['cargo','clippy','--workspace','--all-targets','--','-D','warnings']),
        ('probe-clippy',['cargo','clippy','--workspace','--all-targets','--features','dnf-game/probe','--','-D','warnings']),
        ('build',['cargo','build','--workspace','--all-targets','--features','dnf-game/probe']),
        ('evidence',[sys.executable,'-X','utf8','tools/character_attributes_hp_evidence.py','--check'])]
    stages += [(test,[sys.executable,'-X','utf8','-m','unittest','discover','-s','tests','-p',test+'.py','-v']) for test in tests]
    report=dict(exe_sha256=hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest(),scope='Initial base attributes and basic-character HP lifecycle. No running-original-client, growth/equipment/status system, death action, HUD or online settlement acceptance.',stages=[])
    try:
        for name,command in stages:
            result=subprocess.run(command,cwd=ROOT,env=env,capture_output=True,timeout=600)
            (output/(name+'.stdout.txt')).write_bytes(result.stdout);(output/(name+'.stderr.txt')).write_bytes(result.stderr)
            item=dict(name=name,command=command,returncode=result.returncode);report['stages'].append(item)
            print(json.dumps(item,ensure_ascii=False),flush=True)
            if result.returncode:raise RuntimeError(f'{name} failed: {output}')
    finally:(output.parent/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')


if __name__=='__main__':main()
