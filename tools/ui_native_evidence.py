"""复核固定 EXE 中原生控件 RTTI、页签构造、切换、绘制及析构链。"""
from __future__ import annotations
import argparse
import hashlib
import json
import re
import struct
import tempfile
from pathlib import Path
from exe_disasm import ROOT, export, load_pe
from ui_resources import EXE_HASH

RANGES=[(0x967F30,0x9681B0),(0xBC12D0,0xBC1A94),(0x965040,0x9650D0),(0x965100,0x965210),
        (0x98F480,0x98F4DC),(0x963E27,0x963FE5),(0x98EA30,0x98EA50),(0xBC9630,0xBC968B)]


def discover(raw,base,sections,offset):
    """通过完整对象定位器和基类表枚举 nengine 的 IControl 派生类，不只查找类名字符串。"""
    def address(position):
        """把真实文件位置还原为固定 EXE 的虚拟地址。"""
        for _,_,rva,size,start in sections:
            if start<=position<start+size:return base+rva+position-start
        raise ValueError('file offset outside PE sections')
    def integers(va,count):
        """读取有边界检查的小端 RTTI 地址字段。"""
        return struct.unpack_from('<'+str(count)+'I',raw,offset(va))
    result=[]
    for match in re.finditer(rb'\.\?AV[^\0]{1,180}@nengine@@\0',raw):
        descriptor=address(match.start())-8;name=match.group()[:-1].decode('ascii');at=0
        while (at:=raw.find(struct.pack('<I',descriptor),at))>=0:
            reference=address(at);at+=4
            try:
                signature,displacement,constructor_displacement,kind,hierarchy=integers(reference-12,5)
                if signature or displacement>65535 or constructor_displacement>65535 or kind!=descriptor:continue
                hs,attributes,count,array=integers(hierarchy,4)
                if hs or not 1<=count<=64:continue
                bases=[]
                for record in integers(array,count):
                    base_descriptor=integers(record,1)[0];start=offset(base_descriptor)+8
                    bases.append(raw[start:raw.index(0,start)].decode('ascii'))
                if '.?AVIControl@nengine@@' not in bases:continue
                for table in re.finditer(re.escape(struct.pack('<I',reference-12)),raw):
                    va=address(table.start())+4;methods=integers(va,10)
                    if not all(0x401000<=value<0xD00000 for value in methods):continue
                    result.append(dict(name=name,type_descriptor=hex(descriptor),complete_object_locator=hex(reference-12),
                                       class_hierarchy=hex(hierarchy),attributes=attributes,bases=bases,vtable=hex(va),
                                       methods=[dict(offset=i*4,target=hex(value)) for i,value in enumerate(methods)]))
            except (ValueError,struct.error,UnicodeError):continue
    return sorted(result,key=lambda item:item['name'])


def produce(destination):
    """生成原生类清单和完整声明地址区间，范围之外的类只证明存在及继承关系。"""
    exe=ROOT/'raw-exe/DNF.exe';raw,base,sections,offset=load_pe(exe)
    if hashlib.sha256(raw).hexdigest()!=EXE_HASH:raise ValueError('EXE version mismatch')
    export(exe,RANGES,destination)
    # 无操作数指令不保留列对齐尾空格，使新增证据也满足仓库差异检查。
    text=destination.with_suffix('.txt')
    text.write_text('\n'.join(line.rstrip() for line in text.read_text(encoding='utf-8').splitlines())+'\n',encoding='utf-8')
    document=json.loads(destination.read_text(encoding='utf-8'))
    document.update(scope='Fixed-version static RTTI inventory plus CNTab/CNTabGroup consumers; not a claim that every native class is implemented',
                    native_control_classes=discover(raw,base,sections,offset),
                    notes=['The 15 .ui factory strings are not an inventory of all native controls.',
                           'CNTab inherits CNButton; CNTabGroup inherits IControl and stores tab pointers at +0x74..+0x78 and selection at +0x80.',
                           'BC1630 saves each bound control visibility on hiding and restores it on showing; +0x89 stores tab selection.',
                           'BC1880 changes selected index and calls BC1630 for every tab; BC16B0 uses common button activation state.',
                           'BC1790 translates tabs relative to the first header. BC18E0 controls group visibility.',
                           'BC19D0 deletes owned tabs; 968020 frees the tab binding vector. Rust page-control ownership is explicit in the API documentation.'])
    document['notes'].append('98F49E loads preload image 70 into window+0x68; both 963EDD/963EEA and 963F91/963F9E use CNTab frames 29,30,31 from that same field. The unused legacy InventoryTab image is excluded based on user version knowledge; static references alone do not prove gameplay reachability.')
    document['notes'].append('At this constructor, 963F12/963F1D and 963FC3/963FCE position both headers at parent y+15 and parent x+2/x+61 through BC9630. Helpers 98EA30/98EA40 read the parent control x/y fields. The 59-pixel stride overlaps the 60-pixel WindowCommon header canvases by one pixel; this is evidence for this caller, not an automatic layout rule inside CNTabGroup.')
    destination.write_text(json.dumps(document,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')


def main():
    """重新生成证据或严格逐字节比对已提交记录，不运行原客户端。"""
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--check',action='store_true');args=parser.parse_args()
    destination=ROOT/'docs/pvf-script/evidence/ui-native-exe.json'
    if args.check:
        with tempfile.TemporaryDirectory() as folder:
            actual=Path(folder)/destination.name;produce(actual)
            for suffix in ('.json','.txt'):
                if actual.with_suffix(suffix).read_bytes()!=destination.with_suffix(suffix).read_bytes():raise ValueError('native UI evidence differs')
    else:produce(destination)
    document=json.loads(destination.read_text(encoding='utf-8'))
    print(json.dumps(dict(classes=len(document['native_control_classes']),ranges=len(document['ranges']),checked=args.check)))


if __name__=='__main__':main()
