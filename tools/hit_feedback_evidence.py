"""重建打击反馈所使用的同版本指令、常量与脚本摘要，不执行原客户端。"""
from __future__ import annotations
import argparse
import hashlib
import json
from pathlib import Path
import struct
import sys
import tempfile
from exe_disasm import ROOT, export, load_pe
from ui_resources import EXE_HASH

sys.path.insert(0,str(ROOT/'tests'))
from reference_pvf import Archive

RANGES=[
    (0x4bdea0,0x4bdf40),(0x4dbd90,0x4dbe50),
    (0x4decc0,0x4dee90),(0x4bebd0,0x4bec30),(0x4fd250,0x4fd290),
    (0x4e4140,0x4e41f2),(0x4e42c0,0x4e4376),
    (0x4be410,0x4be761),(0x4c9960,0x4c9b34),
    (0x4ca481,0x4cadcd),(0x4cc5a7,0x4ccc3e),(0x4c9660,0x4c96df),
    (0x4a7960,0x4a7c60),(0x4f9350,0x4f9574),(0x4fb830,0x4fba71),
    (0x944433,0x94483a),(0x4c1660,0x4c2312),(0x7840c0,0x78423d),
    (0x7a6a50,0x7a6a57),(0x7a6b50,0x7a6b8a),(0xcf6c70,0xcf6c96),
    (0x942d75,0x942e10),(0x408750,0x4087a0),
]


def produce(path):
    """绑定 EXE 哈希，保留原区间字节摘要和此次实际消费的脚本正文摘要。"""
    exe=ROOT/'raw-exe/DNF.exe';raw,_,_,offset=load_pe(exe)
    if hashlib.sha256(raw).hexdigest()!=EXE_HASH:raise ValueError('EXE version mismatch')
    export(exe,RANGES,path)
    # 空操作数指令的对齐空格只用于列展示，生成文档时去除行尾空格。
    text_path=path.with_suffix('.txt')
    text_path.write_text('\n'.join(line.rstrip() for line in text_path.read_text(encoding='utf-8').splitlines())+'\n',encoding='utf-8')
    result=json.loads(path.read_text())
    result['scope']='Static instruction/data evidence for living-character local feedback; full original-client runtime, HP and peer transport equivalence is not established.'
    result['constants']={hex(a):struct.unpack_from('<f',raw,offset(a))[0]for a in [0xd15ff4,0xd26268,0xd20510]}
    result['double_constants']={hex(a):struct.unpack_from('<d',raw,offset(a))[0]for a in [0xd262c8,0xd262d0,0xd262b8,0xd262c0]}
    pvf=ROOT/'dnf-client/Script.pvf';archive=Archive.open(pvf)
    paths=['character/swordman/swordman.chr','etc/etcparameter.etc']
    paths += ['character/swordman/attackinfo/'+name+'.atk'for name in ['attack1','attack2','attack3']]
    paths += ['character/swordman/animation/'+name+'.ani'for name in ['attack1','attack2','attack3','damage1','damage2','down','sit']]
    result['pvf_sha256']=hashlib.sha256(pvf.read_bytes()).hexdigest()
    result['scripts']=[dict(path=name,sha256=hashlib.sha256(archive.read(name)).hexdigest())for name in paths]
    server_paths=[
        'references/Citris60-Server/src/Citris60.Server/Handlers/PartyPvp/PeerNetworkHandlers.cs',
        'references/Citris60-Server/src/Citris60.Server/Net/PeerRelayServer.cs',
        'references/Citris60-Server/src/Citris60.Server/Handlers/Dungeon/CombatHandler.cs',
    ]
    result['server_sources']=[dict(path=name,sha256=hashlib.sha256((ROOT/name).read_bytes()).hexdigest())for name in server_paths]
    path.write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')


def main():
    """生成证据或在临时目录重建后逐字节核对，避免验证时覆盖既有证据。"""
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--check',action='store_true');args=parser.parse_args()
    destination=ROOT/'docs/resources/evidence/hit-feedback-exe.json'
    if args.check:
        with tempfile.TemporaryDirectory(prefix='dnf-hit-evidence-')as folder:
            candidate=Path(folder)/destination.name;produce(candidate)
            for suffix in ['.json','.txt']:
                if candidate.with_suffix(suffix).read_bytes()!=destination.with_suffix(suffix).read_bytes():raise ValueError('hit feedback evidence differs')
    else:produce(destination)
    print(json.dumps(dict(ranges=len(RANGES),checked=args.check,exe_sha256=EXE_HASH)))


if __name__=='__main__':main()
