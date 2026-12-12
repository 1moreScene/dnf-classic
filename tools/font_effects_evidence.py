"""复核公共字体描边、控件阴影及城镇姓名分支，保留固定 EXE 的逐指令证据。"""
from __future__ import annotations
import argparse
import hashlib
import json
import struct
import tempfile
from pathlib import Path
from exe_disasm import ROOT,export,load_pe
from ui_resources import EXE_HASH

RANGES=[
    (0x40D452,0x40D620),(0x440150,0x44015F),
    (0xAD0B60,0xAD0BF5),(0xAD0EF0,0xAD0F68),
    (0xB907A0,0xB90810),(0xB909B0,0xB90E36),
    (0xB90EA0,0xB90F50),(0xB91F30,0xB92185),
    (0xB93F00,0xB93F16),(0xB94F9B,0xB95035),
    (0xBA3328,0xBA341D),(0xB97560,0xB97592),
    (0xB97D60,0xB98051),(0xBCA890,0xBCA899),
    (0xBA6AE0,0xBA6C90),(0xBA6C90,0xBA72BC),(0xBA72C0,0xBA74B0),
    (0xBA6850,0xBA6923),(0xBCBDF0,0xBCBE2D),
    (0xBA74C0,0xBA7650),(0xBA7980,0xBA7C3F),(0xBA7D70,0xBA7DD0),
    (0xB16180,0xB161C0),(0x4B55C8,0x4B5883),
]


def produce(destination):
    """把样式输入、缓存生产、最终消费者及开关条件绑定到相同版本的字节。"""
    exe=ROOT/'raw-exe/DNF.exe';raw,_,_,offset=load_pe(exe)
    if hashlib.sha256(raw).hexdigest()!=EXE_HASH:raise ValueError('EXE version differs')
    export(exe,RANGES,destination)
    document=json.loads(destination.read_text(encoding='utf-8'))
    expected={0xEE4994+0x4C:0xB97560,0xEE4994+0x50:0xB97580,0xEE4994+0x54:0xB97D60,
              0xEE5E9C+0x54:0xBA72C0,0xEE5E9C+4:0xBA74C0}
    document['methods']=[]
    for address,target in expected.items():
        if struct.unpack_from('<I',raw,offset(address))[0]!=target:raise ValueError('font or device method differs')
        document['methods'].append(dict(va=f'0x{address:08X}',target=f'0x{target:08X}'))
    document['scope']='Fixed local Citris EXE: shared text style, TrueType glyph cache, outline selection and current UI/character consumers. Static evidence; no original-client runtime equivalence claim.'
    document['confirmed']=[
        '40D452 initializes ordinary, large and scaled font objects. BA7980 initializes per-character font selection, metrics and cache storage; BA6C90 creates normal/outline cache cells lazily; BA7D70 releases the owned font/cache data.',
        'B97560 installs a text-style pointer only when the device style flag is clear; B97580 removes that pointer and clears the flag. B97D60 reads bold at style+0 and outline at style+1. Each call must supply its own style scope; outline is not an unconditional global shadow.',
        'AD0B60 reads PVF text width/alignment and independent nonzero outline/bold flags. B97D60 passes outline to font drawing and repeats the whole text at x+1 only for bold.',
        'BA6C90 builds two neighboring glyph cells. BA70E9..BA725C draws eight black neighbors with color C8000000 and an opaque white center into the outline cell. BA73DD and BA75B2 select normal cell or cell+1 from the outline argument; BCA890 dispatches to BA72C0 through font slot 54.',
        'BA6D8C requests cache format 0F. BA6850 accepts formats 0E/0F and packs the high four bits of each color channel into a 16-bit word (BA6871..BA689C). BA68F4 tests source alpha nibble, and BA6900 directly overwrites the destination word: overlapping neighbors do not alpha-blend. C8000000 therefore stores C000 (alpha 12/15, expanded to 204/255), and the final BA725C call overwrites the glyph center with FFFF.',
        'BA760C..BA762C forwards the same packed draw RGBA for either selected glyph cell. BCBDF0 forwards it unchanged to the image draw at virtual slot A0. Text opacity modulates the completed cache, including both black outline and white center; it must not leave opaque black neighbors behind or darken the background beneath a translucent center.',
        'CNButton uses a separate shadow-enabled byte at object+BC and color at +C0. AD0F52 enables it for PVF text buttons. B909B0 conditionally draws the black shadow one pixel below the foreground, including normal/hover/pressed/disabled branches; pressed positioning moves both layers.',
        'B93F00 sets list shadow color +8C and enabled byte +90. B94F9B skips the extra draw when disabled, otherwise draws at relative +5,+4 before foreground at +5,+3. This is an independent downward shadow, not the cached outline flag.',
        'BA333C and BA3412 pass outline=0 for edit text and caret, with no second black text pass in the audited default branch. Non-edit combo text uses its own style at +B0 and a single foreground draw at B92170. These defaults must not inherit button/list shadows.',
        'B161A7/B161B0/B161B7 configure the character-selection label, including outline enabled. Its appearance already uses the shared cached outline.',
        '440150 returns true exactly when game mode at global manager+4E8 equals 7. In 4B55C8..4B562F that branch selects large font 1087288 and clears style FCB581; the ordinary branch selects font 1087284 and sets FCB581=1.',
        '4B5681/4B57EC repeat the same mode-7 predicate before four opaque black neighboring draws. Therefore normal town mode uses one outlined level draw and one outlined name draw; combining the mode-7 manual cross with an unoutlined ordinary font was an incorrect consumer mapping.',
    ]
    document['limitations']=[
        'The cleaned local EXE is version-bound evidence, not independent proof of an unmodified release.',
        'The audit covers shared font code plus current text/button/list/edit/combo/character-label consumers. It does not enumerate every NPC/chat/HUD caller or implement game mode 7.',
        'GDI font substitution, complete GPU sampling/rounding, and original-client runtime pixels are not established by these static call paths. The CPU cache packing and overwrite rules are established. Existing user-approved Chinese font configuration remains unchanged.',
    ]
    destination.write_text(json.dumps(document,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')


def main():
    """独立重建基准或逐字节核对 JSON 与指令记录，不在核对模式改写文档。"""
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--check',action='store_true');args=parser.parse_args()
    destination=ROOT/'docs/resources/evidence/font-effects-exe.json'
    if args.check:
        with tempfile.TemporaryDirectory(prefix='font-effects-') as folder:
            actual=Path(folder)/destination.name;produce(actual)
            for suffix in ['.json','.txt']:
                if actual.with_suffix(suffix).read_bytes()!=destination.with_suffix(suffix).read_bytes():raise ValueError('font effects evidence differs')
    else:produce(destination)
    print(json.dumps(dict(ranges=len(RANGES),checked=args.check)))


if __name__=='__main__':main()
