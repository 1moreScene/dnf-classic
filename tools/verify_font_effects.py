"""用 Python 验证公共字体描边/阴影规则和角色姓名，所有网络数据使用隔离实例。"""
from __future__ import annotations
import argparse
import datetime
import json
import os
from pathlib import Path
import subprocess
import sys
import time

ROOT=Path(__file__).resolve().parents[1]


def main():
    """独立构建与测试，保存每步退出状态、公共文字对照图及完整玩家入场图。"""
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--target-dir',type=Path,default=ROOT/'target/town')
    args=parser.parse_args();target=args.target_dir.resolve()
    folder=ROOT/'artifacts'/('font-effects-'+datetime.datetime.now(datetime.timezone.utc).strftime('%Y%m%dT%H%M%S%fZ'))
    folder.mkdir(parents=True)
    client=target/'debug'/('dnf-client.exe' if os.name=='nt' else 'dnf-client')
    server=target/'debug'/('dnf-server.exe' if os.name=='nt' else 'dnf-server')
    environment=dict(os.environ,DNF_TEST_CLIENT=str(client),DNF_TEST_SERVER=str(server),
                     DNF_TEST_TOWN_CAPTURE_DIR=str(folder),DNF_TEST_FONT_CAPTURE_DIR=str(folder),
                     PYTHONIOENCODING='utf-8',PYTHONPATH=str(ROOT/'tests'))
    steps=[];report=dict(passed=False,steps=steps)

    def run(label,command):
        """保存实际退出状态和完整输出；失败不继续，也不把成功启动当作功能通过。"""
        started=time.monotonic()
        result=subprocess.run(command,cwd=ROOT,env=environment,capture_output=True,timeout=300)
        path=folder/f'check-{len(steps):02}.log';path.write_bytes(result.stdout+result.stderr)
        step=dict(check=label,exit_code=result.returncode,seconds=round(time.monotonic()-started,3),log=str(path.relative_to(ROOT)))
        steps.append(step);print(json.dumps(step,ensure_ascii=False),flush=True)
        if result.returncode:raise RuntimeError(label+' failed')

    try:
        run('Rust formatting',['cargo','fmt','--all','--','--check'])
        run('Rust Clippy',['cargo','clippy','--workspace','--all-targets','--locked','--offline','--target-dir',str(target),'--','-D','warnings'])
        run('Workspace build',['cargo','build','--workspace','--all-targets','--locked','--offline','--target-dir',str(target)])
        run('Shared font EXE evidence',[sys.executable,'-X','utf8','tools/font_effects_evidence.py','--check'])
        run('Town EXE evidence',[sys.executable,'-X','utf8','tools/town_evidence.py','--check'])
        run('Font, outline, button/list shadows and plain edit pixels',[sys.executable,'-X','utf8','-m','unittest','discover','-s','tests','-p','test_ui_chinese_font.py','-v'])
        run('Town player labels and room pixels',[sys.executable,'-X','utf8','-m','unittest','discover','-s','tests','-p','test_town.py','-v'])
        run('Selection label and appearance regression',[sys.executable,'-X','utf8','-m','unittest','test_character_comparison.CharacterComparisonTests.test_selection_rest_animation_and_character_text','-v'])
        run('Character session regressions',[sys.executable,'-X','utf8','-m','unittest','discover','-s','tests','-p','test_characters.py','-v'])
        report['passed']=True
    except (OSError,RuntimeError,subprocess.SubprocessError) as error:
        report['error']=str(error)
    report['screenshots']={name:str((folder/name).relative_to(ROOT)) for name in ['font-outline-plain.png','font-cache-alpha.png','player-0.png'] if (folder/name).exists()}
    report['scope']='Shared font style/cache and audited UI text/button/list/edit/combo/character callers. Original bitmap pixels, 16-bit overwrite cache with four-bit alpha, single cache-pixel composition, opacity 0/64/128/255, tinted text and whole-line bold, independent control shadows, no style leakage, town player and selection labels. No global forced shadow, font-profile changes, game-mode-7 implementation or original-client runtime equivalence claim.'
    output=ROOT/'artifacts/font-effects-verification.json'
    output.write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    print(json.dumps(dict(passed=report['passed'],report=str(output.relative_to(ROOT))),ensure_ascii=False))
    return 0 if report['passed'] else 1


if __name__=='__main__':raise SystemExit(main())
