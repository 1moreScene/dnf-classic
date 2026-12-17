"""对照本地原始和项目 PVF，输出注册清单、消耗品声明与原程序代码区间摘要。"""
import collections
import csv
import json
import re
import struct
import zlib
from datetime import datetime, timezone
from item_script_research import ROOT, Archive, REGISTRIES, decode, digest, lex, load_pe, load_sources, registry

DOC = ROOT / "docs/pvf-script"
RECOVERY = ("[hp recovery]", "[mp recovery]", "[active status recovery]", "[except status recovery]")
OTHER = ("[stat change]", "[my status]", "[monster summons]", "[consume item]", "[use item emoticon index]", RECOVERY[-1])
DESCRIPTIVE = set(re.findall(r'\[.*?\]', '[name][name2][grade][rarity][weight][attach type][usable job][/usable job][icon][icon mark][field image][price][value][medal][flavor text][explain][item group name][stack limit][move wav][minimum level][cool time][cooltime group][stackable type]'))
RANGES = {
    "factory": (0x5956A0, 0x595A39), "factory_jump": (0x596D2C, 0x596D5C),
    "particle_init": (0x456850, 0x45696F), "particle_load": (0x93B340, 0x93B390),
    "particle_release": (0x48037F, 0x480396), "remove_branch": (0x47F25A, 0x47F266),
    "summon_parse": (0x8D995E, 0x8D9A53), "summon_use": (0x47FA0F, 0x47FADC),
    "summon_actor": (0x47D390, 0x47D6E6), "summon_npc": (0x4F85E0, 0x4F86F8),
    "experience_parse": (0x8D8A92, 0x8D8ABF), "experience_effect": (0x47FDF0, 0x47FF30),
    "restore_effect": (0x437127, 0x4371BD), "settlement": (0x42BC8A, 0x42BE90),
    "npc_name": (0x4A2F1F, 0x4A3026), "npc_height": (0xAD61F0,0xAD6368),
    "npc_parse": (0x8FA711, 0x8FA798), "npc_init": (0x4A4DC0, 0x4A4E66),
    "npc_animation": (0x4A4630, 0x4A47E0), "npc_image": (0x4A4BA0, 0x4A4C56),
    "consume_item": (0x8D9B28, 0x8D9BC3), "disable": (0x8D9D93, 0x8D9DB1),
    "maintenance": (0x8D8A00, 0x8D8A55),
    "npc_receive": (0x94546D, 0x945597), "npc_factory": (0x4A4A50, 0x4A4AE0),
    "npc_time": (0x4A2600, 0x4A261D), "npc_fade": (0x4A39BA, 0x4A3A29),
    "npc_uid": (0x51E7F0, 0x51E88A), "exp_check": (0x47DCE0, 0x47DDF0),
    "exp_tick": (0x47E38C, 0x47E549), "exp_icon": (0x47FF30, 0x480012),
    "icon_add": (0xA562F0, 0xA56536), "icon_draw": (0xA4F9B0, 0xA4FDB0),
    "icon_tip": (0x9E89A0, 0x9E89EA),
    "STK": (0x8D91BC, 0x8D9467), "status": (0x8D1040, 0x8D1291),
    "instance": (0x480884, 0x480AC0), "input": (0x48A400, 0x48A58C),
    "tower": (0x483BE0, 0x483C09), "silence_end": (0x4E2130, 0x4E2173),
    "qualification": (0x4C73F0, 0x4C767C), "type": (0x47D840, 0x47D9BC),
    "send": (0x489040, 0x48925B), "reply": (0x417AA0, 0x417BC0),
    "peer": (0x4C6BB0, 0x4C6C80), "receive": (0x945A97, 0x945B12),
    "apply": (0x47F700, 0x47FA22), "percent": (0x47E1A0, 0x47E38C),
    "fixed": (0x47E6A0, 0x47E92D), "remove": (0x47EBB0, 0x47F51E),
    "remove_update": (0x5BAD70, 0x5BB031), "hp": (0x5AE850, 0x5AF310),
    "mp": (0x5AF8F0, 0x5AFF26), "particle": (0x44EE46, 0x44EE77)
}


