"""校验职业精通相关指令区间、SKL 入口及已注册普通防具的品级与种类。"""
import argparse
from collections import Counter
import hashlib
import json
import struct

from equipment_effect_evidence import ROOT, Archive, registry, load_pe, EXE_HASH
from equipment_fields_evidence import fields

OUT = ROOT / 'docs/pvf-script/evidence/mastery-exe.json'
RANGES = {
    'equip': (0x4e8500, 0x4e85a0), 'remove': (0x4e8720, 0x4e87c0),
    'skills': (0x4e3e10, 0x4e3e78), 'swordman': (0x792700, 0x792900),
    'armor_select': (0x4e24f0, 0x4e29b6), 'armor_grade': (0x45a8c0, 0x45a950),
    'armor_equipped': (0x5bc2c0, 0x5bc760), 'armor_reset': (0x5bc760, 0x5bcd60),
    'armor_weights': (0x5bcd60, 0x5bcf30), 'armor_static': (0x5bcf30, 0x5bde50),
    'armor_unlearned': (0x5bde50, 0x5be160), 'armor_apply': (0x5be160, 0x5be693),
    'hover_instance': (0x9ca509, 0x9ca53b), 'hover_armor': (0x9cc204, 0x9cc269),
    'hover_slot': (0x5bc260, 0x5bc2b3), 'hover_lines': (0x9c1750, 0x9c2208),
    'hover_speed': (0x9bee40, 0x9bef00),
    'weapon_equipped': (0x4dcbd0, 0x4dcbf2), 'weapon_constructor': (0x6fc160, 0x6fc250),
    'weapon_tables': (0x5c13f0, 0x5c1bcd), 'weapon_attributes': (0x5c10b0, 0x5c11d0),
    'weapon_attack': (0x5c11d0, 0x5c13e3), 'parameters': (0x43a310, 0x43a360),
    'gunner': (0x70b0a0, 0x70b1a0), 'draw': (0x7030b0, 0x7030f0),
}


def build():
    """按本机映像读取普通精通表和虚表，独立检查所有注册防具的根标签。"""
    exe, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert hashlib.sha256(exe).hexdigest() == EXE_HASH
    common = struct.unpack_from('<5i', exe, offset(0xd46468))
    assert common == (187, 185, 172, 173, 174)
    path = ROOT / 'dnf-client/Script.pvf'
    pvf = Archive.open(path)
    report = dict(exe_sha256=EXE_HASH, version=pvf.version,
                  pvf_sha256=hashlib.sha256(path.read_bytes()).hexdigest(), common=common,
                  ranges={k: [hex(v), hex(z), hashlib.sha256(exe[offset(v):offset(z)]).hexdigest()]
                          for k, (v, z) in RANGES.items()}, skills={}, armor={})
    for job in registry(pvf, 'skill/skilllist.lst'):
        skills = {}
        for row in registry(pvf, job['path']):
            name = row['path']
            if 'mastery' in name or 'fightleather' in name or job['id'] == 0 and row['id'] in (27, 35):
                skills[row['id']] = name
        assert set(common) <= set(skills)
        report['skills'][job['id']] = skills
    counts = {key: Counter() for key in ('[coat]', '[shoulder]', '[pants]', '[shoes]', '[waist]')}
    for row in registry(pvf, 'equipment/equipment.lst'):
        doc = {t: v for t, v, _ in fields(pvf.read(row['path']))}
        slot = doc['[equipment type]'][0]
        if slot in counts:
            kind = int(doc['[sub type]'][0])
            assert 0 <= kind < 5 and int(doc['[grade]'][0]) >= 0, row
            counts[slot][kind] += 1
    report['armor'] = {slot: [counter[i] for i in range(5)] for slot, counter in counts.items()}
    return report


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    data = build()
    if parser.parse_args().check:
        assert json.loads(OUT.read_bytes()) == json.loads(json.dumps(data))
    else:
        OUT.write_text(json.dumps(data, ensure_ascii=False, indent=1) + '\n', encoding='utf8')
