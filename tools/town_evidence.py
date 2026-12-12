"""重建赛利亚房间所需城镇、地图、图块及公共场景绘制的固定 EXE 证据。"""
from __future__ import annotations
import argparse
import hashlib
import json
import struct
import tempfile
from pathlib import Path
from exe_disasm import ROOT, export, load_pe
from ui_resources import EXE_HASH

RANGES = [
    (0x411616, 0x41169B), (0x9203B0, 0x920890),
    (0x8EE0E0, 0x8EED10), (0x8EB890, 0x8EBBB6), (0x899760, 0x899818),
    (0xB1F630, 0xB1F864), (0xB213C0, 0xB21640),
    (0xB03C90, 0xB03DD0), (0x490910, 0x49097A), (0x4910B0, 0x49162E),
    (0x51F380, 0x51F7A0), (0x51BE10, 0x51BEA0), (0x4A6E70, 0x4A72D0),
    (0x491680, 0x491800), (0x4918C0, 0x491920),
    (0x48F660, 0x48F710), (0x48F8D0, 0x48FA50),
    (0x54ECF0, 0x54EEE0), (0x51C590, 0x51C670), (0x51EA30, 0x51EE60),
    (0x8F5600, 0x8F56B0), (0x900B80, 0x900C60),
    (0x610D30, 0x610D88), (0x610580, 0x6106DC),
    (0x61DB00, 0x61DE80), (0x4A8C30, 0x4A8E10),
    (0x577290, 0x577330),
    (0x51C210, 0x51C320), (0x4084B0, 0x4084D0),
    (0x4B1170, 0x4B11F4), (0x4B3037, 0x4B30AA),
    (0x4B65A0, 0x4B66E6), (0x4A85A0, 0x4A8620),
    (0x4B1BA0, 0x4B1C25), (0x4B41EE, 0x4B420C), (0xAD61F0, 0xAD636E),
    (0x4B6B8E, 0x4B6BDB), (0x4B52D6, 0x4B5379),
    (0x4B53F1, 0x4B541B), (0x4B5552, 0x4B5890),
    (0x4A74E6, 0x4A7519), (0x4A770C, 0x4A7724),
    (0x4B2880, 0x4B29C7), (0x4A2510, 0x4A2566),
    (0x4404E8, 0x440530), (0xBB1B10, 0xBB1B3A),
    (0x440150, 0x44015F),
]