def declarations(raw):
    """按词法标记切分，保留原字段和参数顺序，不从文件名猜测类型。"""
    tokens, _, errors = lex(decode(raw)[1])
    assert not errors
    fields = {}
    for token in tokens:
        if token['kind'] == 'tag':
            values = fields.setdefault(token['value'], [])
        else:
            values.append(token['value'].strip('`'))
    return fields


def references(raw, offset):
    """直接核对代码使用的宽字符串和单精度常量，保留地址便于与指令操作数互查。"""
    data = {}
    for va in (0xD43198, 0xD43458, 0xD1E788, 0xD20770, 0xD366B0, 0xD433D0,
               0xE925C4, 0xE9271C, 0xE8FFC0):
        start = offset(va)
        end = start
        while raw[end:end+2] != b'\0\0':
            end += 2
            assert end < len(raw)
        data[hex(va)] = raw[start:end].decode('utf-16le')
    for va in (0xD15FF4, 0xD2AE74):
        data[hex(va)] = struct.unpack_from('<f', raw, offset(va))[0]
    for va in (0xD11A50, 0xD1CC10, 0xD1CC14, 0xD1CC6C, 0xD1CC7C, 0x946AF4+4*0x39,
               0x438438+4*188, 0xD20D94):
        data[hex(va)] = hex(struct.unpack_from('<I',raw,offset(va))[0])
    data['0x9e8cb8+0x5d-1'] = hex(struct.unpack_from('<I',raw,offset(
        0x9e8bfc+4*raw[offset(0x9e8cb8+0x5d-1)]))[0])
    return data


def described_costs(archive, entries, missing, local):
    """缺少扣料字段时只接受原版两个语言表对材料名及数量均有明确且唯一指向的记录。"""
    sources = [decode(archive.read('stackable/stackable.kor.str'))[1], local.decode('gbk')]
    tables = [dict(re.findall(r'(?m)^((?:name|explain)_\d+)>([^\r\n]*)', s)) for s in sources]
    costs = []
    for item, raw, ref in missing:
        key = ref.removeprefix('<13::').removesuffix('>')
        en = re.match(r'Requires (\d+) ([^.]+)\.', tables[0][key])
        zh = re.search(r'消耗(\d+)个(.+?)并召唤', tables[1][key])
        assert en and zh and en[1]==zh[1], item
        names = [k for k,v in tables[0].items() if k.startswith('name_') and v==en[2] and tables[1].get(k)==zh[2]]
        assert len(names)==1, names
        ids = [r['id'] for r in entries if declarations(archive.read(r['path'])).get('[name]')==['<13::'+names[0]+'>']]
        assert len(ids)==1, ids
        costs.append((item, zlib.crc32(raw), ids[0], int(en[1])))
    path = ROOT/'crates/pvf/src/equipment/described_costs.rs'
    path.write_text('// 由 tools/consumable_research.py 根据两份原文生成。编号、正文 CRC32、材料编号、数量。\n&[\n'
                    + ''.join(f'    ({i}, 0x{crc:08x}, {material}, {count}),\n' for i,crc,material,count in costs)
                    + ']\n', encoding='utf-8')
    return costs


