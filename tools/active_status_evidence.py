"""核对 Citris 60 的 CNRDActiveStatus、控制端战斗结算、参数表及对等通知。"""
import argparse
import hashlib
import json
import struct
from exe_disasm import ROOT, load_pe
from ui_resources import EXE_HASH

RANGES = {
    'AttackInfo': [(0x8A19D0, 0x8A2D00), (0xFECD38, 0xFECDDC)],
    'ActiveStatusTable_ex': [(0x44DFA0, 0x44DFE0), (0x8B2D30, 0x8B3160), (0x92AF70, 0x92AF99), (0x936610, 0x936624),
                             (0x937D60, 0x939268)],
    'skill': [(0x7F6BF2, 0x7F6C3D)],
    'human': [(0x441A70, 0x441AB6), (0xFECC90, 0xFECCE4), (0x4BFFB0, 0x4C014B), (0x4C42F0, 0x4C4364)],
    'hit': [(0x4C0150, 0x4C0475), (0x4C1B5A, 0x4C1E16), (0x4C22FE, 0x4C2350)],
    'request': [(0x4BA9B0, 0x4BAACD), (0x4BD1F0, 0x4BD2EB), (0x4BF9E0, 0x4BFD56),
                (0x4C4000, 0x4C4241), (0x4DB2F0, 0x4DB320), (0x4C8B50, 0x4C8BA7)],
    'CNRDActiveStatus': [(0x4C6990, 0x4C6B40), (0x523C10, 0x525350), (0x525AE0, 0x526460),
                         (0x526460, 0x527190), (0x527190, 0x529810), (0x529810, 0x52B028),
                         (0xD25FE4, 0xD26034), (0x102A100, 0x102A112)],
    'CNRDBaseInterface': [(0xA41B46,0xA41BAA),(0xA422E0,0xA42442),(0xA42AF0,0xA42BC4),
                          (0xA44660,0xA44B30),(0xA4BD00,0xA4BEBD),(0xA4C8A2,0xA4C930),
                          (0xA4F9B0,0xA4FDE0),(0xA543A0,0xA543CA),(0xA54BF0,0xA54C10),
                          (0x99FFE0,0x9A00A1),(0xEB3A8C,0xEB3AEC),(0x9E8480,0x9E8DB0),
                          (0x9902CE,0x9904E8),(0x991360,0x9914BE),(0x52BB20,0x52BE26),(0x51BE50,0x51BE99)],
    'status_projection': [(0x4A6FB1,0x4A6FD0),(0x4A724A,0x4A72C4),(0x4E6B9C,0x4E6BBC),
                          (0x5052ED,0x50530B),(0x4C9F20,0x4CA04A),(0x4BBD80,0x4BBDF8),
                          (0x4A8C30,0x4A8CDE),(0x4083A0,0x4083A7),(0xD248F4,0xD249C0),
                          (0xD2CA38,0xD2CA44),(0xFD1768,0xFD176C),(0xD2CC7C,0xD2CD00)],
    'freeze_visual': [(0xDF0644,0xDF0648),(0x4BB3E0,0x4BB410),(0x523D10,0x523E86),
                      (0xAD8030,0xAD8079),(0xAD7B20,0xAD7BF2),(0xD2BDF4,0xD2BDF8),
                      (0xD29A18,0xD29A1C),(0xD1BBAC,0xD1BBB0),(0x529110,0x529310),
                      (0x529431,0x5294A2),(0x5297C0,0x529806)],
    'blind_visual': [(0x54ECF0,0x54EFD2),(0x523A20,0x523C0E),(0xD2BDA8,0xD2BDF4),
                     (0x49DE20,0x49DE8C),(0x51BE10,0x51BE99),(0xBCC1A0,0xBCC24C),
                     (0xBCBE90,0xBCC007),(0xEE460C,0xEE46B0),(0xEE62EC,0xEE6390),
                     (0xB96EF0,0xB96F06),(0xB97129,0xB97130),(0xB967B0,0xB9684D),
                     (0x584340,0x5845E4),(0x58465C,0x584698),(0xAA4DF0,0xAA50A6),
                     (0xAA7B41,0xAA7B7A),(0xACBCD0,0xACBF90),(0xACCD7C,0xACCDB8),
                     (0xAAC318,0xAAC32D),(0xEC0940,0xEC0984)],
    'UDPPACKET_INPUT_SHAKE': [(0x4EDBB4,0x4EDBF1),(0x4C8AD0,0x4C8BA7),(0x9460FD,0x946188),
                              (0x51CF50,0x51CF8F),(0x4BAAD0,0x4BAB3A),(0x4BC0A0,0x4BC215),
                              (0x7A6A70,0x7A6A80),(0xD156D4,0xD156D8)],
    'reaction': [(0x4BB3E0,0x4BB42C),(0x4BC280,0x4BC363),(0x75E7C0,0x75E8AE),
                 (0x4BE410,0x4BE763),(0x472480,0x4724DC),(0x936650,0x936686),
                 (0x48F4A0,0x48F4B6),(0xAD61F0,0xAD6380),(0x4C9380,0x4C93CF),(0x4C9660,0x4C96DF),(0x7A6B50,0x7A6B89),
                 (0x4CB93A,0x4CBC26),(0x4CC623,0x4CCC39)],
    'durability': [(0x44BE0D,0x44BE91),(0x45C950,0x45CB20),(0x4DEF10,0x4DEFA0),
                   (0x45AC50,0x45ACE0),(0x4180CE,0x418168),(0x945E98,0x945F54),
                   (0x79FDD0,0x79FE30),(0x93F9D0,0x93FA40)],
    'emitter': [(0x456850,0x456910),(0xD1CC0C,0xD1CC3C),(0x450D40,0x450D59),(0x44EEA0,0x44EF20)],
    'particle_parent': [(0xD1CC0C,0xD1CC84),(0x456930,0x456977),(0x93B790,0x93B811),
                        (0x93B340,0x93B390),(0x93C171,0x93C218),(0x520160,0x5201BF),
                        (0x521F20,0x52204F),(0x521B70,0x521C06),(0x521C40,0x521C7E),
                        (0x522D60,0x522DFA),(0x523178,0x523228),(0xD22D94,0xD22DE0),
                        (0x4A2350,0x4A2354),(0x4A23B0,0x4A23C1),(0x93D260,0x93D493)],
    'damage': [(0x4BBE00,0x4BBFD4),(0x4FAF50,0x4FB387),(0x94485F,0x944CC7),
               (0x44C0EB,0x44C15A),(0xCFB850,0xCFB89C),(0x4FA3A0,0x4FA60D),(0x5F0A60,0x5F0AAA),
               (0x6BE860,0x6BEE93),(0x523A20,0x523C10),(0x54EDC1,0x54EF7E)],
    'UDPPACKET': [(0x102B2B0, 0x102B33C), (0x943BCE, 0x94483A), (0x94483A, 0x944B30)]
}


