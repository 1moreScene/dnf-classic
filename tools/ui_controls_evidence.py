"""导出固定 EXE 的控件生命周期、公共数字、列表、编辑、滚动和动画消费者。"""
from __future__ import annotations
import argparse
import hashlib
import json
import re
import struct
import tempfile
from pathlib import Path
from exe_disasm import ROOT,export,load_pe
from ui_resources import EXE_HASH

RANGES=[(0xACDC20,0xACE344),(0xACEB30,0xACEE80),(0xACF350,0xAD1848),
        (0x551590,0x5516C0),(0xBC9420,0xBC9AD0),
        (0xBC4800,0xBC4CA9),(0xBB6900,0xBB7110),(0x483510,0x48356C),
        (0xB907A0,0xB91A00),(0xB91F30,0xB95110),
        (0xBBA670,0xBBAA90),(0xBC5700,0xBC5A87),(0x9672A0,0x96736C),
        (0x985320,0x9853DC),(0xBA2730,0xBA4000),(0x981ED0,0x981F20),(0xBBD200,0xBBE150),
        (0xADE260,0xADE3E0),(0xADA280,0xADA6E0),(0xADA970,0xADAE90),(0xAD6AF0,0xAD6EF8),
        (0xAD9230,0xAD94A0),(0xAE0AA0,0xAE0B80),(0x4D9A80,0x4D9B10),
        (0xBA9E40,0xBA9EE4),(0xBC5EE0,0xBC605D),
        (0xBCC640,0xBCE3B0),(0xCA2BC6,0xCA2C20)]


def imports(raw,base,offset):
    """读取 PE 导入名及其 IAT 地址，便于复核输入法、剪贴板与公共时钟引用。"""
    pe=struct.unpack_from('<I',raw,0x3c)[0]
    directory=struct.unpack_from('<I',raw,pe+24+104)[0]
    names={}
    for i in range(200):
        original,stamp,forward,name,first=struct.unpack_from('<5I',raw,offset(base+directory+i*20))
        if not any((original,stamp,forward,name,first)):break
        for j in range(3000):
            value=struct.unpack_from('<I',raw,offset(base+(original or first)+j*4))[0]
            if not value:break
            if value&0x80000000:continue
            at=offset(base+value)+2
            names[base+first+j*4]=raw[at:raw.index(0,at)].decode('ascii')
    return names


def produce(destination):
    """对声明的完整区间导出字节摘要、指令及消费者方法表，不执行原程序。"""
    exe=ROOT/'raw-exe/DNF.exe';raw,base,sections,offset=load_pe(exe)
    if hashlib.sha256(raw).hexdigest()!=EXE_HASH:raise ValueError('EXE version mismatch')
    export(exe,RANGES,destination)
    document=json.loads(destination.read_text(encoding='utf-8'))
    names=imports(raw,base,offset)
    referenced=[]
    thunks={}
    for _,_,rva,size,position in sections:
        block=raw[position:position+size];at=0
        while (at:=block.find(b'\xff\x25',at))>=0:
            if at+6>len(block):break
            address=struct.unpack_from('<I',block,at+2)[0]
            if address in names:thunks[base+rva+at]=(address,names[address])
            at+=6
    for block in document['ranges']:
        for instruction in block['instructions']:
            for token in re.findall(r'0x[0-9a-f]+',instruction['operands']):
                address=int(token,16)
                if address in names:referenced.append(dict(va=instruction['va'],iat=hex(address),name=names[address]))
                if instruction['mnemonic']=='call' and address in thunks:
                    iat,name=thunks[address];referenced.append(dict(va=instruction['va'],iat=hex(iat),name=name,thunk=hex(address)))
    tables={}
    for name,address,count in [('animation',0xEC1E2C,10),('numberset',0xEC1E58,10),('editbox',0xEC1E84,16),
                               ('list box',0xEE4400,11),('combo box',0xEAE020,11),('open list box',0xEC1EC8,11),('vscroll',0xEAE370,12),('scroll thumb',0xEAE3A8,13),('time',0xEC1EF8,10)]:
        tables[name]=dict(va=hex(address),methods=[dict(offset=i*4,target=hex(struct.unpack_from('<I',raw,offset(address)+i*4)[0])) for i in range(count)])
    document.update(scope='Fixed-version static control/data-flow evidence; no original-client execution or networking equivalence claim',
                    method_tables=tables,import_references=referenced,
                    blend_factors=[dict(mode=mode,source=source,destination=target) for mode,source,target in [(0,5,6),(1,9,5),(2,5,2),(3,4,6),(4,10,1)]],
                    notes=['D3D source/destination factors read at 0xBC5F20; mode 5 uses texture-stage constant color.',
                           'time draw slot is 0xBC4B50; update slot is 0x9A00B0 (ret), so no implicit countdown.',
                           'UI animation calls 0xADABE0 then 0xAD9230; frame advance is 0xADA970 and interpolation 0xAD6AF0.',
                           'LOOP END payload is a repeat count at frame+0x7C; frame+0x78 stores the preceding LOOP START index.',
                           'B930B4 places the without-edit combo arrow at x+width-frame.canvas_width, y+2; the editable branch has no arrow child.',
                           'B92070 draws the without-edit combo border at (x,y+1), middle x+2..width-3, right x+width-2; text at (x+6,y+5).',
                           'BBA830/BC5970 store track, normal thumb and optional hover thumb; these are not three vertically joined skin pieces.',
                           'Basic list factory AD1410 calls B93C20 (CNComboBoxOpen); its draw slot B93730 is empty. Both it and B92F60 (CNComboBoxEx) create B93480/B93E50 (CNComboDownList), whose draw slot is B94B70.',
                           'B946A0 initializes the first item at relative (1,3) and advances later items by 16 pixels vertically. B94C8B..B94E41 draws WindowCommon 118 for normal rows and 119/120/121 for states 1/2; it does not call the Popup nine-piece helper B93F50.',
                           'B93E50 subtracts 8 from internal width when a scrollbar is configured; B94B70 restores 8 without overflow or uses internal width minus 1 with overflow. B94342/B943F5 derive matching row hit coordinates from stored item offsets.',
                           'B94F9B/B94FF0 draw item text at relative item offsets plus (5,4) for the black shadow and (5,3) for the foreground. AD080F..AD082C supplies default RGBA byte colors DDC593FF/FFFFB8FF/FFFFB8FF/8C8C8CFF.',
                           'B9316C..B9317D places the without-edit dropdown at y+arrow canvas height, independently of the arrow child y+2.'])
    destination.write_text(json.dumps(document,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')


def main():
    """生成证据或与固定文档逐字节比较，差异时不自动改写基准。"""
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--check',action='store_true');args=parser.parse_args()
    target=ROOT/'docs/pvf-script/evidence/ui-controls-exe.json'
    if args.check:
        with tempfile.TemporaryDirectory() as folder:
            output=Path(folder)/target.name;produce(output)
            for suffix in ('.json','.txt'):
                if output.with_suffix(suffix).read_bytes()!=target.with_suffix(suffix).read_bytes():raise ValueError(f'UI control evidence differs: {suffix}')
    else:produce(target)
    print(json.dumps(dict(ranges=len(RANGES),exe_sha256=EXE_HASH,checked=args.check)))


if __name__=='__main__':main()
