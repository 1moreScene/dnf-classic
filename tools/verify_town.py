"""使用 Python 验证赛利亚房间场景、原始引用链和真实服务端入场。"""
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
sys.path.insert(0,str(ROOT/'tests'))
from viewport import check_frame


def main():
    """在独立构建目录和测试数据库运行检查，保留每步真实结果及房间截图。"""
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--target-dir',type=Path,default=ROOT/'target/town')
    args=parser.parse_args()
    target=args.target_dir.resolve()
    folder=ROOT/'artifacts'/('town-'+datetime.datetime.now(datetime.timezone.utc).strftime('%Y%m%dT%H%M%S%fZ'))
    folder.mkdir(parents=True)
    client=target/'debug'/('dnf-client.exe' if os.name=='nt' else 'dnf-client')
    server=target/'debug'/('dnf-server.exe' if os.name=='nt' else 'dnf-server')
    environment=dict(os.environ,DNF_TEST_CLIENT=str(client),DNF_TEST_SERVER=str(server),DNF_TEST_TOWN_CAPTURE_DIR=str(folder),PYTHONIOENCODING='utf-8')
    steps=[]
    def run(label,command):
        """完整保存标准输出和错误，不把进程启动或单个成功样本称为通过。"""
        started=time.monotonic()
        result=subprocess.run(command,cwd=ROOT,env=environment,capture_output=True,timeout=300)
        path=folder/f'check-{len(steps):02}.log';path.write_bytes(result.stdout+result.stderr)
        step=dict(check=label,exit_code=result.returncode,seconds=round(time.monotonic()-started,3),log=str(path.relative_to(ROOT)))
        steps.append(step);print(json.dumps(step,ensure_ascii=False),flush=True)
        if result.returncode:raise RuntimeError(label+' failed')
        return result.stdout
    report=dict(passed=False,steps=steps,screenshots={})
    try:
        run('Rust formatting',['cargo','fmt','--all','--','--check'])
        run('Rust Clippy',['cargo','clippy','--workspace','--all-targets','--locked','--offline','--target-dir',str(target),'--','-D','warnings'])
        run('Workspace build',['cargo','build','--workspace','--all-targets','--locked','--offline','--target-dir',str(target)])
        run('Fixed scene EXE evidence',[sys.executable,'-X','utf8','tools/town_evidence.py','--check'])
        run('Town input and area EXE evidence',[sys.executable,'-X','utf8','tools/town_area_evidence.py','--check'])
        run('Town source resources rebuild',[sys.executable,'-X','utf8','tools/town_resources.py'])
        run('Room pixels, scripts and TCP',[sys.executable,'-X','utf8','-m','unittest','discover','-s','tests','-p','test_town.py','-v'])
        run('Town right-click movement',[sys.executable,'-X','utf8','-m','unittest','discover','-s','tests','-p','test_town_move.py','-v'])
        run('Character flow regressions',[sys.executable,'-X','utf8','-m','unittest','discover','-s','tests','-p','test_characters.py','-v'])
        check_frame(folder/'player-0.png')
        report['screenshots']['player']=str((folder/'player-0.png').relative_to(ROOT))
        for elapsed in [0,500,1000]:
            output=folder/f'room-{elapsed}.png'
            raw=run(f'Room screenshot {elapsed} ms',[str(client),'--town','--elapsed',str(elapsed),'--screenshot',str(output)])
            check_frame(output)
            output.with_suffix('.json').write_bytes(raw)
            report['screenshots'][str(elapsed)]=str(output.relative_to(ROOT))
        report['passed']=True
    except (OSError,RuntimeError,AssertionError,subprocess.SubprocessError) as error:
        report['error']=str(error)
    report['scope']='城镇房间、角色外观、右键落点、移动与过门的离屏回放和本地 TCP 验证。原指令对照覆盖坐标换算、落点搜索和首次追赶。音效核对到播放请求，未在原客户端运行。'
    output=ROOT/'artifacts/town-verification.json'
    output.write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    print(json.dumps(dict(passed=report['passed'],report=str(output.relative_to(ROOT))),ensure_ascii=False))
    return 0 if report['passed'] else 1


if __name__=='__main__':
    raise SystemExit(main())
