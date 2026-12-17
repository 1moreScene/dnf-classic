"""从本机固定样本生成条件、两种光环、被动对象与召唤的可复核地址及脚本索引。"""
from collections import Counter, defaultdict
import argparse
import hashlib
import json
from pathlib import Path
import struct
import sys
from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from exe_disasm import ROOT, load_pe
from item_script_research import lex, registry
from npk_img_probe import EXE_HASH

sys.path.insert(0, str(ROOT/'tests'))
from reference_pvf import Archive
from test_pvf import decode

OUTPUT = ROOT/'docs/pvf-script/evidence/equipment-effects-exe.json'
RANGES = {
    'normal_equipment_pre_contact': (0x4FB1E2, 0x4FB219),
    'normal_equipment_event4': (0x4BBBF0, 0x4BBC43),
    'normal_equipment_skill_index': (0x4BBCA0, 0x4BBCE3),
    'normal_equipment_skill_commit': (0x4E9D05, 0x4E9DD6),
    'normal_equipment_mode': (0x89BB00, 0x89BD00),
    'normal_equipment_pvp': (0x441A70, 0x441AB6),
    'normal_equipment_stat_attach': (0x5B5FC0, 0x5B6005),
    'normal_equipment_dispel_flag': (0x4712D0, 0x4712D4),
    'normal_equipment_event1': (0x4C1B25, 0x4C1B5A),
    'normal_equipment_event6': (0x4C2549, 0x4C257D),
    'normal_equipment_target_names': (0x8D0BC0, 0x8D0CD8),
    'normal_equipment_target_selection': (0x46C6EE, 0x46CDF3),
    'normal_equipment_duration_init': (0x46C42F, 0x46C438),
    'normal_equipment_duration': (0x46CDF3, 0x46CE17),
    'normal_equipment_status': (0x46CE17, 0x46D16C),
    'normal_equipment_dispel': (0x46D16C, 0x46D1B0),
    'normal_equipment_dispel_check': (0x45FBB0, 0x45FC40),
    'normal_equipment_appendage_flag': (0x579059, 0x5790A4),
    'normal_equipment_absolute': (0x46D338, 0x46D4FF),
    'normal_equipment_restore_hp': (0x5AEEC6, 0x5AEF65),
    'normal_equipment_restore_mp': (0x5AFBE0, 0x5AFC93),
    'normal_equipment_reflection': (0x46E489, 0x46E6A6),
    'normal_equipment_knockback': (0x46E6A6, 0x46E8B1),
    'normal_equipment_wear': (0x46E8B1, 0x46E979),
    'normal_equipment_skill_change': (0x46EA38, 0x46EADB),
    'normal_equipment_skill_list': (0x4E7980, 0x4E7A7D),
    'normal_equipment_attack_change': (0x46EADB, 0x46EBD7),
    'normal_equipment_damage_fields': (0x4FE374, 0x4FE45A),
    'normal_equipment_defense_add': (0x46F2F0,0x46F370),
    'normal_equipment_category': (0x470BD0,0x470C30),
    'stat_name': (0x8D01B0, 0x8D0680),
    'if': (0x8D35A3, 0x8D412D),
    'then': (0x8D412D, 0x8D5806),
    'item_aura': (0x8D718A, 0x8D760D),
    'aura_copy': (0x468B38, 0x468BC0),
    'item_install': (0x45DD00, 0x45DFFF),
    'item_uninstall': (0x459EB0, 0x459F39),
    'event_reset': (0x45FC40, 0x45FDF0),
    'event_checks': (0x461030, 0x4634F0),
    'if_eval': (0x463B20, 0x464002),
    'probability_cooltime_consume': (0x464002, 0x4645A4),
    'effect_dispatch': (0x4645A4, 0x464D22),
    'then_sources': (0x46C270, 0x46C6EE),
    'temporary_aura': (0x46D4FF, 0x46D68F),
    'stat': (0x46D68F, 0x46D851),
    'restore': (0x46D851, 0x46D9B2),
    'passive': (0x46DB19, 0x46DEED),
    'summon_monster': (0x46DEED, 0x46E154),
    'summon_apc': (0x46E154, 0x46E3CA),
    'random': (0x93F9D0, 0x93FA14),
    'CNAuraChangeStatusMaster': (0x5E5770, 0x5E5926),
    'CNRDAuraMaster': (0x5E4340, 0x5E4431),
    'CNRDAuraModule': (0x5E41C0, 0x5E4260),
    'initialize': (0x577F10, 0x577F81),
    'party': (0x5E4AF0, 0x5E4C0C),
    'within_radius': (0x577E00, 0x577E41),
    'distance': (0x408580, 0x4085C8),
    'xy': (0x4A6CE0, 0x4A6D39),
    'aura_targets': (0x578320, 0x57844F),
    'aura_members': (0x577FF0, 0x5782A0),
    'enter': (0x5E5090, 0x5E5230),
    'leave': (0x5E4C90, 0x5E4DC4),
    'CNChangeStatus': (0x5B0470, 0x5B1668),
    'passive_packet': (0x4FA3A0, 0x4FA610),
    'passive_creation': (0x4FA8F0, 0x4FAB70),
    'attach': (0x4C84D9, 0x4C86F0),
    'aura_timer': (0xB2FA40, 0xB2FB0D),
    'same_status': (0x5B1820, 0x5B1980),
    'source_dispatch': (0x46C030, 0x46C270),
    'attack_success': (0x4BEAC0, 0x4BEB1C),
    'hit': (0x4C1B0C, 0x4C1B70),
    'use_skill': (0x4E9D40, 0x4E9D75),
    'event_use_skill': (0x4EEF55, 0x4EF0B6),
    'event_attack_success': (0x4BBC00, 0x4BBC40),
    'check_damage': (0x4C2525, 0x4C2580),
    'death': (0x4C41A0, 0x4C41E0),
    'state_change': (0x4E9920, 0x4E9960),
    'time': (0x4CD050, 0x4CD088),
    'receive_effect': (0x946318, 0x9464CA),
    'consume': (0x487D50, 0x487F98),
    'buff': (0x46D227, 0x46D318),
    'CNSuperArmor': (0x5BB7B0, 0x5BB86D),
    'damage_type_override': (0x4F8D60, 0x4F8E00),
    'event_message': (0xB48B20, 0xB48BC0),
    'event_delivery': (0x7E52C0, 0x7E5344),
    'event_lookup': (0xB48D40, 0xB48D7F),
    'unbreakable': (0x4BE230, 0x4BE390),
    'protection': (0x4C4A50, 0x4C4A9B),
    'defense': (0x4BCF50, 0x4BCF9D),
    'CNCamouflageOnMove': (0x472AE0, 0x472B67),
    'camouflage': (0x4C2BD0, 0x4C2F70),
    'camouflage_draw': (0x4BED80, 0x4BEFDB),
    'factory_common': (0x618A98, 0x61946B),
    'CNMagicTargetWarning': (0x6CBD60, 0x6CC040),
    'CNShootingStar': (0x6BBC50, 0x6BBE10),
    'CNSnowFall': (0x6BC930, 0x6BCA10),
    'summon_send': (0x4FAB70, 0x4FAE10),
    'summon_receive': (0x945597, 0x945780),
    'summon_circle': (0x6BD930, 0x6BDB50),
    'summon_control': (0x6BE180, 0x6BE2E3),
    'apc_send': (0x4F8420, 0x4F85DD),
    'apc_receive': (0x9450DC, 0x945270),
    'apc_minimum': (0x89EC81, 0x89EDF0),
    'monster_waiting': (0x905446, 0x905550),
    'which_character': (0xAFAAD7, 0xAFB190),
    'which_distance': (0xAFF6A1, 0xAFF701),
    'target_status': (0xAEE16F, 0xAEF00C),
    'behavior_outline': (0xAF1087, 0xAF1113),
    'behavior_color': (0xAF20B8, 0xAF24B5),
    'parse_color': (0xAF9B56, 0xAF9D00),
    'color_time': (0x5AB910, 0x5ABA90),
    'condition_element': (0x8D0AD0, 0x8D0BB5),
    'attack_notification': (0x4DC770, 0x4DC7C7),
    'duration': (0x46CDF3, 0x46CE17),
    'elemental_weapon': (0x46E979, 0x46EA38),
    'CNEnchantWeapon': (0x4773C0, 0x477466),
    'enchant_initialize': (0x5B7A90, 0x5B7C64),
    'enchant_random': (0x92B830, 0x92B8A0),
    'enchant_attach': (0x578F40, 0x5790C9),
    'enchant_update': (0x5B84F0, 0x5B85A0),
    'enchant_lifetime': (0x578EA0, 0x578F36),
    'appendage_active': (0x4712A0, 0x4712B4),
    'attack_appendages': (0x4C5BD0, 0x4C5C41),
    'enchant_attack': (0x5B7D80, 0x5B7DC8),
    'enchant_layers': (0x5B7E00, 0x5B7FCD),
    'enchant_color': (0x5B78C0, 0x5B7A22),
    'enchant_phase': (0x4A2510, 0x4A2566),
    'animation_override': (0xAD7F30, 0xAD8029),
    'animation_overlay': (0xAD9598, 0xAD960E),
    'animation_original_frame': (0xAD5C70, 0xAD5D9D),
    'animation_monochrome': (0xAD5DA0, 0xAD5ED1),
    'appendage_register': (0x57A020, 0x57A086),
}


