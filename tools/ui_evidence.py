"""固定版本 UI、字体样式及素材挂载的只读静态证据导出。"""
import json
import struct
from exe_disasm import export, load_pe, ROOT
from ui_resources import EXE_HASH, sha, native_strings
from version_manifest import load_sources


def main():
    """导出读取器、15 类消费者、公共文字绘制和字形描边的完整地址区间。"""
    exe=ROOT/"raw-exe/DNF.exe"
    raw,base,_,offset=load_pe(exe)
    if sha(raw)!=EXE_HASH:raise ValueError("EXE version mismatch")
    output=ROOT/"docs/pvf-script/evidence/ui-exe.json"
    ranges=[(0xACDC20,0xACE344),(0xACEB30,0xACEC4D),(0xACF1E0,0xACF240),
            (0xACF350,0xAD0F68),(0xAD1010,0xAD1090),(0xBC49D0,0xBC4A73),
            (0xB97560,0xB97592),(0xB97D60,0xB98050),(0xBC76D0,0xBC7777),
            (0xBA6C90,0xBA72BC),(0xBA74C0,0xBA7770),(0xBA7980,0xBA7C3F),(0xBA7D30,0xBA7D6E),
            (0x40D452,0x40D620),(0xB2E6F0,0xB2E7CA),(0xB2E810,0xB2EB80),
            (0x4404F0,0x4409F0),(0xBB1E90,0xBB1F20),(0xB81D70,0xB81F79),
            (0xB907A0,0xB90810),(0xB91600,0xB91A00)]
    ranges.extend([(0xB90810,0xB909B0),(0xB909B0,0xB90E36)])
    export(exe,ranges,output)
    document=json.loads(output.read_text(encoding="utf-8"))
    controls=[]
    names=["button","image","text","animation","numberset","editbox","vscroll","checkbox",
           "radiobutton","basic button","basic check box","basic combo box","basic list box","text button","time"]
    for i,name in enumerate(names):
        table=0xEC1A28+12*i
        controls.append(dict(type=f"[{name}]",vtable=f"0x{table:08X}",consumer=f"0x{struct.unpack_from('<I',raw,offset(table+4))[0]:08X}"))
    strings={}
    for line in native_strings(exe).decode("cp949").splitlines():
        if '>' in line:
            key,value=line.split('>',1)
            if key.isdigit() and int(key) in (5420,5423):strings[key]=value
    font_ranges=[]
    for i in range(4):
        address=struct.unpack_from('<I',raw,offset(0x107E4E4+i*4))[0]
        family=None
        if address:
            start=end=offset(address)
            while raw[end:end+2]!=b'\0\0':end+=2
            family=raw[start:end].decode('utf-16le')
        first,last=struct.unpack_from('<2I',raw,offset(0xEE5BE8+i*8))
        minimum=struct.unpack_from('<I',raw,offset(0xEE5C08+i*4))[0]
        font_ranges.append(dict(first=first,last=last,family=family,minimum_size=minimum))
    document.update(controls=controls,native_font_names=strings,font_ranges=font_ranges,
                    scope="fixed-EXE static data/control-flow evidence; no original-client execution or pixel equivalence claim")
    client=load_sources()["client"]
    ini=(client/"citris.ini").read_bytes()
    settings=dict(line.split('=',1) for line in ini.decode('utf-8').splitlines() if line.startswith(('Lang=','StringPack=')))
    document["client_font_configuration"]=dict(path="citris.ini",sha256=sha(ini),settings=settings)
    output.write_text(json.dumps(document,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
    bundle=ROOT/"dnf-client/ui-resources.json"
    if bundle.exists():
        (ROOT/"docs/resources/ui-assets.json").write_bytes(bundle.read_bytes())
    print(json.dumps(dict(ranges=len(ranges),controls=len(controls),exe_sha256=EXE_HASH)))


if __name__=="__main__":
    main()
