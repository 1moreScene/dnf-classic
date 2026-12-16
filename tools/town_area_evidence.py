"""核对固定映像的城镇和选图读取、消费区间，以及命令和通知分派表。"""
import argparse
import hashlib
import json
import struct

from exe_disasm import ROOT, load_pe
from ui_resources import EXE_HASH

# 半开字节区间用于复核版本和调用点，不将任意区间末端视为函数边界。
RANGES = {
    'TownCutscene': [(0x44912C, 0x44915C), (0xB1E2F0, 0xB1E3A7), (0xB1F35E, 0xB1F36A),
                     (0x43FDE0, 0x43FE0F), (0xB213C0, 0xB216A3), (0xB1F160, 0xB1F1B1),
                     (0xB1EC90, 0xB1EF53), (0xBCC0B0, 0xBCC0F8), (0x493230, 0x49347C),
                     (0x4939E0, 0x493A06), (0x54F070, 0x54F09C), (0x43F720, 0x43F749),
                     (0xBC5D10, 0xBC5D70), (0xBAAD61, 0xBAAD98)],
    'CLICK_MOVE': [(0xBCF70B, 0xBCF746), (0xBCF843, 0xBCF86E), (0xBC9C04, 0xBC9C26),
                   (0x954CB6, 0x954DAB), (0x953D70, 0x95400C), (0xA4BEBE, 0xA4BEEA),
                   (0xBCF120, 0xBCF136), (0x51BEA0, 0x51BF17), (0x48F660, 0x48F715),
                   (0x404470, 0x404494), (0x4B1200, 0x4B1249), (0x4B743E, 0x4B7625),
                   (0x4B2110, 0x4B2250), (0xA6DC80, 0xA6DCE3), (0x429810, 0x429835),
                   (0x4BA680, 0x4BA6A4), (0x4A1690, 0x4A17E8), (0x405010, 0x405065),
                   (0x4A7890, 0x4A7950), (0x408410, 0x408432), (0x4A6B90, 0x4A6BA8),
                   (0x51F090, 0x51F1FB), (0x4A6E70, 0x4A72F0)],
    'MAP': [(0x8EE0E0, 0x8EED10), (0x4910B0, 0x49162E), (0x491680, 0x491800),
            (0x43A220, 0x43A260), (0x48F660, 0x48F710), (0x48F8D0, 0x48FA60),
            (0x48FC50, 0x48FDA0), (0x610710, 0x6107D0), (0x5EF130, 0x5EF250),
            (0x622030, 0x622210)],
    'TWN': [(0x9203B0, 0x920890), (0x48FDA0, 0x48FE02), (0x92AD50, 0x92AD90),
            (0xB20920, 0xB213C0), (0xB1E4A0, 0xB1E870), (0xB1EAB0, 0xB1EF60),
            (0xB1EF60, 0xB1F630), (0xB1F630, 0xB1F864), (0x4902D0, 0x490400)],
    'AREA_USERS': [(0x408E30, 0x408E60), (0xD0A8C4, 0xD0A984), (0x4173B2, 0x417425), (0x42914B, 0x42991B), (0xB213C0, 0xB21640),
                   (0x4A61A0, 0x4A64C0), (0x4B3B20, 0x4B3BA0)],
    'TownPresence': [(0x423C7C, 0x423DB6), (0x424771, 0x424F56), (0x42566A, 0x4257B1),
                     (0x425954, 0x425A24), (0x428FBD, 0x42914B), (0x56DED0, 0x56E010),
                     (0x56E250, 0x56E365), (0x4B9F20, 0x4BA010), (0x460E90, 0x460FF0),
                     (0x4B1490, 0x4B15D0), (0x4DABF0, 0x4DAE40)],
    'CNRDVirtualCharacter': [(0x4B1170, 0x4B1200), (0x4B17A0, 0x4B1808), (0x4B1900, 0x4B193F),
                             (0x4A5D90, 0x4A5DAD), (0x521C80, 0x521C9F), (0x4B1CC0, 0x4B2110),
                             (0x4B2880, 0x4B2A10), (0x4B2A10, 0x4B3080), (0x4B3CA0, 0x4B4200),
                             (0x4B52D6, 0x4B5880), (0x4B6FF0, 0x4B7308)],
    'START_GAME': [(0x412103, 0x41229A), (0x42991B, 0x429B00),
                   (0x445410, 0x445540), (0x444450, 0x444610), (0xB24310, 0xB24400)],
    'WDM': [(0x44DF05, 0x44DFB0), (0x92179F, 0x921A00), (0x8AB6C9, 0x8AB8F2),
            (0x8ACEDD, 0x8ACF52), (0x495F3F, 0x496008), (0x496510, 0x496594)],
    'SelectDungeon': [(0x440626, 0x440640), (0xB22660, 0xB22700), (0xB22A70, 0xB23190),
                      (0xB23190, 0xB23760), (0xB23F40, 0xB24310), (0xB24750, 0xB26150),
                      (0xB26150, 0xB269D0), (0xB269D0, 0xB26B00), (0xB07940, 0xB07990)],
    'CNRDDungeonInfoWindow': [(0x4406F6, 0x440700), (0x440826, 0x440830),
                             (0x992D8F, 0x992DD0), (0x999130, 0x999190), (0x9F5C20, 0x9F6010),
                             (0x98FDE0, 0x98FE40), (0x990279, 0x9902A5), (0x99FA70, 0x99FA80),
                             (0x99FF30, 0x99FF40), (0xEB108C, 0xEB10F4)],
}


