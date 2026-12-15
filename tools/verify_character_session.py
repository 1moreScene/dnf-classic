"""Python 驱动正式会话、原 NUDPCore 机器码和真实 UDP/TCP/NAT 的完整本轮回归。"""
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


def digest(path):
    """记录文件正文摘要，检测验证期间的并行源码变化。"""
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    """构建到独立目录，仅启动本测试拥有的临时服务，不终止用户的现有进程。"""
    output=ROOT/'artifacts/character-session';output.mkdir(parents=True,exist_ok=True)
    target=ROOT/'target/session-nudp/debug';suffix='.exe' if os.name=='nt' else ''
    environment=dict(os.environ,DNF_TEST_CLIENT=str(target/('dnf-client'+suffix)),
        DNF_TEST_SERVER=str(target/('dnf-server'+suffix)),DNF_SESSION_TARGET=str(target),
        PVF_TOOL=str(target/('pvf-tool'+suffix)),PYTHONPATH=str(ROOT/'tests'))
    for name in ['hp','mp','mp_receive','regeneration','regeneration_runtime']:
        environment['GAME_'+name.upper()+'_PROBE']=str(target/'examples'/(name+'_probe'+suffix))
    environment['MP_PACKET_PROBE']=str(target/'examples'/('mp_packet_probe'+suffix))
    environment['ATTRIBUTE_CONSUMERS_PROBE']=str(target/'examples'/('attribute_consumers_probe'+suffix))
    paths=sorted({str(path.relative_to(ROOT)).replace('\\','/') for directory in ['crates','tests','tools']
        for path in (ROOT/directory).rglob('*') if path.is_file() and path.suffix in ['.rs','.py','.toml']})
    paths+=['Cargo.toml','Cargo.lock','config/sp_table.etc','raw-exe/DNF.exe','dnf-client/Script.pvf',
            'docs/resources/evidence/character-session-nudp-exe.json','docs/resources/evidence/character-session-nudp-rea.json']
    before={name:digest(ROOT/name) for name in paths}
    stages=[('evidence',[sys.executable,'-X','utf8','tools/character_session_evidence.py','--check']),
        ('town-evidence',[sys.executable,'-X','utf8','tools/town_area_evidence.py','--check']),
        ('town-queue',['cargo','test','--locked','-p','dnf-server','--target-dir','target/session-nudp','town_presence::tests']),
        ('format',['cargo','fmt','--all','--check']),
        ('clippy',['cargo','clippy','--workspace','--all-targets','--features','dnf-game/probe','--locked','--target-dir','target/session-nudp','--','-D','warnings']),
        ('build',['cargo','build','--workspace','--all-targets','--features','dnf-game/probe','--locked','--target-dir','target/session-nudp'])]
    groups={
        'transport':['test_nudp','test_peer_services','test_character_session'],
        'formal-session':['test_experience','test_growth_session','test_session_status','test_session_peer','test_session_review','test_game_ui_session','test_characters','test_town','test_town_presence'],
        'common-consumers':['test_character_regeneration','test_character_hp','test_character_mp','test_mp_packet','test_mp_receive','test_character_speed_getters']}
    for name,modules in groups.items():stages.append((name,[sys.executable,'-X','utf8','-m','unittest','-v',*modules]))
    report=dict(success=False,scope='Unified live intrinsic character state; dynamic channel attributes; HP/MP over actual NUDP UDP and authenticated TCP relay/NAT. Equipment additions excluded. No original desktop-client, PVP gameplay, dungeon or full damage settlement parity claim.',
        native_cases=dict(messages=64,data_blocks=18,ack=30,resend=7,mtu=24,ack_piggyback_compositions=2),sources=before,stages=[])
    try:
        for name,command in stages:
            started=time.monotonic();result=subprocess.run(command,cwd=ROOT,env=environment,capture_output=True,timeout=600)
            (output/(name+'.stdout.txt')).write_bytes(result.stdout);(output/(name+'.stderr.txt')).write_bytes(result.stderr)
            stage=dict(name=name,command=command,returncode=result.returncode,seconds=round(time.monotonic()-started,3))
            match=re.search(rb'Ran (\d+) tests?',result.stderr)
            if match:stage['tests_run']=int(match[1])
            report['stages'].append(stage);print(json.dumps(stage,ensure_ascii=False),flush=True)
            if result.returncode:raise RuntimeError(name+' failed; see '+str(output))
            if re.search(rb'OK \([^)]*skipped=',result.stderr):raise RuntimeError(name+' skipped a required test')
        binaries=[target/('dnf-client'+suffix),target/('dnf-server'+suffix)]
        binaries.extend(target/'examples'/(name+suffix) for name in ['nudp_probe','peer_session_probe','session_review_probe'])
        report['binaries']={str(path.relative_to(ROOT)).replace('\\','/'):digest(path) for path in binaries}
        report['success']=True
    finally:
        report['concurrent_changes']=[name for name in paths if not (ROOT/name).is_file() or digest(ROOT/name)!=before[name]]
        if report['concurrent_changes']:report['success']=False
        (output/'verification.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    if not report['success']:raise RuntimeError('verified source changed during checks')


if __name__=='__main__':main()
