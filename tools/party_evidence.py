"""从 Citris 本地映像复核组队、选图和首房对等动作分派及资料版本。"""
import argparse
import hashlib
import json
import struct

from exe_disasm import ROOT, load_pe
from ui_resources import EXE_HASH

# 区间为本次核对的半开指令或数据范围，不代表反编译器认定的函数长度。
RANGES = {
    'REQ_PEER/RES_PEER': [(0xA6DCF0, 0xA6E528), (0x571150, 0x571510),
                           (0x425A24, 0x42601F), (0xA233C0, 0xA23AC0)],
    'PARTY_INFO': [(0x42601F, 0x426F07), (0x5708A0, 0x571150),
                   (0xCF8E60, 0xCF8EC0), (0x426F07, 0x427148)],
    'CNRDPartyListWindow': [(0x991F1D, 0x991FC0), (0x9B7DC0, 0x9B91B0),
                            (0xEB04DC, 0xEB05AC), (0x9B7500, 0x9B7DC0)],
    'CNRDPartyCreateWindow': [(0x9B68F0, 0x9B7500), (0xEB05AC, 0xEB0614),
                              (0xD13B08, 0xD13B0C), (0xC5B58A, 0xC5B5E6)],
    'CNRDPartyLeaveSuggestWindow': [(0x9AF790, 0x9AF90F)],
    'CNUser': [(0xD26ABC, 0xD26AC4), (0x56DFD0, 0x56E132), (0xD0AA8C, 0xD0AA94),
               (0x4B4860, 0x4B4B12), (0x4B420C, 0x4B42A3)],
    'Popup': [(0xA58A00, 0xA58A19), (0xA6D927, 0xA6DB70), (0xA6F00E, 0xA6F280),
              (0xA6FB10, 0xA70C70), (0xA70DE6, 0xA70E36), (0xA70EB0, 0xA70F72),
              (0xA72E35, 0xA73515), (0xA7429A, 0xA743D7), (0xA74470, 0xA74510)],
    'CNRDCursor': [(0x4B65C7, 0x4B65E3), (0x4A5CA0, 0x4A5CB7),
                   (0x4B1250, 0x4B12E6), (0x51C6E0, 0x51C8D0), (0xB2096E, 0xB20A93),
                   (0xB1E520, 0xB1E556), (0xA6BAA0, 0xA6BFEF),
                   (0xBC9B1C, 0xBC9B62), (0x953540, 0x953AA7)],
    'CNRDBaseInterface': [(0xA4BD90, 0xA4BDCB), (0xA4C25E, 0xA4C322),
                          (0xA545BB, 0xA54658), (0xA43BF0, 0xA44121), (0xA46EE0, 0xA4763E),
                          (0xA41F20, 0xA420E0), (0x4B13E0, 0x4B1470),
                          (0xA52167, 0xA521B1), (0x57F3C0, 0x57F410),
                          (0x424F56, 0x424FDE), (0x425AC6, 0x425B10), (0x427088, 0x427098)],
    'CNRDVirtualCharacter': [(0x4B2880, 0x4B2A10), (0x4B52D6, 0x4B5510),
                             (0x4B6E80, 0x4B7030), (0x54A6C0, 0x54A770)],
    'START_GAME': [(0xB20B80, 0xB20D1A), (0x412103, 0x412320), (0x429871, 0x429CC4),
                   (0xB22660, 0xB22700), (0xB264FE, 0xB2667D)],
    'P2P': [(0x521CA0, 0x521F15), (0x5228A0, 0x522B52),
            (0xDD38A0, 0xDD38A4), (0xC5C294, 0xC5C30A), (0x52345E, 0x5234A0), (0x445331, 0x445380),
            (0x520F60, 0x521CA0), (0x942550, 0x942603), (0x942B3D, 0x942D00),
            (0x943BCE, 0x943E00), (0x945BA6, 0x945D10), (0x4FD040, 0x4FD220),
            (0x4EEEE0, 0x4EF070)],
    'Move': [(0x4CC19B, 0x4CC4C2), (0x4A69C0, 0x4A6A53), (0x4DAFB0, 0x4DB0BE)],
}


def evidence():
    """重读原始跳表、虚表、资源路径和速度阈值。参考服务端版本独立记录。"""
    raw, base, _, offset = load_pe(ROOT/'raw-exe/DNF.exe')
    if hashlib.sha256(raw).hexdigest() != EXE_HASH:
        raise ValueError('unexpected EXE version')

    def word(address):
        """按虚拟地址定位小端双字。"""
        return struct.unpack_from('<I', raw, offset(address))[0]

    def span(a, b):
        """保留可独立重新计算的范围摘要。"""
        data = raw[offset(a):offset(b-1)+1]
        assert len(data) == b-a
        return [hex(a), hex(b), hashlib.sha256(data).hexdigest()]

    def resource(at):
        """从压栈实参读取 UTF-16LE 的资源路径、音效标识或字符串。"""
        assert raw[offset(at)] == 0x68
        start = offset(word(at+1))
        end = start
        while raw[end:end+2] != bytes(2):
            end += 2
        return raw[start:end].decode('utf-16le')

    reference = ROOT/'references/Citris60-Server/src/Citris60.Server'
    paths = ['Session/PartyPvp/PartyRegistry.cs', 'Session/Town/TownPresence.cs',
             'Proto/Core/CitrisCompat.cs', 'Proto/PacketIds.cs']
    with (ROOT/'dnf-client/Script.pvf').open('rb') as stream:
        pvf_hash = hashlib.file_digest(stream, 'sha256').hexdigest()
    return dict(exe_sha256=EXE_HASH, image_base=hex(base),
                pvf_sha256=pvf_hash,
                reference={name: hashlib.sha256((reference/name).read_bytes()).hexdigest() for name in paths},
                commands={op: hex(word(0x41FFF0+4*raw[offset(0x4202B8+op-1)]))
                          for op in (10, 11, 12, 13, 14, 15, 16, 40, 131, 142)},
                notifications={op: hex(word(0x438438+4*op)) for op in (7, 8, 9, 10, 11, 26, 27, 28, 29, 30)},
                peer={op: hex(word(0x946AF4+4*op)) for op in (4, 5, 12, 13, 25)},
                velocity_getters=[hex(word(0xDF1844+i)) for i in (0xE8, 0xEC)],
                motion_comparison_scale=struct.unpack_from('<f', raw, offset(0xDD38A0))[0],
                town_player_virtuals={hex(i): hex(word(0xD0A8C4+i)) for i in (0x2C, 0x1C4, 0x1C8)},
                party_audio={hex(at): resource(at) for at in
                             (0xA73165, 0xA743AE, 0xA6E486, 0x426530, 0x42672D, 0x4268D7)},
                party_default_face=resource(0x56E06B),
                party_title_disallowed=resource(0x9B6A81),
                thresholds=struct.unpack_from('<ff', raw, offset(0xD23814)),
                images={hex(at): resource(at) for at in (0x4405F6, 0x4406F6, 0x4408F6)},
                ranges={key: [span(*pair) for pair in values] for key, values in RANGES.items()})


def main():
    """生成证据或只读比对，检查模式不更新任何记录。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    path = ROOT/'docs/resources/evidence/party-exe.json'
    report = json.dumps(evidence(), indent=2, ensure_ascii=False) + '\n'
    if args.check:
        if report != path.read_text(encoding='utf8'):
            raise ValueError('party evidence differs')
    else:
        path.write_text(report, encoding='utf8', newline='\n')
    print(path)


if __name__ == '__main__':
    main()