def produce(output):
    """将已核对调用链及版本限制绑定到逐指令字节，禁止跨版本套用地址。"""
    exe = ROOT / 'raw-exe/DNF.exe'
    if hashlib.sha256(exe.read_bytes()).hexdigest() != EXE_HASH:
        raise ValueError('EXE version differs')
    export(exe, RANGES, output)
    report = json.loads(output.read_text(encoding='utf-8'))
    raw,_,_,offset=load_pe(exe)
    strings=[]
    for address,value in [(0xD1ADDC,'Sprite/Interface/Base.img'),(0xD245E0,'Lv.%d')]:
        expected=(value+'\0').encode('utf-16le')
        if raw[offset(address):offset(address)+len(expected)]!=expected:raise ValueError('player visual literal differs')
        strings.append(dict(va=f'0x{address:08X}',value=value,bytes_hex=expected.hex()))
    report['player_visual_strings']=strings
    if struct.unpack_from('<I',raw,offset(0xD0A8C4+0x190))[0]!=0x4B2880:raise ValueError('player shadow hook differs')
    report['scope'] = 'Static Citris town gate selection, MAP/TWN/TIL declarations, map instance ownership, ANI objects, camera and draw consumers. No original-client runtime equivalence claim.'
    report['confirmed'] = [
        '411616..41168B reads town from SELECT response, finds the first TWN area whose kind is 1 ([gate]), and calls B213C0(town,area).',
        '9203B0 reads TWN metadata and area records; gate stores kind 1 and its following integer parameters. The current Elvengard gate supplies position 474,234.',
        '8EE0E0 reads MAP, including tile string lists, six integers per town movable row, four per virtual movable row, and path/layer/x/y/z per animation row. 899760 maps close/normal/bottom/closeback/middleback/distantback/cover to 0..6.',
        '8EB890 reads every TIL IMAGE path/index, basic/extended tile type, and pass-type rows with fourteen integers. 4918C0 uses 224 pixels per ordinary tile and a 640-pixel viewport.',
        'B1F630 caches map instances by town/area and constructs B03C90 -> 4910B0 with the declared MAP path. B213C0 installs map and object owners through 54A070 and 548E00.',
        '51F380 constructs one ANI-backed object per MAP animation row, retains declaration order, assigns its layer and x/y/z; 51EA30 detaches and destroys scene-owned objects.',
        '54ECF0 draws layers 5,4,3,2,1,0,6. 491680 draws background-below, tile layer 3, object layer, then background-above. 51C590 invokes the common object draw vtable; 4A6E70 reaches AD9230.',
        '51C210 stably insertion-sorts the normal object layer using virtual slot A4; common getter 4084B0 returns Y plus the object draw-order offset. These MAP ANI objects have the default zero offset.',
        '51BE10 subtracts layer-aware horizontal scroll; 51BE50 uses y-z+120 minus vertical scroll. 48F660 and 48F6C0 apply PVF scroll percentages to distant/middle/close layers.',
        '4915EC resets scroll to zero; 48F8D0 follows the basis object with x range 270..370 and y range 160..240, clamped to map bounds. With gate position 474,234 the first horizontal follow is 104.',
        '610710 case 0x2B2 creates CNGuildAgitEntrance through 610580; its vtable DB7D24 uses shared object draw 4A6E70, attachment 4A8C30 and class update 61DC80. OBJ reader 9005B0 stores int/string lists, which 61DCD0 consumes as one mode/variation pair per string ANI.',
        '61DB00 initializes the guild entrance closed. 61DCD0 attaches modes 0 and 1 in string order with zero attachment offsets. 61DC80 queries 577300; 61DBA0 switches mode-1 and mode-2 attachments when guild gate availability changes. 61DB10 and 610630 destroy owned ANI instances.',
        'The current room declares object 690 at 1630,216,0. Its first enabled ANI has image offset -896,-336, so its 217-pixel-wide original IMG reaches screen x=630 at login. Discarding every passive object would omit visible scene pixels.',
        '4B1170 decodes the native 3x3 direction byte into horizontal and vertical components. Direction 5 gives neutral components 4,4. 4B65A0 initializes both components to 4; 4B3037..4B307F selects actor+1EC when both are neutral and the owning user has no special action, then restarts it through shared setter vtable FC -> 4A85A0 and AD9BC0.',
        'The existing character-pages evidence binds job [rest motion] at 907CCA to job+C10, then 4B3CA0 loads actor+1EC. The same composed Rest used by the selection preview is therefore also the ordinary stationary town motion; Waiting must not be substituted for this branch.',
        'The selected player uses the already confirmed USER_AREA world anchor 474,234 and the shared normal-layer screen transform, giving screen anchor 370,354 at camera 104,0. All equipment clips remain one ordered actor group inside the common stable Y sort; foreground close-layer objects remain above it.',
        '4A7300 calls the shadow hook at vtable 190 before projected shadows; CNRDVirtualCharacter table D0A8C4 maps this to 4B2880. 4B2931 only draws the pulse ring for the self object DAT_10DC138, using preloaded image index 3, frame 101, additive state 2, x-63,y-21, and 4A2510(150,255,elapsed,400). 440526 binds image index 3 to Sprite/Interface/Base.img.',
        '4B41EE measures body Rest frame 0 with AD61F0(frame,2,true) and stores the top extent at actor+15C. For the current untransformed root it is -(IMG trim_y + ANI image_y), currently 109; caption height is not a fixed job constant.',
        '4B6BD3 calls common caption 4B4B70 after the actor body. Its display mode 1 uses 4B1BA0 to place the anchor at screen_y-height-12, then 4B5713 and 4B5873 draw level/name at another -12, separated by 3 pixels and centered using their measured combined width.',
        '4B540F chooses opaque white for the ordinary own user and 4B557C formats Lv.%d. 440150 returns true only for game mode 7: that branch uses a large font and four manual black neighbors. Ordinary town uses 4B5600 to select the default font and set FCB581=1, enabling the shared eight-neighbor cached outline. Name-display mode 1 must not be confused with the unrelated game-mode-7 predicate.',
    ]
    report['limitations'] = [
        'The fixed EXE is a cleaned local candidate, not independently proven identical to an unmodified release.',
        'Gameplay movement, portal state machines, NPC, HUD, audio output, tutorial and party synchronization are outside this scene-only implementation.',
        'Only the guild entrance closed initial visuals are consumed. Guild state changes, guild protocol, access checks and teleport settlement are not implemented or claimed equivalent.',
        'Player visuals cover ordinary own-user stationary Rest, mode-1 level/name and the own-user pulse ring. Other caption modes, party/guild styling, ranking effects and projected ANI shadows are not implemented.',
        'Ghidra pseudocode can omit arguments or split the large network dispatcher; the retained instruction ranges are the authority for the stated constants and call sites.',
    ]
    output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')


def main():
    """生成正式证据或在独立目录逐字节核对，核对不会改写基准。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    target = ROOT / 'docs/resources/evidence/town-exe.json'
    if args.check:
        with tempfile.TemporaryDirectory(prefix='town-evidence-') as folder:
            actual = Path(folder) / target.name
            produce(actual)
            for suffix in ['.json', '.txt']:
                if actual.with_suffix(suffix).read_bytes() != target.with_suffix(suffix).read_bytes():
                    raise ValueError('town evidence differs')
    else:
        produce(target)
    print(json.dumps(dict(ranges=len(RANGES), checked=args.check)))


if __name__ == '__main__':
    main()

