"""从工作区同版本 EXE、PVF 和重打包产物复核职业、被动对象与动作。"""
from collections import Counter
from hashlib import sha256
from pathlib import Path
import json
import re
import struct
import subprocess
import sys
from exe_disasm import ROOT, export, load_pe
from version_manifest import load_sources

OUTPUT = ROOT/'artifacts/jobs'
EXE = ROOT/'raw-exe/DNF.exe'
HASH = '93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a'
RANGES = [
    (0x7842ED,0x784317),(0x74482D,0x744846),(0x7495A8,0x749627),(0x74D24B,0x74D262),
    (0x731510,0x731588),(0x7583E0,0x758424),(0x76C6F2,0x76C7F1),(0x774D00,0x774D17),
    (0x4DE8E0,0x4DE94B),(0x4D16D0,0x4D1740),(0x4E969A,0x4E975C),(0x4E9909,0x4E9912),
    (0x6DCDA0,0x6DD0A1),(0x707CB0,0x707F40),(0x735B50,0x735E26),(0x75D640,0x75D933),
    (0x6E93BA,0x6E946E),(0x72167C,0x721739),(0x741AF0,0x741BDC),(0x76771A,0x7677B2),
    (0x6F0210,0x6F0450),(0x70D8B0,0x70DBD8),(0x7473D0,0x7476B7),(0x76C7E0,0x76CA69),
    (0x73B016,0x73B0E2),(0x74D6AA,0x74D6C8),(0x7365D4,0x736854),(0x744846,0x7448E3),
    (0x73EC17,0x73EC48),(0x705710,0x705AED),(0x702E90,0x703160),(0x71611D,0x716A80),
    (0x717352,0x71773C),(0x71AEAE,0x71B12C),(0x71BF6D,0x71C650),(0x720FEB,0x72139C),
    (0x6FD950,0x6FDAB5),(0x6FE330,0x6FE6E9),(0x613B24,0x613C2D),(0x6797D0,0x679B20),
    (0x678310,0x678F2F),(0x6774F0,0x678140),(0x679B30,0x67A026),(0x900679,0x901847),
    (0x7A6DF0,0x7A6DFB),(0x7A6E10,0x7A6E1B),(0x7A9AE0,0x7A9AEB),(0x40FF90,0x40FFED),
    (0x676170,0x6761A6),(0x6FED00,0x6FED28),
    (0x4AA360,0x4AA442),(0x4AA6D0,0x4AA78C),(0x4AAE90,0x4AAF05),(0x4F97C0,0x4F9874),
    (0x6E833C,0x6E83B6),(0x71EAFB,0x71EB61),(0x73C534,0x73C5F1),(0x761C69,0x76225D),
    (0x705E50,0x7060A4),(0x728EE0,0x728F42),(0x71BB17,0x71BCBC),(0x521B70,0x521C05),
    (0x6FDE50,0x6FDF40),(0x67716A,0x6771D0),(0x4FB830,0x4FC060),(0x4A0F60,0x4A1750),
    (0x4CA65E,0x4CADCD),(0x522130,0x5221C0),(0x4BAC8E,0x4BAD30),(0x44ED03,0x44ED7D),(0x4CC623,0x4CCC39),
    (0xAD5DED,0xAD5EA7),(0x54A6E2,0x54A720),(0xB96144,0xB96180),
    (0x912CEB,0x913545),(0xAF438C,0xAF6033),(0xAF754E,0xAF7610),(0xAFA524,0xAFB0A0)
]


