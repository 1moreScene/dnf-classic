"""核对物品箱入口、窗口、协议与本机 Citris60-Server，按需重打包窗口素材。"""
from pathlib import Path
import argparse
import json
from character_resources import build
from exe_disasm import ROOT, load_pe
from ui_resources import EXE_HASH, sha
from version_manifest import load_sources

RANGES = [
    (0x48A400, 0x48A711), (0x595831, 0x595872), (0xD373C4, 0xD37490),
    (0x58B7A0, 0x58B9E5), (0x58BD30, 0x58BD54), (0x428082, 0x4280C5),
    (0x483A20, 0x483A89), (0xD1ABE0, 0xD1AC30), (0x992EA7, 0x992F17), (0x999950, 0x999AD6),
    (0x9BD660, 0x9BE332), (0x9B1470, 0x9B19F9), (0x486370, 0x486422),
    (0x4897D0, 0x489884), (0x410800, 0x41081F), (0x41AC1D, 0x41AEB0),
    (0x4404E8, 0x440606), (0xBB1B10, 0xBB1B3A), (0xEB13DC, 0xEB14A4),
]
FILES = ['Proto/PacketIds.cs', 'Proto/Core/RequestPackets.cs', 'Handlers/Items/ItemLockHandlers.cs',
         'Handlers/Items/ItemResealHandlers.cs', 'Data/Inventory/CharacterStore.ItemLocksAndTimed.cs',
         'Data/CharacterStore.Core.cs', 'Rules/Items/EquipmentAndConsumableRules.cs',
         'Session/Town/ServerSession.MainLoop.cs']


def main():
    """固定 EXE 指纹，单独核对可选的完整参考服和客户端目录。"""
    parser = argparse.ArgumentParser()
    parser.add_argument('--server', type=Path)
    parser.add_argument('--assets', action='store_true')
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert sha(raw) == EXE_HASH
    index = raw[offset(0x4202B8 + 83)]
    entry = offset(0x41FFF0 + index * 4)
    assert int.from_bytes(raw[entry:entry+4], 'little') == 0x41AC1D
    report = dict(exe=EXE_HASH, ranges={f'{a:08X}..{b:08X}': sha(raw[offset(a):offset(b)]) for a, b in RANGES})
    path = ROOT / 'docs/resources/evidence/item-box.json'
    if args.server:
        report['Citris60-Server'] = {p: sha((args.server / 'src/Citris60.Server' / p).read_bytes()) for p in FILES}
    elif args.check:
        report['Citris60-Server'] = json.loads(path.read_text('utf8'))['Citris60-Server']
    else:
        parser.error('需要完整参考服务端 --server')
    if args.check:
        assert json.loads(path.read_text('utf8')) == report
    else:
        path.write_text(json.dumps(report, indent=2) + '\n', encoding='utf8')
    if args.assets:
        build(load_sources()['client'], ROOT / 'dnf-client', {'sprite/interface/disjointshopwindow.img'},
              'item-box-resources.json', prefix='item_box')


if __name__ == '__main__':
    main()
