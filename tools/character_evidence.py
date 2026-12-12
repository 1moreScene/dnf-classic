"""重建角色页面、外观分层与角色协议的固定版本静态证据。"""
from __future__ import annotations
import argparse
import hashlib
import json
from pathlib import Path
import struct
import tempfile
from exe_disasm import ROOT,export,load_pe
from ui_resources import EXE_HASH

RANGES=[
    (0x4404E8,0x440510),
    (0xB118B0,0xB11D20),(0xB11D20,0xB11EC0),(0xB11EC0,0xB12010),
    (0xB122B0,0xB126B0),(0xB129D0,0xB12B80),(0xB12CB0,0xB13290),
    (0xB13360,0xB142C0),(0xB142C0,0xB15160),(0xB15840,0xB16BC2),
    (0x985320,0x9853D0),(0xBA2730,0xBA27C0),
    (0x8DC345,0x8DC534),(0x8DDA80,0x8DDAE0),
    (0x8DCB34,0x8DCBF4),(0x907CCA,0x907CF3),
    (0x94E360,0x94E38B),(0x991800,0x99189C),
    (0x408E10,0x409150),(0x4B3CA0,0x4B42C0),(0x4B7DD0,0x4B8260),
    (0x4B89C0,0x4B8D00),(0x4B9F20,0x4BA000),(0x4DBD90,0x4DBE80),
    (0xAD9230,0xAD98B0),(0xADE670,0xADE730),(0x8B7400,0x8B78C0),
]
SERVER_FILES=[
    'Handlers/Core/CharacterHandlers.cs','Handlers/Core/AccountHandlers.cs',
    'Data/Character/CharacterStore.Records.cs','Data/Character/CharacterStore.Delete.cs',
    'Proto/Core/WireCodec.cs','Proto/Core/CitrisCompat.cs','Proto/Core/RequestPackets.cs',
    'Rules/World/WorldAndPvpPackets.cs',
]


