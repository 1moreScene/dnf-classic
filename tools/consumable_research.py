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
OTHER = ("[stat change]", "[monster summons]", "[consume item]", "[use item emoticon index]", RECOVERY[-1])
DESCRIPTIVE = set(re.findall(r'\[.*?\]', '[name][name2][grade][rarity][weight][attach type][usable job][/usable job][icon][icon mark][field image][price][value][medal][flavor text][explain][item group name][stack limit][move wav][minimum level][cool time][cooltime group][stackable type]'))
RANGES = {
    "coin_factory": (0x5924A0, 0x5926FB), "coin_callback": (0x5927C0, 0x592BA5),
    "coin_script": (0x593580, 0x5938B5), "coin_script_callback": (0x593900, 0x593EE4),
    "coin_timer": (0x578EA0, 0x578F36), "coin_duration": (0xAD8630, 0xAD8756),
    "special_cure": (0x47F080, 0x47F1E1), "special_kind": (0x8D0F80, 0x8D1030),
    "skill_cooldown_change": (0x5B15F0, 0x5B163C), "skill_cooldown_sum": (0x46F318, 0x46F338),
    "item_skill_reset": (0x489890, 0x4898EC), "item_cure_level": (0x47EF4E, 0x47F080),
    "megaphone_channel": (0x58B7B0, 0x58BA1C), "coin_delay": (0x5926C0, 0x5926FB),
    "skill_cooldown_item": (0x5922C0, 0x592340), "skill_cooldown_factor": (0x56356C, 0x56359A),
    "protection": (0x5AB500, 0x5AB5D0), "protection_switch": (0xB48B70, 0xB48BE0),
    "protection_end": (0x4BE267, 0x4BE2D9), "holy_blessing": (0x5AAC50, 0x5AAC89),
    "holy_blessing_constructor": (0x595640, 0x5956A0), "revival_timeout": (0x437F7D, 0x437F99),
    "change_charac_live": (0x42B42E, 0x42B97D), "mp_protection": (0x4BF220, 0x4BF320),
    "icon_remove": (0xA56740, 0xA56990), "icon_clear": (0xA56990, 0xA56A20),
    "status_icon": (0x5B5FC0, 0x5B61AD), "status_icon_kind": (0xA42BD0, 0xA42DA0),
    "permanent_use": (0x5AACC0, 0x5AAD50), "inventory_use": (0x47D840, 0x47D9C0),
    "megaphone": (0x58BA1C, 0x58BAD5), "megaphone_mode": (0xA67AAA, 0xA67ACB),
    "megaphone_receive": (0x433222, 0x433396), "lottery_open": (0x58A490, 0x58A580),
    "lottery_timer": (0x9F9B80, 0x9F9DB0), "upgradable_timer": (0xA05260, 0xA058C1),
    "lottery_receive": (0x41547E, 0x4155D0), "lottery_notice": (0x432F3B, 0x433000),
    "premium_groups": (0x8B6401,0x8B6430), "premium_skills": (0x8B6C61,0x8B6C7D),
    "premium_parts": (0x8B6D14,0x8B6D86), "monarch": (0x4841F0,0x484286),
    "expert": (0x56208C,0x562108), "lethe_buttons": (0x98C5BE,0x98C721),
    "lethe_reset": (0x9A2920,0x9A2953), "lethe_result": (0x41F27E,0x41F370),
    "premium_notify": (0x430A1A,0x430CCD), "premium_time": (0x441890,0x4419B0),
    "premium_format": (0x47D6F0,0x47D79D),
    "factory": (0x5956A0, 0x595A39), "factory_jump": (0x596D2C, 0x596D5C),
    "factory_recovery": (0x595A39, 0x596CF0), "factory_tables": (0x596CF0, 0x597004),
    "remy": (0x592BF0, 0x592D81), "potion": (0x592DD0, 0x593120),
    "tower_cure": (0x5AAEF0, 0x5AB03E), "event_restore": (0x594350, 0x5948C9),
    "event_attach": (0x589B10, 0x589C93), "event_zero": (0x5AA900, 0x5AAB5F),
    "compound_parse": (0x8D946A, 0x8D995E), "compound_install": (0x480AC0, 0x481618),
    "my_status_number": (0x899610, 0x8996A9), "status_request": (0x4BF9E0, 0x4BFD45),
    "random": (0x92B830, 0x92B89C), "event_factory": (0x592350, 0x5923D5),
    "event_pairs": (0x589F30, 0x589FD6), "cera": (0x430611, 0x430666),
    "my_status": (0x47F51B, 0x47F700), "emoticon": (0x8D9DB1, 0x8D9DD7),
    "change_status": (0x47DDF0, 0x47E1A0),
    "event_candy": (0x594910, 0x594F20), "event_cookie": (0x594160, 0x594310),
    "item_category": (0x47D120, 0x47D390), "attachment_limit": (0x578F40, 0x5790C1),
    "limits": (0xFD63D8, 0xFD66C4), "circle_distance": (0x408580, 0x4085C8),
    "stat_read": (0x8D97E5, 0x8D995E), "stat_target": (0x47F810, 0x47F9CA),
    "circle_factory": (0x595904, 0x5959BF), "circle_use": (0x594FF0, 0x595073),
    "circle_attach": (0x60F690, 0x60F75D), "circle_scan": (0x6B6BE0, 0x6B6FC6),
    "circle_range": (0x60F5D0, 0x60F5ED), "element_potion": (0x593FD0, 0x59411D),
    "shout": (0x5AAEA0, 0x5AAEEC), "blast": (0x6B54D0, 0x6B59C0),
    "change_apply": (0x47E92D, 0x47EBB0), "tower_rules": (0x8AD2E2, 0x8AD41E),
    "tower_drop": (0x8AD5DB, 0x8AD61B),
    "tower_item_runtime": (0x4967D3, 0x496841), "tower_item_check": (0x4C7435, 0x4C74AA),
    "tower_item_stats": (0x589B10, 0x589BC0), "tower_item_limits": (0xFD6558, 0xFD6584),
    "except_status": (0x8D0F80, 0x8D1038),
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
               0xE925C4, 0xE9271C, 0xE8FFC0, 0xE9270C, 0xE926FC, 0xE926E4,
               0xE94C9C, 0xE8D128, 0xE8D104, 0xE8CF70):
        start = offset(va)
        end = start
        while raw[end:end+2] != b'\0\0':
            end += 2
            assert end < len(raw)
        data[hex(va)] = raw[start:end].decode('utf-16le')
    for va in (0xD25614, 0xD2B214, 0xD15FF4, 0xD2AE74, 0xD20138, 0xD0A520, 0xD372E8, 0xD2AE78):
        data[hex(va)] = struct.unpack_from('<f', raw, offset(va))[0]
    for va in (0xD11A50, 0xD1CC10, 0xD1CC14, 0xD1CC6C, 0xD1CC7C, 0x946AF4+4*0x39,
               0x438438+4*188, 0xD20D94, 0xD366E4+0xC0, 0xD367B4+0xC0, 0xD36C64+0xC0,
               0x438438+4*32, 0x438438+4*241, 0x596FE4, 0x596FE4+4, 0x596FE4+28,
               0xD37F24+0xC0, 0xD37D84+0xC0):
        data[hex(va)] = hex(struct.unpack_from('<I',raw,offset(va))[0])
    for frame in (0x5d, 0x5f, 0x60, 0x61):
        data[f'0x9e8cb8+{frame:#x}-1'] = hex(struct.unpack_from('<I',raw,offset(
            0x9e8bfc+4*raw[offset(0x9e8cb8+frame-1)]))[0])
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
    content = ('// 由 tools/consumable_research.py 根据两份原文生成。编号、正文 CRC32、材料编号、数量。\n&[\n'
                    + ''.join(f'    ({i}, 0x{crc:08x}, {material}, {count}),\n' for i,crc,material,count in costs)
                    + ']\n')
    if not path.exists() or path.read_text(encoding='utf-8') != content:
        path.write_text(content, encoding='utf-8', newline='\n')
    return costs


