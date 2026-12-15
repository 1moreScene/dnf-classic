"""核对同版本的经验表、进度、NUDP 升级通知、HUD 和 Citris60-Server 源码。"""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import tempfile

from exe_disasm import ROOT, export, load_pe
from ui_resources import EXE_HASH

RANGES = [
    (0x44DE2A, 0x44DE43), (0x8FE0E9, 0x8FE12D),
    (0x42C484, 0x42C4F2), (0x42C5C0, 0x42C9DE),
    (0x423642, 0x423691), (0x423DA3, 0x423F00),
    (0x42573B, 0x42576C), (0x4257B1, 0x425839), (0x428E71, 0x428F6A),
    (0x440420, 0x440477), (0x445EBF, 0x445ED3), (0x449060, 0x44906D),
    (0x4DE3C0, 0x4DE425), (0x4DE697, 0x4DE765), (0x7A8090, 0x7A80DC),
    (0x427A5A, 0x427CDF), (0x4E8500, 0x4E865E), (0x4E8720, 0x4E8780),
    (0x4BFF24, 0x4BFF8B), (0x4DA080, 0x4DA134),
    (0x706660, 0x70667D), (0x75E420, 0x75E450),
    (0x7A6D50, 0x7A6D97), (0x7A6DA0, 0x7A6DE7),
    (0x4A8E70, 0x4A8E8F), (0x4BE060, 0x4BE22C), (0x4BEC30, 0x4BED77),
    (0x72C3D0, 0x72C3D9), (0x4CF2A0, 0x4CF2B9), (0x4EF6D2, 0x4EF6E2),
    (0x40FA20, 0x40FA3C), (0x4559C0, 0x4559D8), (0x4559E0, 0x4559FB),
    (0x455B30, 0x455B4A), (0x455B50, 0x455B6D), (0x93FE10, 0x93FF5B),
    (0x9425DB, 0x9425FF), (0x944006, 0x9441DC),
    (0xA53B29, 0xA53C9F), (0x43F720, 0x43F749),
    (0x428A3C, 0x428A74), (0x404710, 0x404757), (0x40FF20, 0x40FF2A),
    (0x440520, 0x440530), (0xA4BDBB, 0xA4BDCB), (0xA4C129, 0xA4C1EC),
    (0xBB6900, 0xBB6922), (0xBB6930, 0xBB69AE), (0xBB69F0, 0xBB6AB9),
    (0xBB6AC0, 0xBB6B75), (0xBB6D10, 0xBB6F39), (0x40FD00, 0x40FD2F),
    (0xA54076, 0xA54237), (0xA54F20, 0xA54F4D), (0xA55173, 0xA5549C),
    (0xA559C7, 0xA55AA4), (0xBCF120, 0xBCF126), (0xBCF130, 0xBCF136),
    (0x56D5E0, 0x56D619), (0xA525FB, 0xA52744),
    (0x424E64, 0x424EBF), (0x56D570, 0x56D58F), (0x4B9740, 0x4B9BAA),
    (0x4A1690, 0x4A17E8), (0x4A7890, 0x4A7939), (0x4A77D0, 0x4A7836),
    (0x51F090, 0x51F1FB), (0x4083D0, 0x4083D7), (0x521B70, 0x521C06),
    (0x522D60, 0x522DFA), (0x4A8980, 0x4A8B0C), (0x609D20, 0x609D30),
    (0x4A6B90, 0x4A6BA8), (0x4A6E70, 0x4A72F4), (0x6B598B, 0x6B59A9),
]


