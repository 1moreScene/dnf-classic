"""构建并核对公共属性、成长、派生关系与现有消费者，保存全部日志。"""
from __future__ import annotations
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT=Path(__file__).resolve().parents[1]


def main():
    """Python 驱动原指令比较与 Rust 检查，不启动桌面，不覆盖其它验证报告。"""
    output=ROOT/'artifacts/common-attributes';output.mkdir(parents=True,exist_ok=True)
    env=os.environ.copy();suffix='.exe' if os.name=='nt' else ''
    names=['attributes','hp','mp','damage','movement_control','hit_reaction','character_hit','defense_response','hp_request']
    for name in names:env['GAME_'+name.upper()+'_PROBE']=str(ROOT/'target/debug/examples'/(name+'_probe'+suffix))
    env['PVF_TOOL']=str(ROOT/'target/debug'/('pvf-tool'+suffix))
    tests=['test_character_attributes','test_character_hp','test_character_mp','test_character_damage',
           'test_character_movement_control','test_hit_reaction','test_character_hit','test_character_defense_response','test_character_hp_request','test_chr']
    stages=[('format',['cargo','fmt','-p','dnf-game','--check']),
            ('clippy',['cargo','clippy','-p','dnf-game','--all-targets','--features','probe','--','-D','warnings']),
            ('build',['cargo','build','-p','dnf-game','-p','dnf-tools','--all-targets','--features','dnf-game/probe']),
            ('evidence',[sys.executable,'-X','utf8','tools/character_common_attributes_evidence.py','--check'])]
    stages += [(name,[sys.executable,'-X','utf8','-m','unittest','discover','-s','tests','-p',name+'.py','-v']) for name in tests]
    stages.append(('workspace-build',['cargo','build','--workspace','--all-targets','--features','dnf-game/probe']))
    report=dict(scope='Intrinsic character attributes, growth and installed consumers. No equipment, missing status/regen/encumbrance systems or live-original/online parity claim.',stages=[],sources={})
    for path in ['raw-exe/DNF.exe','dnf-client/Script.pvf','crates/game/src/character/attributes.rs','crates/game/src/character/attribute_record.rs','crates/game/src/combat/attack_power.rs','crates/game/src/character/runtime.rs','crates/game/src/jobs/swordman/runtime.rs']:
        report['sources'][path]=hashlib.sha256((ROOT/path).read_bytes()).hexdigest()
    try:
        for name,command in stages:
            result=subprocess.run(command,cwd=ROOT,env=env,capture_output=True,timeout=600)
            (output/(name+'.stdout.txt')).write_bytes(result.stdout);(output/(name+'.stderr.txt')).write_bytes(result.stderr)
            item=dict(name=name,command=command,returncode=result.returncode);report['stages'].append(item)
            print(json.dumps(item,ensure_ascii=False),flush=True)
            if result.returncode:raise RuntimeError(f'{name} failed: {output}')
    finally:(output/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')


if __name__=='__main__':main()
