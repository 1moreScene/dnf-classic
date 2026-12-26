"""独立核对61459第二类事件的本机参考服包和原客户端字段引用，不推导运营开关。"""
from pathlib import Path
import hashlib
import json
import re
import sys
from zipfile import ZipFile
from capstone import Cs,CS_ARCH_X86,CS_MODE_32
from exe_disasm import ROOT,load_pe
sys.path.insert(0,str(ROOT/'tests'))
from reference_noirpera_event2_exe import event_readers
from reference_pvf import Archive
from audit_death_actions import registry

SOURCE=Path.home() / 'Downloads' / '源码' / 'Citris60-Server-src-20261206.zip'
if not SOURCE.is_file():
    SOURCE=SOURCE.parent.parent / SOURCE.name
EXE_SHA='93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a'
TEXT_SUFFIXES={'.cs','.csproj','.etc','.tbl','.ini','.config','.json','.xml','.md','.py','.ps1','.cmd','.c','.cpp','.h','.example'}
PATTERNS={'event_monster2':r'event[ _]?monster[ _]?2','monster_61459':r'(?<!\d)61459(?!\d)|200万大奖',
    'event_monster':r'event[ _]?monster(?![ _]?2)'}


def server_package():
    """只读取原包元数据和代码/配置；账号、数据库、存档均不读取或改写。"""
    files=[];hits={key:{} for key in PATTERNS};decoded=0
    with ZipFile(SOURCE) as archive:
        for entry in sorted(archive.infolist(),key=lambda i:i.filename):
            if entry.is_dir():continue
            raw=archive.read(entry);suffix=Path(entry.filename).suffix.lower()
            files.append(dict(path=entry.filename,bytes=len(raw),sha256=hashlib.sha256(raw).hexdigest(),managed_candidate=suffix in {'.dll','.exe'}))
            if suffix not in TEXT_SUFFIXES:continue
            try:text=raw.decode('utf-8-sig')
            except UnicodeDecodeError:
                try:text=raw.decode('cp949')
                except UnicodeDecodeError:continue
            decoded+=1
            for key,pattern in PATTERNS.items():
                rows=[dict(line=n,text=line.strip()) for n,line in enumerate(text.splitlines(),1) if re.search(pattern,line,re.I)]
                if rows:hits[key][entry.filename]=rows
    return dict(path=SOURCE.name,sha256=hashlib.sha256(SOURCE.read_bytes()).hexdigest(),files=files,
        decoded_text_files=decoded,hits=hits,scope='原包所有文件元数据及指定文本后缀全文；缺少DLL/EXE不能推断其他发行包或官方服务器实现不存在。')


def native_fields():
    """扫描原PE可执行节内指令的字段引用；相同偏移可能属于别类，须另追对象流。"""
    raw,base,sections,offset=load_pe(ROOT/'raw-exe/DNF.exe');digest=hashlib.sha256(raw).hexdigest();assert digest==EXE_SHA
    fields={f'{v:X}':[] for v in (0x418,0x41C,0x420,0x424,0x434,0x438,0x43C,0x440)}
    engine=Cs(CS_ARCH_X86,CS_MODE_32);engine.skipdata=True
    for name,virtual,rva,size,fileoff in sections:
        if name.rstrip(b'\0')!=b'.text':continue
        for address,length,mnemonic,operands in engine.disasm_lite(raw[fileoff:fileoff+size],base+rva):
            for key in fields:
                if re.search(r'\[[^\]]*\b0x'+key.lower()+r'\b[^\]]*\]',operands):
                    fields[key].append(dict(address=f'{address:08X}',mnemonic=mnemonic,operands=operands))
    return dict(exe_sha256=digest,fields=fields,
        scope='只读.text线性反汇编；未把同偏移当作同一DGN字段，也未将未检出运行时追踪视为无触发链。')


def candidate_checks():
    """保存同偏移候选的原标签、日志和控制表类型，避免把别类成员连成第二类触发链。"""
    raw,_,_,offset=load_pe(ROOT/'raw-exe/DNF.exe');engine=Cs(CS_ARCH_X86,CS_MODE_32)
    ranges=[]
    for start,end in ((0x8AB248,0x8AB2C4),(0x919A4A,0x919A87),(0xA11680,0xA1170A),
        (0xA1E02C,0xA1E06C),(0xAA1A30,0xAA1A6D),(0xB3D38F,0xB3D3B3)):
        code=raw[offset(start):offset(end)]
        ranges.append(dict(start=f'{start:08X}',end=f'{end:08X}',sha256=hashlib.sha256(code).hexdigest(),
            instructions=[dict(address=f'{a:08X}',mnemonic=m,operands=p) for a,n,m,p in engine.disasm_lite(code,start)]))
    strings={}
    for address in (0xE8CB10,0xEA1B58,0xEB7388,0xEB7480,0xEB7DC0):
        begin=end=offset(address)
        while raw[end:end+2]!=b'\0\0':end+=2
        strings[f'{address:08X}']=raw[begin:end].decode('utf-16le')
    return dict(ranges=ranges,strings=strings,scope='候选的局部直接指令及其原文字；只排除具体同偏移混淆，不声称全局无触发。')


def collect():
    """组合独立来源审计和原字段静态引用，保持未证实的自动生成条件为空。"""
    # 原始函数范围固定于本版本，直接从 EXE 重算摘要，不依赖未入库的反汇编缓存。
    ranges={start:dict(start=start,end=end) for start,end in (
        ('008ab5c0','008addfe'), ('008af910','008af992'), ('008aead0','008aeb01'),
        ('0049c840','0049d23b'), ('008b4570','008b4ff7'))}
    raw,_,_,offset=load_pe(ROOT/'raw-exe/DNF.exe')
    original_ranges={name:dict(start=value['start'],end=value['end'],sha256=hashlib.sha256(raw[offset(int(value['start'],16)):offset(int(value['end'],16))]).hexdigest()) for name,value in ranges.items()}
    pvf=Archive.open(ROOT/'dnf-client/Script.pvf');dgn=registry(pvf,'dungeon')[1502];mob=registry(pvf,'monster')[61459]
    declaration=dict(pvf_sha256=hashlib.sha256(pvf.data).hexdigest(),dgn_path=dgn,dgn_sha256=hashlib.sha256(pvf.read(dgn)).hexdigest(),
        values=[int(v) for v in re.search(r'\[event monster2\](.*?)\[/event monster2\]',pvf.read(dgn).decode('cp949'),re.S)[1].split()],
        mob_path=mob,mob_sha256=hashlib.sha256(pvf.read(mob)).hexdigest())
    return dict(server_package=server_package(),native=native_fields(),candidate_checks=candidate_checks(),declaration=declaration,
        original_readers=event_readers(),ranges=original_ranges,automatic_creation_verified=False)


def main():
    """原子保存专题证据，仅输出计数，不输出配置或账号数据。"""
    result=collect();path=ROOT/'docs/pvf-script/evidence/noirpera-event2.json';temporary=path.with_suffix('.json.tmp')
    temporary.write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n');temporary.replace(path)
    print(dict(files=len(result['server_package']['files']),text_files=result['server_package']['decoded_text_files'],
        assemblies=sum(f['managed_candidate'] for f in result['server_package']['files']),
        hits={k:len(v) for k,v in result['server_package']['hits'].items()},
        fields={k:len(v) for k,v in result['native']['fields'].items()}))


if __name__=='__main__':main()
