"""复核同版卡片、配方、镶嵌来源、2D 和 TRY_ENCHANT 收发。"""
import argparse
import hashlib
import json
from equipment_effect_evidence import ROOT, Archive, registry, load_pe, EXE_HASH
from equipment_fields_evidence import fields

OUT = ROOT / 'docs/pvf-script/evidence/enchant-exe.json'
RANGES = {
    'learn': (0x48a5cb, 0x48a6c5), 'use_stackable': (0x48915b, 0x4891be),
    'reply47': (0x417aa0, 0x417c45), 'expert_job': (0x424d13, 0x424d72),
    'recipes219': (0x437d81, 0x437ed3), 'self_window': (0xa38a40, 0xa38b0d),
    'stk_ability': (0x8d9a47, 0x8d9af3), 'card_slots': (0x58ad30, 0x58aee0),
    'recipe': (0x8d2a10, 0x8d2bbd), 'card_material': (0x58aaa0, 0x58ab6b),
    'exj': (0x8cc984, 0x8ccc00), 'level': (0x56f3b0, 0x56f3fd),
    'rate': (0xa36900, 0xa3698c), 'rate_row': (0xa394b0, 0xa394f2),
    'confirm_self': (0x9bbd89, 0x9bbefc), 'request_self': (0x9baec0, 0x9baef1),
    'request179': (0xa356f0, 0xa357a0), 'reply179': (0x41e479, 0x41e651),
    'tooltip_enchant': (0x9ca1e0, 0x9ca26c), 'tooltip_color': (0x9c3e70, 0x9c3ee6),
    'tooltip_strength': (0x9c46e1, 0x9c471a), 'tooltip_element': (0x9c6690, 0x9c6726),
    'attack': (0x46b550, 0x46b7b8), 'attributes': (0x46b7d0, 0x46ba90),
    'skills': (0x4f1208, 0x4f159c), 'dispatch': (0x46c030, 0x46c267),
    'cooldown': (0x463cea, 0x463d16), 'send': (0x4645bb, 0x4646a4),
    'receive': (0x946318, 0x9464ca), 'resolve': (0x46c2a4, 0x46c42f),
    'stat': (0x46d79a, 0x46d851), 'restore': (0x46d851, 0x46d9b2),
}


def build():
    """按文件实际词元区分字符串参数和标签，记录版本、来源、关键分支及逐项声明。"""
    exe, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert hashlib.sha256(exe).hexdigest() == EXE_HASH
    table = exe[offset(0x4202b8) + 179 - 1]
    a = offset(0x41fff0 + table * 4)
    assert int.from_bytes(exe[a:a + 4], 'little') == 0x41e479
    assert exe[offset(0x46c217):offset(0x46c21a)] == bytes.fromhex('8d4f03')
    path = ROOT / 'dnf-client/Script.pvf'
    pvf = Archive.open(path)
    report = dict(exe_sha256=EXE_HASH, version=pvf.version,
                  pvf_sha256=hashlib.sha256(path.read_bytes()).hexdigest(),
                  ranges={k: [hex(v), hex(z), hashlib.sha256(exe[offset(v):offset(z)]).hexdigest()]
                          for k, (v, z) in RANGES.items()}, cards={}, jewels={}, recipes={})
    for row in registry(pvf, 'stackable/stackable.lst'):
        raw = pvf.read(row['path'])
        if b'[enchant]' not in raw.lower():
            continue
        doc = {t: (v, c) for t, v, c in fields(raw)}
        key = str(row['id'])
        if '[enchant]' in doc:
            ability = doc['[enchant]'][1]
            if doc['[stackable type]'][0][0] == '[avatar jewel]':
                if any(t == '[if]' for t, _, _ in ability):
                    report['jewels'][key] = ability
            else:
                report['cards'][key] = [doc['[string data]'][0][1:], ability]
        elif doc['[string data]'][0] == ['[enchant]']:
            report['recipes'][key] = doc['[int data]'][0]
    assert tuple(len(report[k]) for k in ('cards', 'jewels', 'recipes')) == (97, 6, 128)
    job = next(r for r in registry(pvf, 'character/expertjob.lst') if r['id'] == 1)
    exj = {t: v for t, v, _ in fields(pvf.read(job['path']))}
    rows = exj['[items]']
    assert len(rows) == 95 * 4
    learned = {rows[i+1]: rows[i+2] for i in range(0, len(rows), 4) if rows[i+1] in report['recipes']}
    assert len(learned) == 90
    for recipe, card in learned.items():
        v = report['recipes'][recipe]
        n = 1 + int(v[0]) * 2
        assert card in report['cards'] and card in v[1:n:2]
        assert v[n:] == ['0', '1', *exj['[skill]'], '2']
    report['enchanter'] = dict(path=job['path'], fields=exj, quests={}, skills={})
    for quest in registry(pvf, 'quest/quest.lst'):
        if str(quest['id']) in exj['[clear quests]']:
            report['enchanter']['quests'][quest['id']] = dict(
                path=quest['path'], fields={t: v for t, v, _ in fields(pvf.read(quest['path']))})
    for group in registry(pvf, 'skill/skilllist.lst'):
        path = next(s['path'] for s in registry(pvf, group['path']) if str(s['id']) == exj['[skill]'][0])
        data = {t: v for t, v, _ in fields(pvf.read(path))}
        report['enchanter']['skills'][group['id']] = dict(path=path, level=data['[required level]'])
    assert len(report['enchanter']['skills']) == 6 and len(report['enchanter']['quests']) == 2
    return report


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    data = build()
    if parser.parse_args().check:
        assert json.loads(OUT.read_bytes()) == json.loads(json.dumps(data))
    else:
        OUT.write_text(json.dumps(data, ensure_ascii=False, indent=1) + '\n', encoding='utf8')