def evidence():
    """从 PE 节映射重读所有字节，分派地址由表项计算，不写死命令对应分支。"""
    raw, base, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    if hashlib.sha256(raw).hexdigest() != EXE_HASH:
        raise ValueError('EXE version differs')

    def address(va):
        """统一表示映像地址。"""
        return f'0x{va:08X}'

    def dword(va):
        """从有磁盘映射的节内读取小端指针。"""
        return struct.unpack_from('<I', raw, offset(va))[0]

    def wide(va):
        """按 UTF-16 代码单元而非单字节查找字符串结尾。"""
        pos = offset(va)
        end = pos
        while end < len(raw) and raw[end:end + 2] != b'\0\0':
            end += 2
        return raw[pos:end].decode('utf-16-le')

    def segment(start, end):
        """记录区间 SHA-256，配合 exe_disasm.py 可以复查每条指令。"""
        body = raw[offset(start):offset(end - 1) + 1]
        assert len(body) == end - start
        return dict(start=address(start), end=address(end), sha256=hashlib.sha256(body).hexdigest())

    commands = {}
    for code in (15, 16, 37, 38, 142):
        selector = raw[offset(0x4202B8 + code - 1)]
        commands[code] = dict(selector=selector, target=address(dword(0x41FFF0 + selector * 4)))
    return dict(exe_sha256=EXE_HASH, image_base=address(base),
                town_cutscene=dict(update=address(dword(0xD1BB14)), draw=address(dword(0xD1BB18)),
                                   tags=[wide(p) for p in (0xE8DFD4, 0xE8DFB0)],
                                   images=[wide(dword(p + 1)) for p in (0xB1ED02, 0x4939EC)],
                                   loading_frame=raw[offset(0xB1ED85)], alpha_ref=raw[offset(0xBC5D36)]),
                commands=commands,
                notifications={i: address(dword(0x438438 + i * 4)) for i in (2, 3, 6, 22, 23, 24, 27)},
                virtual_character={hex(i): address(dword(0xD0A8C4 + i)) for i in
                                   (0x60, 0x8C, 0x90, 0x98, 0x9C, 0xB8, 0xBC, 0xC8, 0x1A4, 0x1A8,
                                    0x1B4, 0x1BC, 0x1D4, 0x1D8, 0x1F0)},
                move_destination={address(p): wide(p) for p in (0xEADABC, 0xEADA60)},
                move_destination_vtable={hex(i): address(dword(0xD248F4 + i)) for i in
                                         (0x18, 0x28, 0x60, 0x70, 0x8C, 0xA4, 0xFC, 0x100, 0x194)},
                tags={address(p): wide(p) for p in (0xE99714, 0xE996F8, 0xE9953C, 0xE8DFF8,
                                                    0xE8DF70, 0xE8DF3C, 0xE8DF1C, 0xE8DEF4, 0xE8DEBC, 0xE8D280)},
                images={address(p): wide(dword(p + 1)) for p in (0x440626, 0x440636, 0x4406F6, 0x440826)},
                ranges={key: [segment(*pair) for pair in spans] for key, spans in RANGES.items()})


def main():
    """生成或只读验证记录，核验分支不改写证据。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    path = ROOT / 'docs/resources/evidence/town-area-exe.json'
    actual = json.dumps(evidence(), indent=2, ensure_ascii=False) + '\n'
    if args.check:
        if actual != path.read_text(encoding='utf8'):
            raise ValueError('town-area evidence differs')
    else:
        path.write_text(actual, encoding='utf8', newline='\n')
    print(path)


if __name__ == '__main__':
    main()