def digest(data):
    """以原字节计算摘要。"""
    return hashlib.sha256(data).hexdigest()


def machine():
    """记录每个区间的原字节指纹与直接调用，并从 EXE 取属性分派表和虚表。"""
    raw, _, _, offset = load_pe(ROOT/'raw-exe/DNF.exe')
    assert digest(raw) == EXE_HASH
    ranges = {}
    engine = Cs(CS_ARCH_X86, CS_MODE_32)
    engine.skipdata = True
    for key, (start, end) in RANGES.items():
        code = raw[offset(start):offset(end)]
        calls = {hex(a): op for a, _, name, op in engine.disasm_lite(code, start)
                 if name == 'call' and op.startswith('0x')}
        ranges[key] = dict(start=hex(start), end_exclusive=hex(end), sha256=digest(code), calls=calls)
    tables = {}
    for va, indexes in [(0xD20514, range(0,20,4)), (0xD29DFC, (0xEC, 0x18C, 0x190, *range(0x19C, 0x1DC, 4))),
                        (0xD4B4A4, range(4, 0x24, 4)), (0xD20144, (0xC, 0x50, 0x64, 0x98)),
                        (0xDF087C, (4, 8, 0x1D0, 0x2CC, 0x2D0, 0x2DC, 0x2E0, 0x2FC, 0x314, 0x400, 0x51C, 0x520)),
                        (0xD201EC, (4, 8, 0x14, 0x50, 0x64, 0x68)),
                        (0xFD63D8, (0,)),
                        (0x5B1668, range(0, 50*4, 4))]:
        tables[hex(va)] = {hex(i): hex(struct.unpack_from('<I', raw, offset(va+i))[0]) for i in indexes}
    locator = struct.unpack_from('<I', raw, offset(0xD201EC - 4))[0]
    descriptor = struct.unpack_from('<I', raw, offset(locator + 12))[0]
    name = raw[offset(descriptor + 8):].split(b'\0', 1)[0].decode('ascii')
    assert name == '.?AVCNEnchantWeapon@@'
    return dict(exe_sha256=EXE_HASH, ranges=ranges, tables=tables,
                enchant_rtti=dict(vtable='0xd201ec', descriptor=hex(descriptor), name=name))