def main():
    """只读本机来源，检查时在临时目录生成并逐项比较。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('server', type=Path, help='完整 Citris60-Server 目录')
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    exe = ROOT/'raw-exe/DNF.exe'
    raw, _, _, offset = load_pe(exe)
    assert hashlib.sha256(raw).hexdigest() == EXE_HASH
    assert (args.server/'config/sp_table.etc').read_text('utf8') == (ROOT/'config/sp_table.etc').read_text('utf8')
    sources = ['Services/GameServices.cs', 'Data/Character/CharacterStore.Experience.cs',
               'Rules/World/ExperienceAndFatigueRules.cs', 'Rules/World/CharacterGrowthAndSkills.cs',
               'Handlers/Dungeon/MonsterExperienceHandler.cs', 'Handlers/Core/CharacterHandlers.cs',
               'Rules/World/WorldAndPvpPackets.cs', 'Proto/Core/CitrisCompat.cs', 'Proto/PacketIds.cs',
               'Session/Town/TownPresence.cs', 'Session/Town/ServerSession.Stamina.cs']
    paths = ['config/sp_table.etc'] + ['src/Citris60.Server/' + p for p in sources]
    checks = {0xD1CB34 + 0x04: 0x942550, 0xD1CB34 + 0x20: 0x4559C0, 0xD1CB34 + 0x24: 0x4559E0,
              0xD1CB34 + 0x44: 0x93FD00, 0xD1CB34 + 0x50: 0x455B30, 0xD1CB34 + 0x54: 0x455B50,
              0x946AF4 + 15 * 4: 0x944006, 0xD248F4 + 0x18: 0x4A6E70,
              0xD248F4 + 0x20: 0x4A8980, 0xD248F4 + 0x4C: 0x4083D0,
              0xD248F4 + 0x58: 0x4A77D0, 0xD248F4 + 0x64: 0x609D20,
              0xD248F4 + 0x100: 0x4A6B90}
    # 423620 的通知分派、440420 的模式表和房间列表模块的 RTTI。
    for opcode, handler in {2: 0x423C7C, 4: 0x4257B1, 14: 0x427A5A, 21: 0x428E71, 37: 0x42C484}.items():
        checks[0x438438 + 4 * opcode] = handler
    checks[0x440478] = checks[0x440478 + 7 * 4] = 0x440463
    locator = struct.unpack_from('<I', raw, offset(0xD1BB10 - 4))[0]
    checks[0xD1BB10 - 4] = locator
    checks[locator + 12] = 0xFB46D0 - 8
    assert raw.startswith(b'.?AVCNRoomListModule@@\0', offset(0xFB46D0))
    # 逐张核对职业虚表。魔法师的 HP 写入有独立入口，随后转入公共调用。
    for table in (0xDF1844, 0xDF2044, 0xDF2844, 0xDF304C, 0xDF389C):
        for slot, method in {
            0x240: 0x7A6D50, 0x244: 0x7A6D60, 0x368: 0x7A6880, 0x36C: 0x4CF6D0,
            0x40C: 0x4BE060, 0x410: 0x72C3D0 if table == 0xDF304C else 0x4CF2A0,
            0x414: 0x4BEC30, 0x418: 0x4BF320, 0x41C: 0x7A6DA0, 0x420: 0x7A6DB0,
            0x5D8: 0x4DF050, 0x5E0: 0x4E4EA0, 0x5E4: 0x4DD440, 0x5EC: 0x4DE3C0,
            0x43C: {0xDF2844: 0x706660, 0xDF389C: 0x75E420}.get(table, 0x4E8500),
            0x444: 0x4E8720, 0x44C: 0x4DEB40,
            0x5F0: 0x4DA080, 0x5F4: 0x7A8090,
        }.items():
            checks[table + slot] = method
    for va, target in checks.items():
        assert struct.unpack_from('<I', raw, offset(va))[0] == target, hex(va)
    assert struct.unpack_from('<f', raw, offset(0xD1F8E0))[0] == 100.0
    strings = {0xD1ADDC: 'Sprite/Interface/Base.img', 0xEBB6CC: 'HP:%d/%d', 0xEBB6B8: 'MP:%d/%d',
               0xD10D3C: 'STAMINA_RECOVER', 0xD188C0: 'Stamina %d', 0xD17A2C: 'QuestNumber %d',
               0xD1F600: 'ExpTable.tbl', 0xD0EEA8: 'SP_GET', 0xD1660C: '(%s:%d+',
               0xD16600: '%s:%d', 0xD165FC: ')', 0xD0CB44: 'LEVEL_UP',
               0xD254B0: 'Common/CommonEffect/Animation/LevelUp.ani',
               0xD25458: 'Common/CommonEffect/Animation/Blast1.ani',
               0xD25400: 'Common/CommonEffect/Animation/Blast2.ani'}
    for va, text in strings.items():
        assert raw.startswith((text + '\0').encode('utf-16le'), offset(va))
    with tempfile.TemporaryDirectory() as directory:
        temp = Path(directory)/'experience-exe.json'
        export(exe, RANGES, temp)
        evidence = json.loads(temp.read_text('utf8'))
        for entry in evidence['ranges']:
            assert all(i['mnemonic'] != '.byte' for i in entry.pop('instructions'))
        evidence['pointers'] = {hex(k): hex(v) for k, v in checks.items()}
        evidence['strings'] = {hex(k): v for k, v in strings.items()}
        language = (ROOT/'dnf-client/native/ui-numbered-zh.str').read_bytes()
        evidence['numbered_zh_sha256'] = hashlib.sha256(language).hexdigest()
        evidence['hud_strings'] = [line for line in language.decode('gbk').splitlines()
                                   if line.partition('>')[0] in ('190', '194', '652', '42182')]
        assert len(evidence['hud_strings']) == 4
        evidence['server_sha256'] = {p: hashlib.sha256((args.server/p).read_bytes()).hexdigest() for p in paths}
        evidence['pvf_sha256'] = hashlib.sha256((ROOT/'dnf-client/Script.pvf').read_bytes()).hexdigest()
        temp.write_text(json.dumps(evidence, indent=2) + '\n', encoding='utf8')
        for path in (temp, temp.with_suffix('.txt')):
            dest = ROOT/'docs/resources/evidence'/path.name
            if args.check:
                assert dest.read_text('utf8') == path.read_text('utf8'), dest
            else:
                dest.write_text(path.read_text('utf8'), encoding='utf8', newline='\n')


if __name__ == '__main__':
    main()