def tower_records(archive):
    """仅统计注册的塔地下城和注册 MOB、AIC 的临时掉落表，区分空表、缺省与显式零。"""
    towers = {}
    for entry in registry(archive, 'dungeon/dungeon.lst'):
        if not entry['path'].startswith('dungeon/towers/'):
            continue
        raw = archive.read(entry['path'])
        fields = declarations(raw)
        towers[entry['id']] = dict(path=entry['path'], sha256=digest(raw),
            floors=int(fields['[death tower map indexes]'][0]),
            rules={k: fields.get(k) for k in ('[tower fp cubepiece]', '[tower limit of stackable item]',
                                             '[tower item drop]', '[tower recovery]')})
    drops = {}
    for table in ('monster/monster.lst', 'aicharacter/aicharacter.lst'):
        entries = registry(archive, table)
        counts = collections.Counter()
        present = empty = 0
        for entry in entries:
            raw = archive.read(entry['path'])
            if b'[death tower item]' not in raw.lower():
                continue
            present += 1
            values = declarations(raw)['[death tower item]']
            assert len(values) % 2 == 0
            empty += not values
            counts.update(int(item) for item in values[::2])
        drops[table] = dict(present=present, empty=empty, entries=dict(sorted(counts.items())))
    return dict(dungeons=towers, drops=drops)


