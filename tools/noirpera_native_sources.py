"""把已定位的原生创建及原函数中的资源常量补入诺伊佩拉引用闭包，不按连续编号猜依赖。"""
import hashlib
import json
import re
import xml.etree.ElementTree as ET
from pathlib import Path

from audit_death_actions import registry
from pvf_paths import relative
from exe_disasm import load_pe
from noirpera_native_evidence import ROOT
from reference_pvf import Archive

# 每行给出调用者登记域、编号、原入口以及被调工厂的登记域和编号。
CREATIONS = (
    ('passiveobject', 30528, '6C258C', 'monster', 1006),
    ('monster', 1006, '7D9750', 'passiveobject', 30505),
    ('passiveobject', 30069, '6BE570', 'passiveobject', 30056),
    ('monster', 1050, '4FAA40', 'passiveobject', 48012),
    ('monster', 1050, '8723C0', 'passiveobject', 30500),
    ('monster', 1050, '872060', 'passiveobject', 30502),
    ('monster', 1051, '870CF0', 'passiveobject', 30513),
    ('monster', 1051, '870CF0', 'passiveobject', 30514),
    ('monster', 1051, '870CF0', 'passiveobject', 30515),
    ('monster', 1051, '86F0B0', 'monster', 1061),
    ('monster', 1052, '8725E0', 'passiveobject', 30520),
    ('monster', 1052, '8725E0', 'passiveobject', 30521),
    ('monster', 1052, '8725E0', 'passiveobject', 30522),
    ('monster', 1052, '8725E0', 'passiveobject', 30525),
    ('monster', 1052, '8725E0', 'passiveobject', 30527),
    ('monster', 1053, '8710E0', 'passiveobject', 30495),
    ('monster', 1053, '8710E0', 'passiveobject', 30496),
    ('monster', 1053, '8710E0', 'passiveobject', 30497),
    ('monster', 1053, '8710E0', 'passiveobject', 30499),
    ('passiveobject', 30497, '6C60D0', 'passiveobject', 30498),
    ('passiveobject', 30500, '6C3FD0', 'passiveobject', 30501),
    ('passiveobject', 30501, '6C4130', 'passiveobject', 40003),
    ('passiveobject', 30501, '6C4130', 'passiveobject', 30503),
    ('passiveobject', 30503, '6C2370', 'monster', 610),
    ('passiveobject', 30503, '6C1360', 'passiveobject', 30506),
    ('monster', 610, '827940', 'passiveobject', 40008),
    ('passiveobject', 30515, '6C4B10', 'passiveobject', 30070),
    ('passiveobject', 30520, '6C16F0', 'monster', 905),
    ('passiveobject', 30521, '6C1830', 'monster', 905),
    ('monster', 1061, '872DB0', 'passiveobject', 30516),
    ('monster', 905, '7D40B0', 'passiveobject', 30349),
    ('monster', 905, '7D3E40', 'passiveobject', 30351),
    ('monster', 905, '7D40B0', 'passiveobject', 48021),
    ('monster', 1050, '6C1FD0', 'passiveobject', 48042),
    ('passiveobject', 30527, '6C2C80', 'passiveobject', 48037),
    ('monster', 905, '7D40B0', 'monster', 1060),
)

# 外层调度、附层、创建、瞄准和绘制的共用入口不作为副本专属资源根递归。
SHARED_HELPERS = (0x4A6E70,0x4A8C30,0x4A8980,0x522D60,0xAD8290,
                  0x4FA8F0,0x4FAA40,0x4FA3A0,0x4E43F0,0x4DCC00,0xBD2F20,0xBD2EA0,
                  0x4A61A0,0x4A6830,0x4FAB70,0x501530,0x50B870,
                  0x4FAF50,0x4FC5B0,0x4FD040,0x4BBE00,0x507180,0x4CF2A0,0x4EF530,0x944890,0x4A91E0,
                  0x50B180,0x5009D0,0x500D20,0x50BE40,0x507A40,0x5086C0,0x5016A0,0x507EE0,
                  0x501A10,0x500E20,0x5065B0,0x500DD0,0x502080,0x50EAE0,0x4BF9A0)


def native(entry):
    """只遍历已选原生类及范围附加的函数，不把基类全部世界更新器当作本副本专属依赖。"""
    return entry in (0x4C3370,0x4C35D0) or any(lo <= entry < hi for lo, hi in (
        (0x5E0000, 0x6E0000), (0x7B0000, 0x7C0000),
        (0x7D0000, 0x7E9000), (0x824000, 0x82D000), (0x86E900, 0x873000)))


