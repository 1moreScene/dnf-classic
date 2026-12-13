"""构建并验证城镇真实会话、原窗口机制及公共 UI，保存可复查的逐阶段结果。"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

ROOT=Path(__file__).resolve().parents[1]


def main():
    """仅驱动独占测试进程和 Python 回放，不接管桌面或连接用户已有服务。"""
    output=ROOT/'artifacts/game-ui-session'
    output.mkdir(parents=True,exist_ok=True)
    target=ROOT/'target/game-ui/debug'
    suffix='.exe' if os.name=='nt' else ''
    environment=dict(os.environ,
        DNF_TEST_CLIENT=str(target/('dnf-client'+suffix)),
        DNF_TEST_SERVER=str(target/('dnf-server'+suffix)),
        PVF_TOOL=str(target/('pvf-tool'+suffix)),
        DNF_TEST_GAME_UI_CAPTURE_DIR=str(output))
    modules=['test_characters','test_town','test_game_ui_session','test_game_ui_windows',
             'test_game_windows','test_player_data','test_ui_controls','test_game_ui_presentation','test_game_cursor','test_personal_attributes','test_help']
    stages=[
        ('format',['cargo','fmt','-p','dnf-client','-p','dnf-protocol','-p','dnf-server','-p','dnf-pvf','--check']),
        ('clippy',['cargo','clippy','-p','dnf-client','-p','dnf-server','-p','dnf-protocol','-p','dnf-pvf',
                   '--all-targets','--locked','--target-dir','target/game-ui','--','-D','warnings']),
        ('build',['cargo','build','-p','dnf-client','-p','dnf-server','-p','dnf-tools',
                  '--all-targets','--locked','--target-dir','target/game-ui']),
        ('tests',[sys.executable,'-X','utf8','-m','unittest','-v',*modules])]
    report=dict(success=False,scope='Real Rust TCP/SQLite session and CharacterFlow offline rendering/input; native attribute/window instruction comparisons. No complete HUD/inventory operation parity or original desktop-client acceptance claim.',stages=[],sources={})
    for name in ['raw-exe/DNF.exe','dnf-client/Script.pvf','crates/client/src/characters.rs',
                 'crates/client/src/game_ui/mod.rs','crates/client/src/game_ui/status.rs',
                 'crates/client/src/cursor.rs','crates/client/src/appearance.rs',
                 'crates/client/src/help.rs','crates/client/src/game_ui/personal.rs','crates/game/src/character/attributes.rs','crates/game/src/combat/character_damage.rs',
                 'crates/client/src/strings.rs','crates/client/src/assets.rs',
                 'crates/client/src/active_character.rs',
                 'crates/client/src/scene.rs','crates/client/src/controls.rs','crates/client/src/input.rs','crates/client/src/window.rs',
                 'crates/server/src/player_store.rs','crates/protocol/src/player.rs',
                 'crates/game/src/character/attribute_record.rs','docs/resources/evidence/game-ui-session-exe.json']:
        report['sources'][name]=hashlib.sha256((ROOT/name).read_bytes()).hexdigest()
    try:
        for name,command in stages:
            started=time.monotonic()
            stage_environment=environment.copy()
            if name=='tests':stage_environment['PYTHONPATH']=str(ROOT/'tests')
            result=subprocess.run(command,cwd=ROOT,env=stage_environment,capture_output=True,timeout=600)
            (output/(name+'.stdout.txt')).write_bytes(result.stdout)
            (output/(name+'.stderr.txt')).write_bytes(result.stderr)
            item=dict(name=name,command=command,returncode=result.returncode,seconds=round(time.monotonic()-started,3))
            if name=='tests':
                count=re.search(rb'Ran (\d+) tests?',result.stderr)
                if count:item['tests_run']=int(count[1])
            report['stages'].append(item)
            print(json.dumps(item,ensure_ascii=False),flush=True)
            if result.returncode:raise SystemExit(f'{name} failed; see {output}')
        report['success']=True
    finally:
        (output/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')


if __name__=='__main__':
    main()