def evidence():
    """读取原指针、分派表及半开区间指纹，不依赖反编译器推定符号。"""
    raw, base, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    def digest(data):
        """按原字节记录校验值。"""
        return hashlib.sha256(data).hexdigest()
    if digest(raw) != EXE_HASH:
        raise ValueError('EXE version mismatch')
    def word(address):
        """读取 PE32 地址表中的小端四字节。"""
        return struct.unpack_from('<I', raw, offset(address))[0]
    def string(address):
        """读取以双零结尾的原 UTF-16LE 字符串。"""
        start = end = offset(address)
        while raw[end:end+2] != bytes(2):
            end += 2
        return raw[start:end].decode('utf-16-le')
    def table(address, count):
        """按原表顺序记录入口。"""
        return [hex(word(address+i*4)) for i in range(count)]
    # A42AF0 的编号 1..16 经跳表转到 mov eax,imm32；两端和空缺共用默认返回。
    icon_entries = [0xA42B78] + [word(0xA42B84+4*i) for i in range(16)] + [0xA42B78]
    if any(raw[offset(p)] != 0xb8 for p in icon_entries):
        raise ValueError('unexpected status icon dispatcher')
    server = ROOT / 'references/Citris60-Server/src/Citris60.Server'
    return dict(exe_sha256=EXE_HASH, base=hex(base), pvf_sha256=digest((ROOT/'dnf-client/Script.pvf').read_bytes()),
        ranges={k: [[hex(a),hex(b),digest(raw[offset(a):offset(b-1)+1])] for a,b in spans]
                for k,spans in RANGES.items()},
        status=[string(word(0xFECD90+4*i)) for i in range(19)],
        vtable=table(0xD25FE4,20), duration_selector=list(raw[offset(0x938714):offset(0x938726)]),
        visual_constructor=table(0x52506C,18), parameters=table(0x938F70,18), start=table(0x52AFE0,18), attributes=table(0x526410,18),
        animation=table(0x526CC4,17), update_from_one=table(0x529C64,17),
        end_from_one=table(0x529778,16),
        shake=list(raw[offset(0x102A100):offset(0x102A112)]),
        freeze_image_rate=[struct.unpack_from('<f', raw, offset(p))[0]
                           for p in (0xD2BDF4, 0xD29A18, 0xD1BBAC)],
        blind_images=[string(p) for p in (0xD2BDB4, 0xEC0940)],
        blind_image_pushes=[hex(p) for p in (0x523A59, 0x58465C, 0xAA7B41, 0xACCD7C)
                            if raw[offset(p)] == 0x68 and word(p+1) == 0xD2BDB4],
        icon=[word(p+1) for p in icon_entries],
        popup_label_44_to_50=[word(word(0x9E8BFC+4*raw[offset(0x9E8CB8+i-1)])+1)
                              for i in range(0x44,0x51)],
        action_selector=list(raw[offset(0x4C4230):offset(0x4C4241)]),
        action_targets=table(0x4C4220,4),
        udp={hex(i):string(word(0x102B2B0+i*4)) for i in [*range(12,29),0x21]},
        server={p:digest((server/p).read_bytes()) for p in ['Net/PeerRelayServer.cs',
                'Handlers/PartyPvp/PeerNetworkHandlers.cs','Handlers/Dungeon/CombatHandler.cs']},
        scope='静态分派、指令与数据指纹。公式、联机和画面验收范围见 active-status.md。')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check',action='store_true')
    path = ROOT/'docs/resources/evidence/active-status-exe.json'
    data = (json.dumps(evidence(),ensure_ascii=False,indent=2)+'\n').encode()
    if parser.parse_args().check:
        if data != path.read_bytes():
            raise ValueError('active status evidence differs')
    else:
        path.write_bytes(data)
    print(path)