def collect():
    """由固定映像、实际工厂登记和局部反编译的直接调用生成可追溯的补充资源引用。"""
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    evidence = json.loads((ROOT / 'docs/pvf-script/evidence/noirpera-native.json').read_text())
    raw, _, _, off = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert hashlib.sha256(raw).hexdigest() == evidence['exe_sha256']
    tables = {k: registry(pvf, k) for k in ('monster', 'passiveobject')}
    creations = [dict(owner=tables[k][i], entry=entry, kind=kind, factory=index, file=tables[kind][index])
                 for k, i, entry, kind, index in CREATIONS]
    for index in (1050, 1051, 1052, 1053):
        creations.append(dict(owner=tables['monster'][index], entry='86EAB0',
                              kind='passiveobject', factory=30022, file=tables['passiveobject'][30022]))
    resources, unresolved, sounds, unexported = {}, {}, {}, set()
    procedures = {}
    audio_ids = {node.attrib['ID'] for node in ET.fromstring((ROOT / 'dnf-client/audio.xml').read_bytes())}
    # 86EA70 的注册只传优先级。584930 的第七项实际取此 MUSIC 地址。
    va = int.from_bytes(raw[off(0x584a27):off(0x584a27)+4], 'little')
    tag = raw[off(va):off(va)+64].decode('utf-16le').split('\0')[0]
    assert tag == 'M_HELLMONSTER' and tag in audio_ids
    owner = tables['monster'][1053]
    sounds[owner, 0x584930, va] = dict(owner=owner, entry='584930', literal_va=f'{va:X}', tag=tag)
    profiles = list(evidence['monsters'].values()) + list(evidence['passive_objects'].values())
    profiles.extend(dict(profile, path=owner) for profile in evidence['appendages'].values()
                    for owner in profile['owners'])
    for profile in profiles:
        owner = profile['path']
        todo = [int(profile['constructor'], 16)] + [int(v, 16) for v in profile['overrides'].values()]
        todo.extend(int(v, 16) for interface in profile.get('interfaces', {}).values()
                    for v in interface['methods'].values())
        roots = set(todo)
        visited = set()
        while todo:
            entry = todo.pop()
            if entry in visited or (entry not in roots and not native(entry)):
                continue
            visited.add(entry)
            path = ROOT / f'artifacts/noirpera/native/c/{entry:08x}.c'
            if not path.exists():
                unexported.add(f'{entry:X}')
                continue
            text = path.read_text()
            procedures[f'{entry:X}'] = hashlib.sha256(path.read_bytes()).hexdigest()
            todo.extend(int(v, 16) for v in re.findall(r'FUN_([0-9a-f]{8})\(', text))
            for word in re.findall(r'0x([0-9a-f]{6,8})\b', text):
                va = int(word, 16)
                if not 0xD00000 <= va < 0x1020000:
                    continue
                try:
                    start = end = off(va)
                    while end - start < 512 and raw[end:end + 2] != b'\0\0':
                        end += 2
                    literal = raw[start:end].decode('utf-16le')
                except (ValueError, UnicodeDecodeError):
                    continue
                # 本闭包的原资源路径使用 ASCII；虚表地址解成 UTF-16 后可能碰巧连到邻接的 .ani 字符串。
                if not literal.isascii() or any(ord(c) < 32 for c in literal):
                    continue
                key = owner, entry, va
                if literal in audio_ids:
                    sounds[key] = dict(owner=owner, entry=f'{entry:X}', literal_va=f'{va:X}', tag=literal)
                if not literal.lower().endswith(('.ani', '.ptl', '.equ')):
                    continue
                target = literal.lower().replace('\\', '/')
                if target.endswith('.equ'):
                    # 4F7670 和 MOB 的装备声明均从 equipment 根表加载，不拼怪物所在目录。
                    target = 'equipment/' + target.removeprefix('equipment/')
                if target not in pvf.by_path:
                    target = relative(owner, literal)
                if target not in pvf.by_path:
                    unresolved[key] = dict(owner=owner, entry=f'{entry:X}', literal_va=f'{va:X}',
                                           literal=literal, file=target)
                    continue
                resources[key] = dict(owner=owner, entry=f'{entry:X}', literal_va=f'{va:X}',
                                      literal=literal, file=target)
    shared = {}
    for entry in SHARED_HELPERS:
        path = ROOT / f'artifacts/noirpera/native/c/{entry:08x}.c'
        if path.exists():
            shared[f'{entry:X}'] = hashlib.sha256(path.read_bytes()).hexdigest()
        else:
            unexported.add(f'{entry:X}')
    return dict(exe_sha256=evidence['exe_sha256'], pvf_sha256=evidence['pvf_sha256'],
                scope='已定位的原生工厂调用及资源常量；不把引用存在等同于行为已接入或触发成功',
                creations=creations, resources=[resources[k] for k in sorted(resources)],
                sounds=[sounds[k] for k in sorted(sounds)],
                unresolved_resources=[unresolved[k] for k in sorted(unresolved)],
                procedures=dict(sorted(procedures.items())),
                shared_helpers=shared,
                unexported=sorted(unexported))


def main():
    """生成补充声明文件；原 PVF、EXE 和 NPK 都保持只读。"""
    report = collect()
    path = ROOT / 'docs/pvf-script/evidence/noirpera-native-sources.json'
    path.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n')
    print(len(report['creations']), '条创建，', len(report['resources']), '项资源常量，', len(report['unexported']), '项待导出')


if __name__ == '__main__':
    main()
