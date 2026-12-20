"""用固定 EXE 的节表重建音频调用点、参数、虚表及导入记录。"""
import argparse
import hashlib
import json
import struct

from exe_disasm import ROOT, load_pe
from ui_resources import EXE_HASH

RANGES = {
    "startup": [(0x44DBD0, 0x44DCF6), (0xBE82A0, 0xBE8318), (0xBE9AB0, 0xBE9F20)],
    "AudioTagDatabase": [(0xBEB5D0, 0xBEB948), (0xBEC170, 0xBEC410), (0xBEC410, 0xBEC8D0),
                         (0xBECB70, 0xBED270), (0xBEB950, 0xBEBCC6)],
    "volume": [(0xCFD4D0, 0xCFD51D), (0xB2C920, 0xB2CA70), (0xB2D979, 0xB2D9B1),
               (0xA1ABF0, 0xA1AC74), (0xBE8390, 0xBE8453), (0xBE87B0, 0xBE88DA)],
    "CNRDBgmPlayer": [(0x445316, 0x44537A), (0x584930, 0x584B68), (0x584CD0, 0x584F4B),
                      (0xB0C18E, 0xB0C1B2), (0xBEBF10, 0xBEC090), (0xBE9080, 0xBE90C1),
                      (0xBE8670, 0xBE879C)],
    "dungeon_room_music": [(0xB18C23, 0xB18C49), (0x55058C, 0x550596), (0xBE93E0, 0xBE9499),
                           (0xBEAF70, 0xBEAFD9), (0x550254, 0x55029D), (0x544B80, 0x544BAE),
                           (0x403FD0, 0x404044)],
    "play": [(0x4498C0, 0x449929), (0x4A5F60, 0x4A5FBE), (0xBEA000, 0xBEA200),
             (0xBEBE50, 0xBEBF10), (0xBE8A90, 0xBE8E75), (0xBEC090, 0xBEC170),
             (0xBEB3C0, 0xBEB428), (0xBEB4C0, 0xBEB5CC)],
    "update": [(0x44B700, 0x44B735), (0x550212, 0x550254), (0xBEA200, 0xBEA3B0),
               (0xBE9020, 0xBE9080), (0xBE90D0, 0xBE9320), (0xBE94A0, 0xBE95B0)],
    "character": [(0xAC3260, 0xAC3410), (0xB12F20, 0xB12F98), (0xB1326D, 0xB1327D), (0xB142C0, 0xB148CF),
                  (0xB148D0, 0xB15000), (0x410F10, 0x410F30), (0x411075, 0x411094),
                  (0x4CB10E, 0x4CB131), (0x4CB382, 0x4CB39D), (0x4CB5B9, 0x4CB5D0),
                  (0x4CC430, 0x4CC4C2), (0x4E8F80, 0x4E9070)],
    "controls": [(0x94E060, 0x94E0C4), (0x953440, 0x953510), (0x960D60, 0x960DF0),
                 (0x9EA650, 0x9EA696), (0x444340, 0x444370), (0xB225F0, 0xB22660),
                 (0xB22660, 0xB22681), (0xB26150, 0xB26399),
                 (0xB22DF0, 0xB22F50), (0xB23520, 0xB23590)],
    "running": [(0x4E5380, 0x4E5642), (0x735B50, 0x735DAA)],
    "CNRDVirtualCharacter": [(0x4B6FF0, 0x4B7124), (0x4B2F34, 0x4B30AA),
                             (0x4B3265, 0x4B33F8), (0xB213C0, 0xB214A0)],
    "movement_surface": [(0x8EE374, 0x8EE3CC), (0x491379, 0x49138C), (0x54A070, 0x54A0D7),
                         (0x93F950, 0x93F98D), (0x44462B, 0x444657), (0xB1C070, 0xB1C087),
                         (0xB1CE63, 0xB1CE8D), (0xB1D823, 0xB1D84D), (0x4CC414, 0x4CC4C2),
                         (0x4CD0B4, 0x4CD0E9), (0x4A5FC0, 0x4A6000)],
    "random": [(0xC5D24C, 0xC5D26A), (0xBEB6E0, 0xBEB710)],
    "CNRDNewNPCDialogWindow": [
        (0x40D585, 0x40D5B5), (0xA147C4, 0xA14939), (0xA0E922, 0xA0EA4A),
        (0xA78750, 0xA78760), (0xA188DD, 0xA18967), (0xA18D50, 0xA18DAC),
        (0xA104CA, 0xA10527), (0xBA760C, 0xBA7631), (0xBCA890, 0xBCA899),
        (0xA11880, 0xA11B83), (0xA126F1, 0xA12930), (0xA11DAB, 0xA11F00),
        (0xBC2DA0, 0xBC2EF0), (0xBC204B, 0xBC20FD), (0xBC2634, 0xBC2658),
        (0xBA7770, 0xBA7820), (0xBCA8F0, 0xBCAAC0), (0xBA7D30, 0xBA7D4E),
        (0xBA6C90, 0xBA70B9), (0xBA7468, 0xBA74A0), (0xBA7980, 0xBA7C3F)],
}