def account_items(server, original, project, entries, chinese):
    """从参考服两张映射和 premiumlist.etc 提取点券、期限及效果，不按物品名称推断权益。"""
    handlers = (server/'Handlers/Items/InventoryHandlers.cs').read_text(encoding='utf-8-sig')
    amounts = handlers.split('ceraAmount = itemKey switch', 1)[1].split('};', 1)[0]
    vouchers = {int(i): int(n) for ids, n in re.findall(r'(\d+(?: or \d+)*) => (\d+)u', amounts)
                for i in ids.split('or')}
    rules = (server/'Rules/Items/CreaturePremiumAndMiscRules.cs').read_text(encoding='utf-8-sig')
    bindings = rules.split('PremiumBinding[] Bindings', 1)[1].split('];', 1)[0]
    premiums = {int(i): (int(term), int(effect)) for i, term, effect in
                re.findall(r'new\((\d+), (\d+), (\d+)\)', bindings)}
    raw = original.read('etc/premiumlist.etc')
    assert raw == project.read('etc/premiumlist.etc')
    terms = {}
    for group in decode(raw)[1].split('[type]')[1:]:
        day = re.search(r'\[term\]\s+(\d+)', group)
        terms[int(group.split()[0])] = int(day[1]) if day else None
    assert len(vouchers) == 8 and len(premiums) == 22
    # 200 不在参考服表中。核对原版五天说明、同名期限 40 及与霸王五天配套的 793。
    paths = {e['id']: e['path'] for e in entries}
    assert '达人之契约5天' in chinese['explain_200'] and '高Lv5' in chinese['explain_200']
    assert declarations(original.read(paths[793]))['[package data]'] == ['32','1','200','1']
    groups = {int(g.split()[0]): g for g in decode(raw)[1].split('[type]')[1:]}
    assert terms[40] == 5 and groups[40].split('`')[1] == groups[27].split('`')[1]
    premiums[200] = (40, 27)
    with (DOC/'items/account-consumables.tsv').open('w', encoding='utf-8', newline='') as stream:
        writer = csv.writer(stream, delimiter='\t', lineterminator='\n')
        writer.writerow(['编号', '中文名', '状态', '点券', '期限编号', '天数', '权益编号', '待实现', '路径', 'SHA256'])
        for i in sorted(vouchers.keys() | premiums.keys()):
            path = paths[i]
            body = original.read(path)
            assert body == project.read(path)
            fields = declarations(body)
            key = fields['[name]'][0].removeprefix('<13::').removesuffix('>')
            term, effect = premiums.get(i, (None, None))
            if effect:
                assert effect in terms and terms[term] and fields['[stackable type]'][0] == '[etc]'
            else:
                assert not fields.get('[int data]') and fields['[stackable type]'][0] == '[waste]'
            writer.writerow([i, chinese[key], '账号生效' if effect else '开放', vouchers.get(i), term,
                             terms.get(term), effect, None, path, digest(body)])
    return vouchers, digest(raw)


