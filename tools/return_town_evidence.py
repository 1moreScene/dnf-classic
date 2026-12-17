"""从本地 EXE、两份 PVF 及 Citris60-Server 复核放弃地下城和体力规则的证据。"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import struct
import sys

from exe_disasm import ROOT, load_pe
from ui_resources import EXE_HASH

sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive

SOURCES = """
Rules/Dungeon/DungeonAdmissionAndMonsters.cs Handlers/Dungeon/DungeonEntryHandler.cs
Handlers/Dungeon/CombatHandler.cs Handlers/Dungeon/DungeonSelectionHandler.cs
Handlers/Core/TownAndTutorialHandlers.cs Session/Town/ServerSession.Stamina.cs
Session/PartyPvp/PartyRun.cs Session/Town/ServerSession.MainLoop.cs
Handlers/Core/CharacterHandlers.cs Data/Character/CharacterStore.DungeonState.cs
Handlers/Dungeon/DungeonRoomsHandler.cs Session/Town/ServerSession.EventAndSiege.cs
Rules/World/WorldAndPvpPackets.cs Rules/World/ExperienceAndFatigueRules.cs
Data/Inventory/CharacterStore.Premium.cs Rules/Items/CreaturePremiumAndMiscRules.cs
Proto/Core/RequestPackets.cs Data/Dungeon/DungeonLoader.cs Proto/PacketIds.cs
""".split()


def digest(data):
    """记录原始字节的 SHA-256。"""
    return hashlib.sha256(data).hexdigest()


def client():
    """核对菜单跳表、命令与通知分派、五个职业共用的写体力和重算入口。"""
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert digest(raw) == EXE_HASH

    def word(address):
        """按原映像虚拟地址读取小端指针。"""
        return struct.unpack_from('<I', raw, offset(address))[0]

    menu = [word(0x95478C + 16), word(0x9547F4 + 16), word(0x95480C + 8)]
    assert menu == [0x95456E, 0x9545F9, 0x95464A], menu
    commands = {i: word(0x41FFF0 + 4 * raw[offset(0x4202B8 + i - 1)]) for i in [45, 75, 142]}
    assert commands == {45: 0x4177FD, 75: 0x41A1BC, 142: 0x41FFD5}, commands
    notifications = {i: word(0x438438 + i * 4) for i in [3, 4, 23, 24, 31, 33, 36]}
    assert notifications == {3: 0x42566A, 4: 0x4257B1, 23: 0x42914B, 24: 0x429427,
                             31: 0x42AF89, 33: 0x42BA89, 36: 0x42C2DB}, notifications
    for table in (0xDF1844, 0xDF2044, 0xDF2844, 0xDF304C, 0xDF389C):
        assert (word(table + 0x5F4), word(table + 0x5EC)) == (0x7A8090, 0x4DE3C0)
    # 原通知 29、HUD 绘制、线性插值、词条和提示框调用目标。
    for address, target in [(0x42A45F, 0x56D750), (0xA54239, 0xA489A0), (0xA489F2, 0xBC7400),
                            (0xA556FE, 0xB2EB90), (0xA55853, 0xA52420)]:
        assert raw[offset(address)] == 0xE8
        assert (address + 5 + word(address + 1)) & 0xffffffff == target
    assert word(0xA556FA) == 193
    assert struct.unpack_from('<f', raw, offset(0xA489EE))[0] == 81
    ranges = [(0x956B75, 0x956BDB), (0x95039B, 0x9505E8), (0xA4E930, 0xA4E974),
              (0x9509FA, 0x950A4C), (0x950A90, 0x950C8A), (0x43FDE0, 0x43FE0F),
              (0x954010, 0x9546C8), (0x9A5F30, 0x9A5FB3), (0xA1BE33, 0xA1BF0C),
              (0x412103, 0x41222A), (0x4177FD, 0x41787C), (0x4294D0, 0x429598),
              (0x42566A, 0x425839), (0x42BA89, 0x42BB35), (0x7A8090, 0x7A80DC),
              (0x4DE3C0, 0x4DE765), (0x42C2DB, 0x42C3C0), (0xA29220, 0xA292E7),
              (0x4113EE, 0x411410), (0x42A3E4, 0x42A464), (0x56D750, 0x56D960),
              (0xA47DB0, 0xA47E64), (0xA489A0, 0xA48A66), (0xBC7400, 0xBC742A),
              (0xA5564D, 0xA55858), (0x56D5E0, 0x56D619), (0x442860, 0x4428A8)]
    return dict(sha256=digest(raw), menu=list(map(hex, menu)),
                command={str(i): hex(v) for i, v in commands.items()},
                notification={str(i): hex(v) for i, v in notifications.items()},
                ranges={f'{a:X}..{b:X}': digest(raw[offset(a):offset(b)]) for a, b in ranges})


def catalog(pvf):
    """展开两个登记表。仅按入场规则涉及的标签分类，名称只供查阅。"""
    def paths(folder):
        """保留列表原始大小写和编号。"""
        text = pvf.read(f'{folder}/{folder}.lst').decode('cp949')
        return {int(i): folder + '/' + p for i, p in re.findall(r'(\d+)\s+`([^`]+)`', text)}

    names = dict(line.split('>', 1) for line in (ROOT / 'dnf-client/Strings/dungeon.txt')
                 .read_text('gb18030', errors='replace').splitlines() if '>' in line)
    worlds = {}
    for world, path in paths('worldmap').items():
        source = pvf.read(path).decode('cp949')
        pairs = re.search(r'\[dungeon\](.*?)\[/dungeon\]', source, re.S)[1].split()
        for i, condition in zip(pairs[::2], pairs[1::2], strict=True):
            worlds.setdefault(int(i), []).append([world, int(condition)])
    rows = []
    registered = paths('dungeon')
    for i, path in sorted(registered.items()):
        raw = pvf.read(path)
        lines = raw.decode('cp949').splitlines()
        tags = {tag: lines[n + 1].strip('`') for n, tag in enumerate(lines)
                if tag in ('[ancient dungeon]', '[dimension dungeon]', '[event dungeon]',
                           '[blood dungeon]', '[dungeon type]', '[powerwar dungeon]',
                           '[hell dungeon]', '[fatigue]', '[fatigue result]')}
        name = lines[lines.index('[name]') + 1]
        tutorial = path.lower() == 'dungeon/tutorial/tutorial.dgn'
        exempt = ('tutorialActive' if tutorial else
                  'tower of death' if tags.get('[dungeon type]') == 'tower of death' else
                  '[blood dungeon]' if tags.get('[blood dungeon]') == '1' else
                  next((t for t in ('[event dungeon]', '[ancient dungeon]', '[dimension dungeon]')
                        if int(tags.get(t, 0))), None))
        rows.append(dict(id=i, name=names.get(name[4:-1], name.strip('`')), path=path,
                         worldmap=worlds.get(i, []), tags=tags, exempt=exempt,
                         uses_fatigue=exempt in (None, '[ancient dungeon]', '[dimension dungeon]'),
                         sha256=digest(raw)))
    assert worlds.keys() <= registered.keys()
    assert (len(rows), len(worlds), sum(r['exempt'] is None for r in rows)) == (64, 57, 51)
    extra = sorted({p for p in pvf.by_path if p.endswith('.dgn')} - {p.lower() for p in registered.values()})
    return dict(dungeons=rows, unregistered=extra)


def main():
    """对比原包与项目包，检查时不改写证据文件。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path, help='含 Citris60-Server 和 Citris60-1.1.0-full 的目录')
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    exe = client()
    base = args.root / 'Citris60-Server/src/Citris60.Server'
    server = {p: digest((base / p).read_bytes()) for p in SOURCES}
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    other = Archive.open(args.root / 'Citris60-1.1.0-full/Citris-60/Script.pvf')
    assert (pvf.version, pvf.guid) == (other.version, other.guid)
    relevant = {p for p in pvf.by_path.keys() | other.by_path.keys() if p.startswith(('dungeon/', 'worldmap/'))}
    for p in sorted(relevant):
        assert pvf.read(p) == other.read(p), p
    info = dict(version=pvf.version, guid=pvf.guid, equal_files=len(relevant),
                project=digest(pvf.data), original=digest(other.data))
    value = dict(exe=exe, server=server, pvf=info, **catalog(pvf))
    target = ROOT / 'docs/resources/evidence/return-town.json'
    if args.check:
        assert json.loads(target.read_text('utf8')) == value
    else:
        target.parent.mkdir(exist_ok=True)
        target.write_text(json.dumps(value, ensure_ascii=False, indent=2) + '\n', encoding='utf8')
    print(info, len(value['dungeons']), len(value['unregistered']))


if __name__ == '__main__':
    main()
