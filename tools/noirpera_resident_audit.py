"""只从七个常驻 MAP、其原 MOB 与 DGN 通道递归；排除封印房、APC 和条件事件根。"""
import hashlib
import json
from collections import Counter,defaultdict
from pathlib import Path
import sys

ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'tests'))
from reference_pvf import Archive


def collect():
    """复用同版已审引用边，逐份回读原 PVF 校验摘要；声明闭包不证明所有分支实际可达。"""
    report=json.loads((ROOT/'docs/pvf-script/evidence/noirpera-scripts.json').read_text())
    pvf=Archive.open(ROOT/'dnf-client/Script.pvf')
    digest=hashlib.sha256((ROOT/'dnf-client/Script.pvf').read_bytes()).hexdigest()
    assert digest==report['pvf']['sha256']
    graph=defaultdict(list)
    for source,target in report['edges']:graph[source].append(target)
    roots=[];rooms={};resident=set()
    for index in range(7101,7108):
        row=report['maps'][str(index)];roots.append(row['path']);rooms[str(index)]=row
        for kind,number,count in row['placements']:
            if kind=='monster':
                resident.add(number);roots.append(report['monsters'][str(number)])
    roots.extend(report['objects'][str(index)] for index in report['pathgate_objects'])
    work=list(roots);seen=set()
    while work:
        path=work.pop()
        if path not in seen:seen.add(path);work.extend(graph[path])
    hashes={}
    for path in sorted(seen-set(report['missing'])):
        raw=pvf.read(path);hashes[path]=hashlib.sha256(raw).hexdigest()
        assert hashes[path]==report['scripts'][path],path
    return dict(pvf=report['pvf'],scope='复用既有原引用边，独立限定七房常驻根并逐文件校验原字节。声明含条件分支；未运行原客户端，不以此证明完整战斗可达。',
        rooms=rooms,pathgates=report['pathgate_objects'],resident_monsters=sorted(resident),
        all_monsters={i:path for i,path in report['monsters'].items() if path in seen},
        objects={i:path for i,path in report['objects'].items() if path in seen},
        counts=dict(sorted(Counter(Path(path).suffix.lstrip('.') for path in seen).items())),
        missing=sorted(seen&set(report['missing'])),
        rejected_animations={p:why for p,why in report['rejected_animations'].items() if p in seen},
        roots=sorted(set(roots)),scripts=hashes,
        original_declaration_boundaries=[
            'Priest2_Move.act检查8258但创建8259；Stay检查8259，保留原条件。',
            'BlindGas.atk的active status为poison，不因名称改成blind。',
            '30056属于CNSunkenRock声明分支；融合僵尸生产者不满足Dogri的四爆炸原条件。',
            '所有无MOTION的proc action仍按已核原更新边界，不人为补Tick。'])


if __name__=='__main__':
    value=collect()
    (ROOT/'docs/pvf-script/evidence/noirpera-residents.json').write_text(json.dumps(value,ensure_ascii=False,indent=2)+'\n')
    print(json.dumps(value['counts'],ensure_ascii=False))