def research(server_root=None):
    """对照注册路径及每份消耗品正文，分开输出编号、原名、类型、参数和未开放原因。"""
    sources = load_sources()
    root = sources['client']
    server = (server_root or sources['server'])/'src/Citris60.Server'
    # 仓库的引用子集没有塔处理器。仅在同级原版源码唯一时自动选用。
    if server_root is None and not (server/'Handlers/Dungeon/TowerHandler.cs').is_file():
        candidates = [root.parent.parent/'Citris60-Server']
        candidates.extend(root.parent.parent.glob('Citris60-Server-src-*/Citris60-Server'))
        complete = [p/'src/Citris60.Server' for p in candidates
                    if (p/'src/Citris60.Server/Handlers/Dungeon/TowerHandler.cs').is_file()]
        if len(complete) != 1:
            raise FileNotFoundError('请用 --server 指定完整 Citris60-Server 源码目录')
        server = complete[0]
    original = Archive((root / 'Script.pvf').read_bytes())
    project = Archive((ROOT / 'dnf-client/Script.pvf').read_bytes())
    entries = registry(original, REGISTRIES['stk'])
    assert entries == registry(project, REGISTRIES['stk'])
    names = dict(re.findall(r'(?m)^(name_\d+)>([^\r\n]*)', decode(original.read('stackable/stackable.kor.str'))[1]))
    local = (root / 'Strings/stackable.txt').read_bytes()
    assert local == (ROOT / 'dnf-client/Strings/stackable.txt').read_bytes()
    chinese = dict(re.findall(r'(?m)^((?:name|explain)_\d+)>([^\r\n]*)', local.decode('gbk')))
    vouchers, premium_hash = account_items(server, original, project, entries, chinese)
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
        if i in (8, 1085, 6500, 6501, 7102, 7175, 7176, 7185):
            assert not set(RECOVERY).intersection(d)
            scope = '派生恢复' if i in (8, 1085, 7102, 7175, 7176, 7185) else '派生恢复 死亡之塔'
        if i in vouchers:
            assert not set(RECOVERY).intersection(d) and not d.get('[int data]')
            scope = '账号点券'
        if set(RECOVERY).intersection(d):
            scope = '待支持 ' + ' '.join(blocked) if blocked else '恢复'
            if 6500 <= i < 7000:
                scope += ' 死亡之塔'
        if i in (6502, 6503, 6504, 6505, 6511, 6513, 6514, 6518, 6519):
            scope = '派生属性变化 死亡之塔'
        elif i == 6506:
            scope = '冲击波 死亡之塔'
        elif i == 6512:
            scope = '全解除 死亡之塔'
        elif 6507 <= i <= 6510:
            scope = '普通消耗 死亡之塔'
        if '[stat change]' in d:
            scope = '恢复及属性变化' if set(RECOVERY).intersection(d) else '属性变化'
            if '[expiration date]' in d:
                scope += ' 已过期'
        elif d.get('[except status recovery]', [''])[0] in ('silence', 'mindcontrol'):
            scope = '特殊状态解除'
        elif i in (1047, 7575, 2600011):
            scope = '命运硬币'
        elif i in (36, 37):
            scope = '喇叭'
        elif i == 2600027:
            scope = '透明及保护'
        elif i == 2600020:
            scope = '自动复活'
        elif i == 2600021:
            scope = '派生属性变化'
        elif '[buff]' in d:
            scope = '霸体'
        elif i in (42, 7180, 7181):
            scope = '复活币'
        elif i in (7109, 7158, 7159):
            scope = '派生恢复及属性变化'
        elif i in (7099, 7100, 7104, 7186):
            scope = '派生属性变化'
        elif i in (1017, 1018, 1082, 1091):
            scope = '武器属性'
        elif i == 1025:
            scope = '冲击波'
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
    files = ['Handlers/Core/SocialAndMegaphoneHandlers.cs', 'Handlers/Items/LotteryHandlers.cs',
             'Handlers/Items/PermanentItemHandlers.cs', 'Rules/Items/LotteryVendingAndSecretShopRules.cs',
             'Rules/Items/ItemRewardAndSpecialGrants.cs', 'Rules/Items/EquipmentAndConsumableRules.cs',
             'Handlers/Items/UpgradeHandlers.cs', 'Data/Inventory/CharacterStore.Trade.cs', 'Data/Inventory/CharacterStore.ItemLocksAndTimed.cs','Session/Town/ServerSession.CofTimedAndPremium.cs',
             'Rules/World/ExperienceAndFatigueRules.cs','Handlers/Dungeon/SettlementHandler.cs',
             'Rules/Dungeon/DropAndLootRules.cs', 'Rules/Dungeon/DungeonAdmissionAndMonsters.cs',
             'Handlers/Items/InventoryHandlers.cs', 'Handlers/Dungeon/TowerHandler.cs', 'Handlers/Dungeon/CombatHandler.cs',
             'Handlers/Dungeon/TowerSettlementHandler.cs', 'Handlers/Dungeon/RevivalHandler.cs',
             'Data/Inventory/CharacterStore.Inventory.cs',
             'Handlers/Dungeon/DungeonEntryHandler.cs', 'Handlers/Core/CharacterHandlers.cs',
             'Handlers/Core/TownAndTutorialHandlers.cs', 'Handlers/Items/CargoHandlers.cs',
             'Pvf/PvfScriptHelpers.cs', 'Services/GameServices.cs', 'Rules/World/QuestRules.cs',
             'Rules/Items/CreaturePremiumAndMiscRules.cs', 'Data/Inventory/CharacterStore.Premium.cs',
             'Data/Social/CharacterStore.Auction.cs', 'Handlers/Items/SkillHandlers.cs',
             'Session/Town/ServerSession.CofTimedAndPremium.cs', 'Handlers/Items/CashShopHandlers.cs',
             'Handlers/Items/BoosterHandlers.cs', 'Handlers/Items/VendingHandlers.cs']
    evidence = dict(server={f:digest((server/f).read_bytes()) for f in files},
                    premiumlist=premium_hash,
                    described_costs=described_costs(original,entries,missing,local),exe=digest(raw), base=hex(base), original=digest(original.data), project=digest(project.data),
                    strings=digest(local), version=[original.version, project.version], types=counts, tags=tags,
                    constants=references(raw, offset), unregistered=unregistered, tower=tower_records(original),
                    scope=collections.Counter(row[2] for row in rows),
                    ranges={k: [hex(a), hex(b), digest(raw[offset(a):offset(b)])] for k, (a, b) in RANGES.items()})
    (DOC / 'evidence/consumables.json').write_text(json.dumps(evidence, indent=2, ensure_ascii=False)+'\n', encoding='utf-8', newline='\n')
    print(evidence['scope'])


if __name__ == '__main__':
    import argparse
    from pathlib import Path
    parser = argparse.ArgumentParser()
    parser.add_argument('--server', type=Path, help='完整 Citris60-Server 源码目录')
    research(parser.parse_args().server)
