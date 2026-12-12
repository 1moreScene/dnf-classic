"""登记通用角色动作的同版本入口与前置缺口；不把声明、虚表或局部反汇编当作执行机制已还原。"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import struct
import sys
import tempfile
import zipfile

from exe_disasm import ROOT, export, load_pe
from ui_resources import EXE_HASH

sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive

RANGES = [
    (0x4B1170, 0x4B11F4),
    (0x4B3037, 0x4B30AA),
    (0x4A85A0, 0x4A8620),
    (0x4BF900, 0x4BF95E),
]
JOBS = [
    'character/swordman/swordman.chr', 'character/fighter/fighter.chr',
    'character/gunner/gunner.chr', 'character/gunner/atgunner.chr',
    'character/mage/mage.chr', 'character/priest/priest.chr',
]


def digest(raw):
    """将每条证据绑定到实际读取的原始正文，不把文件名当作版本。"""
    return hashlib.sha256(raw).hexdigest()


def describe_class(raw, offset, table):
    """读取已定位虚表的完整对象定位器和继承类型，只记录布局事实。"""
    locator = struct.unpack_from('<I', raw, offset(table - 4))[0]
    _, _, _, descriptor, hierarchy = struct.unpack_from('<5I', raw, offset(locator))
    _, _, count, array = struct.unpack_from('<4I', raw, offset(hierarchy))

    def type_name(address):
        """只读取 RTTI 的零结尾 ASCII 名称，不赋予类型名之外的运行语义。"""
        return raw[offset(address) + 8:offset(address) + 168].split(b'\0', 1)[0].decode('ascii')

    bases = []
    for item in struct.unpack_from(f'<{count}I', raw, offset(array)):
        bases.append(type_name(struct.unpack_from('<I', raw, offset(item))[0]))
    methods = struct.unpack_from('<80I', raw, offset(table))
    return dict(vtable=f'0x{table:08X}', type=type_name(descriptor), bases=bases,
                methods=[dict(slot=f'0x{i * 4:X}', address=f'0x{value:08X}')
                         for i, value in enumerate(methods)])


def produce(destination, server_archive):
    """固化 EXE、六职业档案和本地参考服务端；未完成调用链明确标为待证实。"""
    exe = ROOT / 'raw-exe/DNF.exe'
    raw, _, _, offset = load_pe(exe)
    if digest(raw) != EXE_HASH:
        raise ValueError('EXE version differs')
    export(exe, RANGES, destination)
    report = json.loads(destination.read_text(encoding='utf-8'))
    pvf_path = ROOT / 'dnf-client/Script.pvf'
    archive = Archive.open(pvf_path)
    report['pvf_sha256'] = digest(pvf_path.read_bytes())
    report['scripts'] = [dict(path=path, sha256=digest(archive.read(path))) for path in JOBS + [
        'skill/swordmanskill.lst', 'skill/swordman/upperslash.skl',
        'character/swordman/attackinfo/attack1.atk',
        'character/swordman/attackinfo/jumpattack.atk',
    ]]
    report['classes'] = [describe_class(raw, offset, table) for table in [0xD0A8C4, 0xDF1844]]
    if [item['type'] for item in report['classes']] != ['.?AVCNRDVirtualCharacter@@', '.?AVCNSwordman@@']:
        raise ValueError('RTTI version differs')
    report['server_archive'] = dict(path=str(server_archive.resolve()), sha256=digest(server_archive.read_bytes()), files=[])
    with zipfile.ZipFile(server_archive) as source:
        for name in [
            'Handlers/Core/TownAndTutorialHandlers.cs', 'Session/Town/TownPresence.cs',
            'Handlers/PartyPvp/PeerNetworkHandlers.cs', 'Net/PeerRelayServer.cs',
            'Handlers/Dungeon/CombatHandler.cs', 'Handlers/Items/SkillHandlers.cs',
        ]:
            path = 'Citris60-Server/src/Citris60.Server/' + name
            data = source.read(path)
            report['server_archive']['files'].append(dict(path=path, sha256=digest(data), bytes=len(data)))
    report['scope'] = 'Initial prerequisites and fixed-version entry inventory only. No action mechanism, input timing, physics, hit or network equivalence claim.'
    report['confirmed'] = [
        'The PVF has six actual job CHR files. Their declared motions are data sources, not proof of action-state execution rules.',
        'CNRDVirtualCharacter RTTI at vtable D0A8C4 lacks the IRDCharacter/IRDActiveObject/IRDCollisionObject bases present in CNSwordman at DF1844. Reusing preview rendering alone does not instantiate a live gameplay actor.',
        'CNSwordman virtual slot FC maps to 4BF900, which invokes common animation setter 4A85A0 and then applies further animation timing through ADE170. The exact runtime property/scale chain still requires investigation.',
        'The local reference server archive contains town position handling, USER_MOVE notification 22 construction, peer network/relay and dungeon combat handlers. This is reference server code, not proof of an unmodified official server.',
    ]
    report['unresolved'] = [
        'Input key down/up, double-tap window, focus loss and allowed-action gates by scene/state.',
        'Movement-property production, time units, rounding, diagonal movement, passability and collision consumers.',
        'Jump initiation/vertical integration, air steering, landing and jumpattack lifecycle.',
        'Attack-chain entry, buffering/cancellation, equipment animation speed, active hit frames and hit deduplication.',
        'Skill command lookup, UpperSlash entry/static/level consumers, costs, cooldown and cancel conditions.',
        'Controlling client and server responsibilities, action send/receive, peer relay and hit settlement.',
    ]
    destination.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')


def main():
    """输出初始调研清单或独立重建核对；不改写游戏资源，也不启动原客户端。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--server-archive', type=Path, required=True)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    destination = ROOT / 'docs/resources/evidence/character-actions-exe.json'
    if args.check:
        with tempfile.TemporaryDirectory(prefix='character-actions-evidence-') as folder:
            candidate = Path(folder) / destination.name
            produce(candidate, args.server_archive)
            for suffix in ['.json', '.txt']:
                if candidate.with_suffix(suffix).read_bytes() != destination.with_suffix(suffix).read_bytes():
                    raise ValueError('character action entry evidence differs')
    else:
        produce(destination, args.server_archive)
    print(json.dumps(dict(ranges=len(RANGES), checked=args.check, scope='initial research; mechanisms unresolved')))


if __name__ == '__main__':
    main()
