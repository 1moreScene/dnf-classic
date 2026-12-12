"""从本机 Citris.dll 的原始中文编号资源生成客户端语言素材，不执行 DLL。"""
from __future__ import annotations
import argparse
import hashlib
import json
from pathlib import Path
import struct
from exe_disasm import ROOT, load_pe
from ui_resources import write_exact
from version_manifest import load_sources

DLL_HASH='786ed3eabc78401218dc83d20aa408fcba632b549e56cd857df611e2e9e19023'


def resource(path,kind,number):
    """遍历 PE32 资源目录，严格选取一个类型、编号和语言组合。"""
    raw,base,_,offset=load_pe(path)
    pe=struct.unpack_from('<I',raw,60)[0]
    root=offset(base+struct.unpack_from('<I',raw,pe+24+96+16)[0])
    matches=[]
    def visit(at,trail):
        """有界读取资源目录节点，绝不把资源当作可执行代码。"""
        if len(trail)>3:
            raise ValueError('resource tree exceeds expected depth')
        named,ids=struct.unpack_from('<HH',raw,root+at+12)
        for i in range(named+ids):
            name,target=struct.unpack_from('<II',raw,root+at+16+8*i)
            if name&0x80000000:
                start=root+(name&0x7fffffff)
                length=struct.unpack_from('<H',raw,start)[0]
                name=raw[start+2:start+2+length*2].decode('utf-16le')
            current=trail+[name]
            if target&0x80000000:
                visit(target&0x7fffffff,current)
            elif current[:2]==[kind,number]:
                address,size=struct.unpack_from('<II',raw,root+target)
                start=offset(base+address)
                body=raw[start:start+size]
                if len(body)!=size:
                    raise ValueError('truncated resource')
                matches.append((current,body))
    visit(0,[])
    if len(matches)!=1:
        raise ValueError('resource absent or ambiguous')
    return matches[0]


def decompress(raw):
    """按 DLL 0x6710CF79 的 LZ5S 头和格式 2 参数独立解码 LZNT1。"""
    if raw[:4]!=b'LZ5S' or len(raw)<10:
        raise ValueError('unsupported language resource header')
    expected=struct.unpack_from('<I',raw,4)[0]
    if not 0<expected<=0x800000:
        raise ValueError('invalid decompressed size')
    at=8
    output=bytearray()
    while at<len(raw):
        if at+2>len(raw):
            raise ValueError('truncated chunk header')
        header=struct.unpack_from('<H',raw,at)[0]
        at+=2
        end=at+(header&0xfff)+1
        if header&0x7000!=0x3000 or end>len(raw):
            raise ValueError('invalid LZNT1 chunk')
        start=len(output)
        if not header&0x8000:
            output.extend(raw[at:end])
            at=end
        else:
            while at<end:
                flags=raw[at]
                at+=1
                for bit in range(8):
                    if at>=end:
                        break
                    if flags&(1<<bit):
                        if at+2>end:
                            raise ValueError('truncated back reference')
                        token=struct.unpack_from('<H',raw,at)[0]
                        at+=2
                        mask,shift=0xfff,12
                        position=len(output)-start-1
                        while position>=16:
                            mask>>=1
                            shift-=1
                            position>>=1
                        length,distance=(token&mask)+3,(token>>shift)+1
                        if distance>len(output)-start or len(output)-start+length>4096:
                            raise ValueError('LZNT1 reference outside chunk')
                        for _ in range(length):
                            output.append(output[-distance])
                    else:
                        output.append(raw[at])
                        at+=1
                    if len(output)>expected:
                        raise ValueError('language output exceeds declared size')
        if len(output)-start>4096:
            raise ValueError('oversized LZNT1 chunk')
    if len(output)!=expected:
        raise ValueError('language output length mismatch')
    return bytes(output)


def produce(client):
    """固定源 DLL 哈希，保留中文原文、编号和换行，不生成翻译或修改来源。"""
    dll=client/'Citris.dll'
    if hashlib.sha256(dll.read_bytes()).hexdigest()!=DLL_HASH:
        raise ValueError('Citris.dll version mismatch')
    identity,packed=resource(dll,10,203)
    raw=decompress(packed)
    text=raw.decode('gbk')
    ids={int(n):v for line in text.splitlines() if '>' in line for n,v in [line.split('>',1)] if n.isdecimal()}
    if not all(i in ids for i in [1244,21080,21400,21401]):
        raise ValueError('required numbered strings missing')
    report=dict(schema_version=1,packages=[],files=[dict(path='native/ui-numbered-zh.str',sha256=hashlib.sha256(raw).hexdigest(),encoding='gbk')],source=dict(path='Citris.dll',sha256=DLL_HASH,resource=identity,packed_sha256=hashlib.sha256(packed).hexdigest(),packed_bytes=len(packed),unpacked_bytes=len(raw)),strings=len(ids))
    return raw,report


def main():
    """只写入新的语言素材，检查模式逐字节比较现有文件。"""
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output',type=Path,default=ROOT/'dnf-client')
    parser.add_argument('--check',action='store_true')
    args=parser.parse_args()
    raw,report=produce(load_sources()['client'])
    files=[(args.output/'native/ui-numbered-zh.str',raw),(args.output/'character-language.json',(json.dumps(report,ensure_ascii=False,indent=2)+'\n').encode('utf-8'))]
    for path,body in files:
        if args.check:
            if path.read_bytes()!=body:
                raise ValueError(f'language resource differs: {path}')
        else:
            write_exact(path,body)
    print(json.dumps(dict(strings=report['strings'],bytes=len(raw),checked=args.check)))


if __name__=='__main__':
    main()
