"""重建公共消息窗口、编号文案及频道提示数据流的固定版本证据。"""
import argparse
import hashlib
import json
from pathlib import Path
import tempfile
from exe_disasm import ROOT,export
from ui_resources import EXE_HASH
from client_language import DLL_HASH,produce as language
from version_manifest import load_sources

RANGES=[(0x995E90,0x995F80),(0x9967D0,0x9968B0),(0x994CF0,0x994DE0),
        (0x990750,0x990BE0),(0x990DD0,0x9911F0),(0x9911F0,0x991B60),
        (0x991B60,0x991E10),(0x966FE0,0x967120),(0x98FDE0,0x9906B0),
        (0xA20530,0xA206A0),(0xA1A8D0,0xA1A9D0),(0xBC1FD0,0xBC240A),
        (0xBC2930,0xBC2A90),(0xBC2B50,0xBC2FE0),
        (0xB15160,0xB15490),(0xB16080,0xB16132),(0xB2E6F0,0xB2E810),(0xB2EB90,0xB2EDF0)]


def produce(folder):
    """固定两个本地二进制哈希，保存调用、几何参数、原始语言资源及未验证边界。"""
    exe=ROOT/'raw-exe/DNF.exe'
    if hashlib.sha256(exe.read_bytes()).hexdigest()!=EXE_HASH:
        raise ValueError('EXE version differs')
    dll=load_sources()['client']/'Citris.dll'
    if hashlib.sha256(dll.read_bytes()).hexdigest()!=DLL_HASH:
        raise ValueError('DLL version differs')
    raw,manifest=language(load_sources()['client'])
    entries=dict(line.split('>',1) for line in raw.decode('gbk').splitlines() if '>' in line)
    destination=folder/'notice-exe.json'
    export(exe,RANGES,destination)
    report=json.loads(destination.read_text(encoding='utf-8'))
    report['language_source']=manifest
    report['numbered_strings']={key:entries[key] for key in ['147','1244','21080','21285','21286','21287','21288','21289','21400','21401']}
    report['confirmed_scope']=[
        '995E90 -> 994CF0 -> 9911F0 creates the owned root, text box and close button; 991B60 creates the confirmation button; 991640 and 966FE0 release owned controls and buffers.',
        'A20540 sets text width 144 and maximum UTF-16 buffer 2048. A205D0 sets 14 columns and rows=(line count+4), then centers the body in 640x480.',
        '990880 -> 98FEC0 type 0 draws WindowCommon 97..105 around body origin (-11,-11), title 94..96 at (-12,-25), focus overlay 106..108 with additive blending. 991360 places close frames 42..45 at body x+width-7,y-15.',
        '991B60 type 0 uses common frames 12..15. 990FC0 centers enabled short buttons using (width-count*57+1)/2 and y+height-23. 991800 and A20590 consume activation and close the message window.',
        '990F10 creates a text box at body (+10,+18). BC2DE0 writes line spacing at internal +50, not alignment. BC1FD0 draws lines at font height+spacing, with +6C alignment 0=left,1=center,2=right. Popup body uses default left alignment.',
        'B2EB90 loads numbered strings from FILE/115 via B2E6F0, whose resource bytes are XOR BD. The local Citris.dll language resource 10/203/1033 supplies GBK Chinese replacements with the same numeric IDs.',
        'B15160 queries channel recommendation data via 8A5040. Missing record or [none] leaves text empty. Otherwise it uses tag-specific entries or formats numbered string 1244 with record field +40. B16080..B16132 configures a centered two-line shadowed text box at (403,10).',
    ]
    report['limitations']=[
        'Fixed local EXE and DLL static evidence, not proof of an unmodified release or a running original-client visual comparison.',
        'Only the type-0 popup-message layout is exposed by the new common helper. This is not complete CNWindow/CNTextBox support, dragging, rich text, all dialog subclasses or sound-device playback.',
        'The current Rust role service supplies no channel recommendation or bonus data. The empty official branch is used; ChannelScript.pvf parsing and bonus settlement are not implemented.',
        'Error-number mappings of the Rust role service are documented project behavior, not a claim of complete original-server response compatibility.',
    ]
    destination.write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    export(dll,[(0x6710CF10,0x6710D055)],folder/'notice-language-dll.json')
    for name in ['notice-exe.txt','notice-language-dll.txt']:
        path=folder/name
        path.write_text('\n'.join(line.rstrip() for line in path.read_text(encoding='utf-8').splitlines())+'\n',encoding='utf-8')


def main():
    """生成或独立重建逐字节核对正式证据，不执行原客户端。"""
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check',action='store_true')
    args=parser.parse_args()
    destination=ROOT/'docs/resources/evidence'
    if args.check:
        with tempfile.TemporaryDirectory() as folder:
            actual=Path(folder)
            produce(actual)
            for name in ['notice-exe.json','notice-exe.txt','notice-language-dll.json','notice-language-dll.txt']:
                if (actual/name).read_bytes()!=(destination/name).read_bytes():
                    raise ValueError(f'notice evidence differs: {name}')
    else:
        produce(destination)
    print(json.dumps(dict(exe_ranges=len(RANGES),dll_ranges=1,checked=args.check)))


if __name__=='__main__':
    main()