def produce(destination):
    """绑定 EXE 哈希和逐字节保存的参考服务端，不把静态数据称为动态官方验收。"""
    exe=ROOT/'raw-exe/DNF.exe'
    raw,_,_,offset=load_pe(exe)
    if hashlib.sha256(raw).hexdigest()!=EXE_HASH:
        raise ValueError('EXE version differs')
    export(exe,RANGES,destination)
    text=destination.with_suffix('.txt')
    text.write_text('\n'.join(line.rstrip() for line in text.read_text(encoding='utf-8').splitlines())+'\n',encoding='utf-8')
    report=json.loads(destination.read_text(encoding='utf-8'))
    report['scope']='Fixed Citris EXE: page constructors/drawing/input/ownership, equipment layer parsing/composition/ANI consumer; local reference server character protocol. Static evidence; no original client runtime comparison.'
    sources=[]
    for name in SERVER_FILES:
        path='src/Citris60.Server/'+name
        source=(ROOT/'references/Citris60-Server'/path).read_bytes()
        sources.append(dict(path=path,sha256=hashlib.sha256(source).hexdigest(),bytes=len(source)))
    report['server_sources']=sources
    rest=raw[offset(0xE966B8):offset(0xE966B8)+28]
    getter=struct.unpack_from('<I',raw,offset(0xD0A8C4+0x1A0))[0]
    locator=struct.unpack_from('<I',raw,offset(0xD0A8C4-4))[0]
    type_address=struct.unpack_from('<5I',raw,offset(locator))[3]
    type_name=raw[offset(type_address)+8:offset(type_address)+128].split(b'\0',1)[0].decode('ascii')
    if rest!='[rest motion]\0'.encode('utf-16le') or getter!=0x408FF0 or type_name!='.?AVCNRDVirtualCharacter@@':
        raise ValueError('preview motion tag or virtual getter differs')
    report['preview_motion']=dict(tag_va='0x00E966B8',tag=rest.decode('utf-16le').rstrip('\0'),bytes_hex=rest.hex(),
                                vtable='0x00D0A8C4',slot='0x1A0',getter=f'0x{getter:08X}',
                                rtti_locator=f'0x{locator:08X}',type_descriptor=f'0x{type_address:08X}',type_name=type_name)
    report['confirmed_scope']=[
        'B159D0 creates both page roots and shared WindowCommon controls; B16215 orders jobs 0,1,2,5,3,4 with 96-pixel stride.',
        'B16215 assigns four consecutive portrait states; Ghost Knight uses frames 13/14/15/16, where frame 16 is disabled. Only the other five jobs are disabled by the first-release requirement.',
        'B13360 calls B118B0(56,53,44,28,255); B118B0 uses 11-pixel corners, 12-pixel column stride and 13-pixel row stride. Visible border includes transparent corner pixels.',
        'B13360 uses four columns with stride 129, rows 184, circle frames 11/12, avatar anchor x=118+129*column and y=185+184*row; AD9230 consumes the composed animation.',
        'B11D20 draws NewCreateCharacter 0/1/7, common panel (300,108,24,19,255), image 43 at (299,184), image 37 at (303,110).',
        'B11B00 draws two additive SelectCharacterEffect beams over a 6000 ms triangular cycle, x 270..283 / 290..277 and alpha 128..182 / 182..255. The common selection ANI has twelve 120 ms frames with alpha 128 and graphic effect 2.',
        '4404E8 preloads SelectCharacter at index 0 and CreateCharacter at index 1. B148D0 uses CreateCharacter frame 21 for the name dialog before CREATE; the editor is transparent at (235,322), width 183, with short common buttons.',
        'B148D0 shows the name input before CREATE command 5; B12DB0 sends SELECT command 4 and prevents duplicate selection; B12CB0 frees owned avatar and roster vectors.',
        '985320 delegates name input parameters 12,183 to BA2730; 70 is capacity and 74 is text width. UI uses 12 UTF-16 units and a bounded visible input area.',
        'CNEdit caret uses the same font vertical-bar glyph at text-prefix width minus one (BA33BE/BA3418); version-bound caret bytes and the complete draw range are retained in docs/pvf-script/evidence/ui-edit-skin-exe.json. The Rust empty caret had been clipped at the text origin.',
        '94E360 checks the active owner at manager+1A38 with owner type 2; 99188B..991896 gates window input through it. The Rust scene restricts modal hit testing and Tab focus without changing the underlying disabled states; this does not implement the complete native window manager.',
        'B16180/B161A7/B161B0/B161B7 configure centered, 120-pixel, one-line outlined character labels. B13E88/B13ED2 supply COLORREF FF94B9D1, interpreted as RGB D1/B9/94.',
        '8DC345 reads layer variation priority, folder; include [LAYER] stores the override and waiting motion formats folder into the template. 8DDA93 reads both variation integers.',
        '907CCA matches the exact UTF-16 [rest motion] tag and stores its path at job record+C10. 4B3DB9..4B3E32 loads this path through ADE4D0 into preview actor+1EC. Vtable D0A8C4+1A0 points to 408FF0, returning actor+1EC; B13360 draws this getter result through ADABE0/AD9230.',
        '8DCB34 reads the same [rest motion] declaration for equipment LAY paths, formats the layer folder, and stores the motion alongside the other declarations. 4B7DD0 composes the corresponding equipment animation onto actor+1EC using the shared frame timing and ordered attachment helpers.',
        '4B9F20 applies character and equipment rows through shared virtual methods; 4B89C0 resolves equipment, 4B7DD0 constructs layer animations and calls ADE670.',
        'ADE670 inserts layers in nondecreasing signed priority order, records parent and ownership. AD9230 draws negative attached layers, the base image, then the remaining attached layers. Root priority is zero.',
        '4DBD90 copies the base frame timing fields to matching equipment frames. Rest timing is read from the editable PVF; the current body delays are 600,150,150,150 ms. Equipment timing follows the body and must not assume equal frame durations.',
        'Reference backend uses native 13-byte command headers and AES-ECB, 7-byte server headers and rotate/XOR bodies, with four zero slack bytes on notifications. Native USERINFO roster adaptation removes one name terminator and five extension bytes.',
        'Reference backend has server-owned roster index maps, 16 persistent slots, unique character names, name confirmation on deletion and character leases on selection.',
    ]
    report['limitations']=[
        'The cleaned local EXE is version-bound evidence, not proof of an unmodified original release.',
        'No original-client runtime or original server acceptance was performed; the screenshot comparison and independent Python tests cover only their declared regions and scenarios.',
        'This evidence covers default swordman character-selection Rest composition; stationary town reuse and own-player labels/ring are documented separately in town-exe.json. Gameplay hitboxes, damage, equipment changes in town and other jobs remain outside this page implementation.',
        'Town entry now uses the separate town session implementation. The tutorial synchronization chain is not implemented.',
        'The project preserves all LAY motion declarations but this page plays only rest motion; complete economic/combat semantics of EQU and CHR are not claimed.',
        'The literal slang words and skip-character rules are read from this PVF. Full native tokenizer case/locale behavior has not been dynamically compared.',
    ]
    destination.write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')


def main():
    """生成证据或在独立临时目录逐字节核对正式记录。"""
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check',action='store_true')
    args=parser.parse_args()
    destination=ROOT/'docs/resources/evidence/character-pages-exe.json'
    if args.check:
        with tempfile.TemporaryDirectory(prefix='character-evidence-') as folder:
            actual=Path(folder)/destination.name
            produce(actual)
            for suffix in ['.json','.txt']:
                if actual.with_suffix(suffix).read_bytes()!=destination.with_suffix(suffix).read_bytes():
                    raise ValueError('character evidence differs')
    else:
        produce(destination)
    print(json.dumps(dict(ranges=len(RANGES),reference_files=len(SERVER_FILES),checked=args.check)))


if __name__=='__main__':
    main()
