"""通过 Python 验证完整 UI 工厂、所有控件、原格式 PVF 写回和跨目标编译。"""
from __future__ import annotations
import json
import os
import subprocess
import sys
import time
from pathlib import Path

ROOT=Path(__file__).resolve().parents[1]


def main():
    """运行可重复检查，保存每个独立步骤的真实退出状态，不更新来源版本清单。"""
    artifacts=ROOT/'artifacts';artifacts.mkdir(exist_ok=True);steps=[]
    environment=dict(os.environ,PYTHONIOENCODING='utf-8')
    def run(label,command,timeout=600):
        """捕获完整日志并独立记录结果，失败不会被统计成已支持。"""
        started=time.monotonic();result=subprocess.run(command,cwd=ROOT,env=environment,capture_output=True,timeout=timeout)
        log=artifacts/f'ui-check-{len(steps):02}.log';log.write_bytes(result.stdout+result.stderr)
        step=dict(check=label,command=command,exit_code=result.returncode,seconds=round(time.monotonic()-started,3),log=str(log.relative_to(ROOT)))
        steps.append(step);print(json.dumps(step,ensure_ascii=False),flush=True)
        if result.returncode:raise RuntimeError(f'{label} failed; see {log}')
    try:
        run('Rust formatting',['cargo','fmt','--all','--','--check'])
        run('Rust clippy',['cargo','clippy','--workspace','--all-targets','--locked','--offline','--','-D','warnings'])
        run('Rust build and public examples',['cargo','build','--workspace','--all-targets','--locked','--offline'])
        run('Physical-pixel canvas and pointer mapping',['cargo','test','-p','dnf-client','--lib','canvas::tests','--locked','--offline'])
        run('Fixed EXE UI lifecycle evidence',[sys.executable,'-X','utf8','tools/ui_controls_evidence.py','--check'])
        run('Native control inventory and TabGroup evidence',[sys.executable,'-X','utf8','tools/ui_native_evidence.py','--check'])
        run('Native CNEdit three-part skin evidence',[sys.executable,'-X','utf8','tools/ui_edit_skin_evidence.py','--check'])
        run('PVF UI parser, all 15 factory types and public API',[sys.executable,'-X','utf8','-m','unittest','discover','-s','tests','-p','test_ui*.py','-v'])
        run('Game-clock animation public lifecycle',[sys.executable,'-X','utf8','-m','unittest','discover','-s','tests','-p','test_scene_game_animation.py','-v'])
        run('Scene animation instance inheritance',[sys.executable,'-X','utf8','-m','unittest','discover','-s','tests','-p','test_scene_animation_inheritance.py','-v'])
        run('Original-format PVF writes',[sys.executable,'-X','utf8','-m','unittest','discover','-s','tests','-p','test_pvf_write.py','-v'])
        installed=subprocess.run(['rustup','target','list','--installed'],capture_output=True,check=True,text=True).stdout.splitlines()
        for target in ('aarch64-apple-darwin','x86_64-apple-darwin'):
            if target in installed:run(f'Compile {target}',['cargo','check','--workspace','--all-targets','--locked','--offline','--target',target])
        passed=True
    except (OSError,RuntimeError,subprocess.SubprocessError) as error:
        print(str(error),file=sys.stderr);passed=False
    report=dict(passed=passed,steps=steps,scope='All 15 PVF UI factory types plus native TabGroup, shared input/rendering and fixed EXE evidence. Additional native IControl classes remain unimplemented; no original-client pixel or networking equivalence claim',
                unimplemented_native_classes=['CNFrame','CNMenu','CNTextBox','CNWindow','CNMultiLineEdit','CNButtonList','CNEditPassword constructor-specific behavior'])
    (artifacts/'ui-complete-verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    return 0 if passed else 1


if __name__=='__main__':raise SystemExit(main())
