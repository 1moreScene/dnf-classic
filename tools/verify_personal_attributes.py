"""验证个人信息所复用的公共属性、防御与伤害消费者，不运行或操作用户桌面。"""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time

ROOT=Path(__file__).resolve().parents[1]


def main():
    """构建当前公共数值探针并保存日志；界面完整回归由 verify_game_ui_session.py 独立驱动。"""
    output=ROOT/'artifacts/personal-attributes';output.mkdir(parents=True,exist_ok=True)
    target=ROOT/'target/game-ui/debug';suffix='.exe' if os.name=='nt' else ''
    environment=dict(os.environ,PYTHONPATH=str(ROOT/'tests'),PVF_TOOL=str(target/('pvf-tool'+suffix)))
    for name in ['attributes','damage','defense']:environment[f'GAME_{name.upper()}_PROBE']=str(target/'examples'/(name+'_probe'+suffix))
    stages=[('build',['cargo','build','-p','dnf-game','--features','probe','--example','attributes_probe','--example','damage_probe','--example','defense_probe','--locked','--target-dir','target/game-ui']),
        ('clippy',['cargo','clippy','-p','dnf-game','--lib','--features','probe','--locked','--target-dir','target/game-ui','--','-D','warnings']),
        ('tests',[sys.executable,'-X','utf8','-m','unittest','-v','test_character_attributes','test_character_defense','test_character_damage'])]
    report=dict(success=False,scope='Current common attribute owner and damage/defense regression; intrinsic properties and initialized non-CHR fields. Equipment/effect source installation is not validated.',stages=[],sources={})
    for name in ['raw-exe/DNF.exe','crates/game/src/character/attributes.rs','crates/game/src/combat/character_damage.rs','crates/client/src/game_ui/status.rs','docs/resources/evidence/personal-attributes-exe.json']:
        report['sources'][name]=hashlib.sha256((ROOT/name).read_bytes()).hexdigest()
    try:
        for name,command in stages:
            started=time.monotonic();result=subprocess.run(command,cwd=ROOT,env=environment,capture_output=True,timeout=600)
            (output/(name+'.stdout.txt')).write_bytes(result.stdout);(output/(name+'.stderr.txt')).write_bytes(result.stderr)
            item=dict(name=name,command=command,returncode=result.returncode,seconds=round(time.monotonic()-started,3));report['stages'].append(item)
            print(json.dumps(item,ensure_ascii=False),flush=True)
            if result.returncode:raise SystemExit(f'{name} failed: {output}')
        report['success']=True
    finally:(output/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')


if __name__=='__main__':main()
