"""使用 Python 验证角色页面、原始素材和真实服务，并保存可复核截图。"""
from __future__ import annotations
import argparse
import datetime
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'tests'))
import mysql_database
from test_characters import FIXTURE_PASSWORD, SERVER, CLIENT, register_fixture
from viewport import check_frame


def capture(folder):
    """只启动本次检查拥有的随机端口实例，在独占临时数据库上执行实际页面创建。"""
    outputs={}
    def render(name,events,extra):
        """经公共输入路径生成像素与状态报告，绝不操作桌面输入。"""
        commands=folder/(name+'.events.json')
        commands.write_text(json.dumps(events,ensure_ascii=False,indent=2),encoding='utf-8')
        output=folder/(name+'.png')
        result=subprocess.run([str(CLIENT),'--characters',*extra,'--events',str(commands),'--screenshot',str(output)],cwd=ROOT,capture_output=True,timeout=40,env=dict(os.environ,DNF_PASSWORD=FIXTURE_PASSWORD))
        (folder/(name+'.stderr.txt')).write_bytes(result.stderr)
        if result.returncode:
            raise RuntimeError(result.stderr.decode('utf-8',errors='replace'))
        check_frame(output)
        report=json.loads(result.stdout)
        (folder/(name+'.json')).write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
        outputs[name]=str(output.relative_to(ROOT))
        return report
    render('select',[],['--offline'])
    render('create',[],['--offline','--character-page','create'])
    render('name',[dict(type='click',control='confirm-job')],['--offline','--character-page','create'])
    render('notice',[dict(type='click',control='create-character'),dict(type='click',control='confirm-job'),dict(type='text',text='通知测试'),dict(type='key',key='Enter')],['--offline'])
    with tempfile.TemporaryDirectory(prefix='server-',dir=folder) as temporary, mysql_database.database(Path(temporary)/'characters.json'):
        path=Path(temporary).resolve()
        assert path.is_relative_to(folder.resolve())
        server=subprocess.Popen([str(SERVER),'--listen','127.0.0.1:0','--database',str(path/'characters.json')],cwd=ROOT,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,encoding='utf-8')
        try:
            ready=json.loads(server.stdout.readline())
            host,port=ready['listening'].rsplit(':',1)
            register_fixture((host,int(port)))
            commands=[dict(type='wait_server'),dict(type='click',control='create-character'),dict(type='click',control='confirm-job'),dict(type='commit',text='阿拉德鬼剑士'),dict(type='key',key='Enter'),dict(type='wait_server')]
            report=render('roster',commands,['--server',ready['listening'],'--account','test'])
            if report['flow']['characters'][0]['name']!='阿拉德鬼剑士':
                raise RuntimeError('unexpected persisted character')
        finally:
            server.terminate()
            server.wait(timeout=10)
            server.stdout.close()
    return outputs


def main():
    """保存各项真实退出状态；可单独更新离屏截图而不重复完整测试。"""
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--capture-only',action='store_true')
    args=parser.parse_args()
    folder=ROOT/'artifacts/characters'/datetime.datetime.now().strftime('verification-%Y%m%d-%H%M%S-%f')
    folder.mkdir(parents=True)
    steps=[]
    def run(label,command):
        """记录完整日志和用时，任何失败保留证据并停止后续步骤。"""
        start=time.monotonic()
        result=subprocess.run(command,cwd=ROOT,capture_output=True,timeout=600,env=dict(os.environ,PYTHONIOENCODING='utf-8'))
        log=folder/f'check-{len(steps):02}.log'
        log.write_bytes(result.stdout+result.stderr)
        step=dict(check=label,exit_code=result.returncode,seconds=round(time.monotonic()-start,3),log=str(log.relative_to(ROOT)))
        steps.append(step)
        print(json.dumps(step,ensure_ascii=False),flush=True)
        if result.returncode:
            raise RuntimeError(f'{label} failed; see {log}')
    report=dict(passed=False,steps=steps,capture_only=args.capture_only)
    try:
        if not args.capture_only:
            run('Rust formatting',['cargo','fmt','--all','--','--check'])
            run('Rust clippy',['cargo','clippy','--workspace','--all-targets','--locked','--offline','--','-D','warnings'])
            run('Rust workspace build',['cargo','build','--workspace','--all-targets','--locked','--offline'])
            run('Fixed EXE evidence',[sys.executable,'-X','utf8','tools/character_evidence.py','--check'])
            run('Message window and language evidence',[sys.executable,'-X','utf8','tools/notice_evidence.py','--check'])
            run('Original Chinese numbered language',[sys.executable,'-X','utf8','tools/client_language.py','--check'])
            run('Character TCP, MySQL and independent pixels',[sys.executable,'-X','utf8','-m','unittest','discover','-s','tests','-p','test_character*.py','-v'])
            run('Hidden role window',[str(CLIENT),'--characters','--offline','--window-smoke'])
        report['screenshots']=capture(folder)
        report['passed']=True
    except (OSError,RuntimeError,AssertionError,subprocess.SubprocessError) as error:
        report['error']=str(error)
        print(str(error),file=sys.stderr)
    report['scope']='Ghost Knight character pages, original asset regions, nine-layer four-frame Rest animation, caret and modal input, local Rust character service. Channel selection is disabled; scene-only town entry is verified separately by verify_town.py; tutorial gameplay is not implemented; no running original-client equivalence claim.'
    output=ROOT/'artifacts/character-verification.json'
    output.write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    print(json.dumps(dict(report=str(output.relative_to(ROOT)),passed=report['passed'],screenshots=report.get('screenshots')),ensure_ascii=False))
    return 0 if report['passed'] else 1


if __name__=='__main__':
    raise SystemExit(main())