def research():
    """对照注册路径及每份消耗品正文，分开输出编号、原名、类型、参数和未开放原因。"""
    root = load_sources()['client']
    original = Archive((root / 'Script.pvf').read_bytes())
    project = Archive((ROOT / 'dnf-client/Script.pvf').read_bytes())
    entries = registry(original, REGISTRIES['stk'])
    assert entries == registry(project, REGISTRIES['stk'])
    names = dict(re.findall(r'(?m)^(name_\d+)>([^\r\n]*)', decode(original.read('stackable/stackable.kor.str'))[1]))
    local = (root / 'Strings/stackable.txt').read_bytes()
    assert local == (ROOT / 'dnf-client/Strings/stackable.txt').read_bytes()
    chinese = dict(re.findall(r'(?m)^(name_\d+)>([^\r\n]*)', local.decode('gbk')))
    counts, tags = collections.Counter(), collections.Counter()
    rows, missing = [], []
    for entry in entries:
        i, path = entry['id'], entry['path']
        raw = original.read(path)
        d = declarations(raw)
        kind = d['[stackable type]'][0]
        counts[kind] += 1
        if kind not in ('[waste]', '[unlimited waste]'):
            assert not set(RECOVERY).intersection(d)
            continue
        assert raw == project.read(path)
        tags.update(d.keys())
        blocked = [t for t in OTHER if t in d]
        scope = '其他消耗品'
        if set(RECOVERY).intersection(d):
            if 6500 <= i < 7000:
                blocked.append('死亡之塔')
            scope = '待支持 ' + ' '.join(blocked) if blocked else '恢复'
        for tag, category in [('[monster summons]', '召唤怪物'), ('[summon apc]', '召唤 APC'),
                              ('[summon npc]', '召唤 NPC'), ('[exp bonus rate]', '经验加成')]:
            if tag not in d:
                continue
            scope = category
            if '[disable]' in d:
                scope += ' 禁用'
            if '[expiration date]' in d:
                assert int(d['[expiration date]'][0]) < datetime(2026,12,17,tzinfo=timezone.utc).timestamp()
                scope += ' 已过期'
            if kind == '[unlimited waste]' and '[consume item]' not in d:
                missing.append((i,raw,d['[explain]'][0]))
            break
        extra = ' '.join(k + ' ' + ' '.join(v) for k, v in d.items() if k not in DESCRIPTIVE and not k.startswith('[/'))
        name = d['[name]'][0]
        key = name.removeprefix('<13::').removesuffix('>')
        rows.append([i, chinese.get(key, ''), scope, names.get(key, name),
                     *(' '.join(d.get(k, [])) for k in ('[stackable type]', '[minimum level]', '[cool time]', '[cooltime group]')),
                     extra, path, digest(raw)])
    with (DOC / 'items/consumables.tsv').open('w', encoding='utf-8', newline='') as stream:
        writer = csv.writer(stream, delimiter='\t', lineterminator='\n')
        writer.writerow(['编号', '中文名', '范围', 'PVF 名称', '类型及参数', '最低等级', '冷却毫秒', '冷却组', '其他声明', '路径', 'SHA256'])
        writer.writerows(sorted(rows))
    raw, base, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert struct.unpack_from('<II', raw, offset(0xD20DCC)) == (0x47F700, 0x47D840)
    # 未注册的样例也计入标签文档，但不能给它们分配编号或混入可用物品。
    unregistered = {}
    for path in sorted(original.by_path.keys() - {entry['path'] for entry in entries}):
        if not path.endswith('.stk'):
            continue
        body = original.read(path)
        fields = declarations(body)
        if fields.get('[stackable type]', [''])[0] in ('[waste]', '[unlimited waste]'):
            assert body == project.read(path)
            unregistered[path] = dict(sha256=digest(body), type=fields['[stackable type]'],
                                      recovery={k: fields[k] for k in RECOVERY if k in fields})
    server = root.parent.parent/'Citris60-Server/src/Citris60.Server'
    files = ['Data/Inventory/CharacterStore.ItemLocksAndTimed.cs','Session/Town/ServerSession.CofTimedAndPremium.cs',
             'Rules/World/ExperienceAndFatigueRules.cs','Handlers/Dungeon/SettlementHandler.cs',
             'Rules/Dungeon/DropAndLootRules.cs']
    evidence = dict(server={f:digest((server/f).read_bytes()) for f in files},
                    described_costs=described_costs(original,entries,missing,local),exe=digest(raw), base=hex(base), original=digest(original.data), project=digest(project.data),
                    strings=digest(local), version=[original.version, project.version], types=counts, tags=tags,
                    constants=references(raw, offset), unregistered=unregistered,
                    scope=collections.Counter(row[2] for row in rows),
                    ranges={k: [hex(a), hex(b), digest(raw[offset(a):offset(b)])] for k, (a, b) in RANGES.items()})
    (DOC / 'evidence/consumables.json').write_text(json.dumps(evidence, indent=2, ensure_ascii=False)+'\n', encoding='utf-8')
    print(evidence['scope'])


if __name__ == '__main__':
    research()