def evidence():
    """指针按虚拟地址读取，记录标签来源和公共播放入口。"""
    raw, base, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    if hashlib.sha256(raw).hexdigest() != EXE_HASH:
        raise ValueError('EXE version differs')

    def word(addr):
        """从映像取小端四字节。"""
        return struct.unpack_from('<I', raw, offset(addr))[0]

    def tag(addr):
        """读取以零结束的宽字符串。"""
        start = end = offset(addr)
        while raw[end:end + 2] != bytes(2):
            end += 2
        return raw[start:end].decode('utf-16le')

    def segment(a, b):
        """记录左闭右开区间的原始字节摘要。"""
        return [hex(a), hex(b), hashlib.sha256(raw[offset(a):offset(b - 1) + 1]).hexdigest()]

    def import_name(slot):
        """按导入地址表项取得 IMAGE_IMPORT_BY_NAME 中的名称。"""
        pos = offset(base + word(slot)) + 2
        return raw[pos:raw.index(b'\0', pos)].decode('ascii')

    imports = {hex(a): import_name(word(a + 2)) for a in range(0xCA2EA0, 0xCA2F37, 6)}
    return dict(exe_sha256=EXE_HASH, image_base=hex(base), imports=imports,
                dialog_rgba={hex(a): list(raw[offset(a + 1):offset(a + 1) + 4])
                             for a in (0xA0E971, 0xA0E97F, 0xA104F1, 0xA1285D, 0xA14841)},
                font_vtable={hex(i): hex(word(0xEE5E9C + i)) for i in range(0, 0x34, 4)},
                font_imports={hex(a): import_name(a) for a in (0xD01084, 0xD01098, 0xD0109C)},
                volumes=[word(p) for p in range(0x10591EC, 0x1059204, 4)],
                floats={hex(p): struct.unpack_from('<f', raw, offset(p))[0] for p in
                        (0xD31744, 0xDC1930, 0xEF18E4, 0xD48B50, 0xD25660, 0xD2A1F8, 0xD161C0, 0xD2BBA8)},
                volume_keys=[tag(word(p)) for p in (0x1076C1C, 0x1076C20)],
                tables={hex(a): [hex(word(a + i)) for i in range(0, 20, 4)]
                        for a in (0xEF19E0, 0xEF19F4, 0xEF1A1C, 0xEF1AB8, 0xEF1ACC)},
                tags={hex(a): tag(word(a + 1)) for a in (
                    0x5849A1, 0xB0C1D0, 0xAC3294, 0xAC32D4, 0xAC3307, 0xB13273, 0xB14387, 0xB143EC,
                    0xB14687, 0xB14838, 0xB148A8, 0xB14927,
                    0xB14A6B, 0xB14E9E, 0xB14F4A, 0xB14FE2, 0x410F20, 0x411085, 0x94E0B0,
                    0x9534E0, 0x960D8E, 0x960D9E, 0x9EA687, 0x444353, 0xB2261C, 0xB26213,
                    0xB262EE, 0xB26370, 0x4CB388, 0x4CB5B9, 0x4E9002, 0x4E9014, 0x4E9028, 0x4E9031, 0x4E9044,
                    0x4B33A2, 0x4B33C0, 0x4B33E1, 0x4CC439, 0x4CC48F, 0x4CC49E, 0x4CC4B3,
                    0xA11B2B, 0xA128EB)},
                ranges={name: [segment(*pair) for pair in ranges] for name, ranges in RANGES.items()})


def main():
    """生成证据或只读核对版本。"""
    parser = argparse.ArgumentParser()
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    path = ROOT / 'docs/resources/evidence/audio-exe.json'
    data = json.dumps(evidence(), indent=2) + '\n'
    if args.check:
        if path.read_text(encoding='utf8') != data:
            raise ValueError('audio evidence differs')
    else:
        path.write_text(data, encoding='utf8', newline='\n')


if __name__ == '__main__':
    main()