def write(path, data):
    """保持可复核的稳定格式。"""
    path.write_text(json.dumps(data,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')


def static_evidence():
    """边界为同一 PE 的静态指令，不用执行游戏或操作用户桌面。"""
    raw,_,_,offset=load_pe(EXE)
    assert sha256(raw).hexdigest()==HASH
    export(EXE,RANGES,OUTPUT/'native.json')
    tables={}
    for table in [0xdf1844,0xdf2044,0xdf2844,0xdf304c,0xdf389c]:
        tables[hex(table)]={hex(i):hex(struct.unpack_from('<I',raw,offset(table+i))[0])
                            for i in [0x104,0x194,0x238,0x23c,0x330,0x490,0x4dc,0x4f8,0x644,0x670,0x698,0x69c,0x798,0x7fc]}
    points={hex(i):struct.unpack_from('<iii',raw,offset(i))
            for i in [0xdd4864,0xdd4870,0xdd4918,0xdd4b68,0xdd4b74,0xdd4c20,0xdd4888,0xdd48d0,0xdd487c,0xdd4b90,0xdd4bd8,0xdd4b80]}
    extras={hex(i):struct.unpack_from('<iiiiii',raw,offset(i)) for i in [0xdd4960,0xdd4c68]}
    write(OUTPUT/'tables.json',dict(sha256=HASH,vtables=tables,positions=points,offsets=extras))


def verify_assets():
    """核对来源与重包的每个 IMG 哈希、脚本摘要及引用数量。"""
    sys.path.insert(0,str(ROOT/'tests'))
    from reference_pvf import Archive
    client=load_sources()['client']
    dest=ROOT/'dnf-client'
    manifest=json.loads((dest/'job-resources.json').read_text(encoding='utf-8'))
    archive=Archive((dest/'Script.pvf').read_bytes())
    actual=set()
    for package in manifest['packages']:
        assert sha256((client/package['source']).read_bytes()).hexdigest()==package['source_sha256']
        data=(dest/package['output']).read_bytes()
        assert sha256(data).hexdigest()==package['sha256']
        for item in package['entries']:
            at=item['offset']
            digest=sha256(data[at:at+item['bytes']]).hexdigest()
            assert digest==item['sha256']
            assert digest in [v['sha256'] for v in manifest['image_candidates'][item['path']]]
            actual.add(item['path'])
    assert actual==set(manifest['image_candidates'])
    for script in manifest['scripts']:
        assert sha256(archive.read(script['path'])).hexdigest()==script['sha256']
    return dict(images=len(actual),packages=len(manifest['packages']),scripts=len(manifest['scripts']))


def probe(package,name,output):
    """通过实际 Rust 解析器和执行器产生逐文件结果。"""
    result=subprocess.run(['cargo','run','--locked','-p',package,'--example',name],
                          cwd=ROOT,stdout=subprocess.PIPE,check=True)
    data=json.loads(result.stdout)
    write(OUTPUT/output,data)
    return data


def reason(message):
    """按第一个阻塞位置归类，保留原始消息供逐文件追溯。"""
    message=re.sub(r'^.*?\.act: (?:\d+: )?', '',message)
    if message.startswith('missing PVF') or 'not found' in message:
        return '引用路径不存在'
    if message.startswith('ANI '):
        return 'ANI 结构诊断'
    return message


def verify():
    """分别记录词法遍历、动作编译和实例运行，避免把空主体当成完整支持。"""
    OUTPUT.mkdir(parents=True,exist_ok=True)
    static_evidence()
    assets=verify_assets()
    inventory=probe('dnf-tools','object_inventory','inventory.json')
    runtime=probe('dnf-game','object_runtime','runtime.json')
    problems={p:v for p,v in runtime['errors'].items() if p.endswith('.obj')}
    counts=Counter(map(reason,problems.values()))
    no_motion=runtime['no_basic_motion']
    assert len(problems)+runtime['advanced']==inventory['files']['obj']
    assert runtime['timer']==[1,0] and runtime['survivors']==[[8752,[250,0,0]]]
    assert runtime['spawned'] and runtime['animated']
    summary=dict(assets=assets,files=inventory['files'],tags={k:len(v) for k,v in inventory['tags'].items()},
                 diagnostics=len(inventory['diagnostics']),programs=runtime['programs'],
                 definitions=runtime['definitions'],advanced=runtime['advanced'],
                 no_basic_motion=len(no_motion),first_errors=dict(counts.most_common()))
    write(OUTPUT/'verification.json',summary)
    if '--docs' in sys.argv:
        lines=['# 当前归档的 OBJ、PTL、ACT 原始标签','',
               '由 tools/job_verification.py --docs 重新生成。次数指脚本词法声明，运行范围见 [对象脚本](objects.md)。']
        for ext in ('obj','ptl','act'):
            lines+=['','## '+ext.upper(),'','| 原拼写 | 次数 |','|---|---:|']
            for key,count in inventory['tags'][ext].items():
                lines.append('| '+chr(96)+(key or '无标签正文').replace('|','\\|')+chr(96)+f' | {count} |')
        dest=ROOT/'docs/pvf-script'
        (dest/'object-tags.md').write_text('\n'.join(lines)+'\n',encoding='utf-8')
        write(dest/'generated/object-gaps.json',dict(summary=summary,diagnostics=inventory['diagnostics'],
              no_basic_motion=no_motion,first_error=problems))
    print(json.dumps({k:v for k,v in summary.items() if k!='first_errors'},ensure_ascii=False))


if __name__=='__main__':
    verify()