def inventory(archive):
    """独立按注册编号枚举作用域，逐条记录被动对象及召唤索引，不用路径猜测物品类型。"""
    counts, tags, references = Counter(), defaultdict(Counter), defaultdict(set)
    effects = {'[passive object]': 'passiveobject/passiveobject.lst',
               '[summon monster]': 'monster/monster.lst',
               '[summon apc]': 'aicharacter/aicharacter.lst',
               '[consume item]': 'stackable/stackable.lst'}
    for row in registry(archive, 'equipment/equipment.lst'):
        raw = archive.read(row['path'])
        if not any(tag in raw.lower() for tag in (b'[if]', b'[item aura]', b'[then]')):
            continue
        tokens, _, diagnostics = lex(decode(raw)[1])
        assert not diagnostics, row
        scope, branch = 'root', ''
        for n, token in enumerate(tokens):
            if token['kind'] != 'tag':
                continue
            key = token['value'].lower()
            if key in ('[set ability]', '[piece set ability]'):
                scope = key
            elif key in ('[/set ability]', '[/piece set ability]'):
                scope = 'root'
            if key in ('[if]', '[then]', '[item aura]'):
                counts[scope+' '+key] += 1
                if key != '[item aura]':
                    branch = key
            elif key in ('[/if]', '[/then]'):
                branch = ''
            elif branch and not key.startswith('[/'):
                tags[branch][key] += 1
            if key in effects or key in ('[item aura]', '[aura active]', '[elemental weapon]'):
                stop = n+1
                while stop < len(tokens) and tokens[stop]['kind'] != 'tag':
                    stop += 1
                args = [v['value'].strip(chr(96)) for v in tokens[n+1:stop]]
                if key in effects:
                    for value in args[::7] if key == '[passive object]' else args[:1]:
                        references[key, int(value)].add(row['id'])
                else:
                    references[key, ' '.join(args)].add(row['id'])
    tables = {k: {row['id']: row['path'] for row in registry(archive, p)} for k, p in effects.items()}
    rows, object_tags = [], defaultdict(list)
    for (tag, value), items in sorted(references.items()):
        path = tables.get(tag, {}).get(value)
        rows.append(dict(tag=tag, value=value, equipment=sorted(items), path=path,
                         sha256=digest(archive.read(path)) if path in archive.by_path else None))
        if tag == '[passive object]':
            tokens, _, errors = lex(decode(archive.read(path))[1])
            assert not errors, path
            for name in sorted({t['value'].lower() for t in tokens
                                if t['kind'] == 'tag' and not t['value'].startswith('[/')}):
                object_tags[name].append(value)
    return dict(counts=counts, tags=tags, references=rows, object_tags=object_tags)


def main():
    """对比固定样本或生成证据文件，禁止写回 PVF。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    pvf = ROOT/'dnf-client/Script.pvf'
    report = machine()
    report['pvf_sha256'] = digest(pvf.read_bytes())
    report.update(inventory(Archive.open(pvf)))
    data = (json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True)+'\n').encode()
    if args.check:
        assert OUTPUT.read_bytes() == data
    else:
        OUTPUT.write_bytes(data)
    print(report['counts'])


if __name__ == '__main__':
    main()
