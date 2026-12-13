"""Python 驱动角色自身速度最终 getter、真实倍率消费者与原 EXE 的验证。"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT=Path(__file__).resolve().parents[1]


def main():
    """验证限定改动和相关消费者，记录源码漂移；不操作桌面、网络或角色存档。"""
    output=ROOT/'artifacts/character-speed-getters';output.mkdir(parents=True,exist_ok=True)
    env=os.environ.copy();suffix='.exe' if os.name=='nt' else ''
    for name in ['movement_control','action_entry','regeneration','regeneration_runtime']:
        env['GAME_'+name.upper()+'_PROBE']=str(ROOT/'target/debug/examples'/(name+'_probe'+suffix))
    env['ATTRIBUTE_CONSUMERS_PROBE']=str(ROOT/'target/debug/examples'/('attribute_consumers_probe'+suffix))
    modified=['crates/game/src/character/runtime.rs','crates/game/src/jobs/swordman/runtime.rs','crates/client/examples/attribute_consumers_probe.rs']
    source_paths=modified+['crates/game/src/character/attributes.rs','crates/game/src/character/runtime_resources.rs',
        'tests/reference_speed_getters_exe.py','tests/test_character_speed_getters.py','raw-exe/DNF.exe','dnf-client/Script.pvf']
    before={name:hashlib.sha256((ROOT/name).read_bytes()).hexdigest() for name in source_paths}
    stages=[('format',['rustfmt','--check','--edition','2024',*modified]),
        ('clippy-game',['cargo','clippy','-p','dnf-game','--all-targets','--features','probe','--','-D','warnings']),
        # 客户端包含并行个人信息改动，其既有 manual_is_multiple_of 告警保留在日志；游戏库仍严格检查。
        ('clippy-probe',['cargo','clippy','-p','dnf-client','--example','attribute_consumers_probe']),
        ('build-game',['cargo','build','-p','dnf-game','-p','dnf-tools','--all-targets','--features','dnf-game/probe']),
        ('audit',[sys.executable,'-X','utf8','tools/audit_character_attribute_consumers.py'])]
    for name in ['test_character_speed_getters','test_character_movement_control','test_character_action_entry','test_character_regeneration']:
        if not (ROOT/'tests'/(name+'.py')).is_file():raise FileNotFoundError(name)
        stages.append((name,[sys.executable,'-X','utf8','-m','unittest','discover','-s','tests','-p',name+'.py','-v']))
    stages.append(('workspace-build',['cargo','build','--workspace','--all-targets','--features','dnf-game/probe']))
    report=dict(scope='Intrinsic final speed getters and four installed rate sources; equipment additions excluded. No Casting mechanism, live-original rendering or online parity claim.',
                lint_scope='Game library/all targets: -D warnings. Client probe: ordinary Clippy; existing UI manual_is_multiple_of warning is retained in logs without editing concurrent UI work.',
                getter_cases=84,lifecycle_sequences=16,lifecycle_steps=64,sources=before,stages=[])
    try:
        for name,command in stages:
            result=subprocess.run(command,cwd=ROOT,env=env,capture_output=True,timeout=600)
            (output/(name+'.stdout.txt')).write_bytes(result.stdout)
            (output/(name+'.stderr.txt')).write_bytes(result.stderr)
            item=dict(name=name,command=command,returncode=result.returncode);report['stages'].append(item)
            print(json.dumps(item,ensure_ascii=False),flush=True)
            if result.returncode:raise RuntimeError(f'{name} failed; see {output}')
        audit=json.loads((ROOT/'artifacts/attribute-consumer-audit/report.json').read_text(encoding='utf-8'))
        if audit['speed_differences']:raise RuntimeError('native speed getter audit differs')
    finally:
        after={name:hashlib.sha256((ROOT/name).read_bytes()).hexdigest() for name in source_paths}
        report['concurrent_changes']=[name for name in before if before[name]!=after[name]]
        (output/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    if report['concurrent_changes']:raise RuntimeError('verified source changed during checks')


if __name__=='__main__':main()
