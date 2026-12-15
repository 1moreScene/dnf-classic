"""复核装备槽表、装扮标签引用及原生代码区间。只读本地 EXE 和 PVF。"""
import collections
import hashlib
import json
import re
import struct
import sys
from exe_disasm import ROOT, load_pe
from npk_img_probe import EXE_HASH
from version_manifest import load_sources

sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive
from test_pvf import TOKEN_RE, decode

RANGES = {
    'apply_move': (0x487750, 0x4879AC), 'restore_default': (0x4DC3D0, 0x4DC440),
    'wear': (0x4E8500, 0x4E8670), 'remove': (0x4E8720, 0x4E87E8),
    'wear_slot': (0x4C83C0, 0x4C85A9), 'remove_slot': (0x4C85B0, 0x4C872D),
    'update_set': (0x4C6C70, 0x4C6C99), 'refresh_stats': (0x4E3E10, 0x4E3E6D),
    'copy_base': (0x4BDF40, 0x4BE05D), 'apply_slots': (0x4BFD60, 0x4BFE4F),
    'attributes': (0x4CF6D0, 0x4CF881), 'equipment_table': (0xD29DFC, 0xD29F90),
    'equipment_ability': (0x46B7D0, 0x46BBED), 'apply_ability': (0x45B7C0, 0x45C948),
    'percent': (0xD15FF4, 0xD15FF8), 'per_mille': (0xD161C0, 0xD161C4),
    'recalculate_levels': (0x4F0E10, 0x4F15B0), 'add_levels': (0x4E2F70, 0x4E3149),
    'temporary_clear': (0x4E99F0, 0x4E9A64), 'current_level': (0x4DE8E0, 0x4DE950),
    'level_selector': (0x4044A0, 0x4044BE), 'maximum_level': (0x560AD0, 0x560AD8),
    'skill_load': (0x563DFC, 0x564440), 'skill_fields': (0x91D9D5, 0x91DD40),
    'skill_group_frames': (0x560DC2, 0x56106A), 'skill_draw': (0x561AB0, 0x561D19),
    'skill_quickslot': (0xA53E8F, 0xA54006), 'level_checksum': (0x936560, 0x9365F0),
    'mouse_dispatch': (0x954BC1, 0x954C48), 'left_press': (0x94DF50, 0x94DFB0),
    'left_release': (0x953540, 0x9535A0), 'drag_capture': (0x94F3A0, 0x94F424),
    'item_draw': (0x483C40, 0x483D29), 'item_drag_flag': (0x40FDA0, 0x40FDB0),
    'drag_icon': (0xA6C1A3, 0xA6C1DA), 'avatar_window_vtable': (0xEACD94, 0xEACDEC),
    'avatar_targets': (0x968480, 0x9687EB), 'avatar_hold': (0x968A50, 0x968BE4),
    'avatar_press_release': (0x9692F0, 0x969CA0), 'swap_request': (0x488560, 0x488760),
    'wear_request': (0x488A20, 0x488E68), 'swap_apply': (0x4871B0, 0x487270),
    'item_factory': (0x59DE80, 0x59E200), 'equipment_fields': (0x45AFD0, 0x45B260),
    'equipment_count': (0x46B3CC, 0x46B423), 'stack_days': (0x47DBE0, 0x47DC4D),
    'durability': (0x45AC10, 0x45AC4D), 'inventory_check': (0x936050, 0x936552),
    'item_value': (0x92AEB0, 0x92AF10),
    'cmd_dispatch': (0x4107F7, 0x41081F), 'move_itemspace': (0x412A5D, 0x41306F),
    'use_avatar_emblem': (0x414F38, 0x415056), 'avatar_jewel': (0x8D9BC0, 0x8D9CB0),
    'socket_type': (0x8CFD70, 0x8CFE31), 'duration_read': (0x8DBD90, 0x8DBE10),
    'duration_query': (0x45A940, 0x45AA06), 'equipment_part_set': (0x8BE7E1, 0x8BE990),
    'piece_set_ability': (0x8DDB51, 0x8DDBF0), 'piece_lookup': (0x46BE71, 0x46BF42),
    'room_speed': (0x4B7071, 0x4B709D), 'expand_priority': (0x4B12F0, 0x4B13D2),
    'expand_motion': (0x4B7DD0, 0x4B7E9A), 'effect_kind': (0x45E880, 0x45E8D2),
    'effect_frames': (0x4EA844, 0x4EA980), 'effect_match': (0x4E4AE0, 0x4E4BD6),
    'effect_emit': (0x4EBC18, 0x4EBD5B), 'effect_remove': (0x4E61EF, 0x4E6271),
    'avatar_inventory': (0x969CA0, 0x96A630), 'avatar_inventory_create': (0x96A8A0, 0x96AF80),
    'avatar_inventory_page': (0x968EC0, 0x968F33), 'avatar_inventory_slots': (0xEAE2A0, 0xEAE2E8),
    'emblem_draw': (0xA2A080, 0xA2A5F0), 'emblem_create': (0xA2B040, 0xA2B1D0),
    'script_open': (0x89A7AF, 0x89AA67), 'PackSet_open': (0xB352B0, 0xB35689),
    'PackSet_openEncryptedFile': (0xB34A50, 0xB352AD), 'index': (0xB33FC0, 0xB34011),
    'PackSet_get': (0xB34320, 0xB3444F), 'entry_buffer': (0xB33A60, 0xB33AA9),
    'IndexEntry_get_content': (0xB33020, 0xB3324B), 'IndexEntry_encrypted': (0xB32E70, 0xB33016),
    'decrypt_crc': (0xB32990, 0xB32A59), 'crc_table': (0xB3E290, 0xB3E2F0),
    'PackSet_verify': (0xB33510, 0xB33A5A), 'PackSet_verifyEncryptedFile': (0xB33250, 0xB33508),
    'type_hide': (0x8DBAD9, 0x8DBD36), 'clear': (0x8DB6E7, 0x8DB719),
    'expand_layer': (0x8DC2A6, 0x8DC474), 'variation': (0x8DDA8F, 0x8DDAEB),
    'select_ability': (0x8D7973, 0x8D7C20), 'type_select': (0x8DDF6C, 0x8DE100),
    'default': (0x4DABF0, 0x4DADFE), 'clear_default': (0x464FF0, 0x46516D),
    'equip': (0x4B89C0, 0x4B8CF9), 'hide': (0x4B6940, 0x4B699A),
    'remove_layer': (0x4B43B0, 0x4B453B), 'restore_layer': (0x4B8430, 0x4B8896),
    'preview_vtable': (0xD0AABC, 0xD0AAC4), 'slot_table': (0xFECB70, 0xFECBCC),
    'inventory': (0x423320, 0x423520), 'roster': (0x4B9F20, 0x4BA000),
    'draw': (0xAD9230, 0xAD9350), 'layer_timing': (0x4DBD90, 0x4DBE20),
}


def digest(data):
    """记录原始字节摘要。"""
    return hashlib.sha256(data).hexdigest()


def declarations(archive):
    """独立词法扫描，区分角色注册、未注册角色和怪物声明，不将反引号内文本计为标签。"""
    registered = {'equipment/' + name.lower().replace('\\', '/'): int(i)
                  for i, name in re.findall(r'(\d+)\s+`([^`]+)`', archive.read('equipment/equipment.lst').decode('utf-8-sig'))}
    groups = collections.Counter()
    table = {}
    for path in sorted(archive.by_path):
        if not path.endswith('.equ'):
            continue
        _, text = decode(archive.read(path))
        tokens = [m.group() for m in TOKEN_RE.finditer(text) if m.lastgroup in ('tag', 'quoted', 'atom')]
        if not any(t.lower() == '[equipment type]' and tokens[i+1].lower().endswith(' avatar]`')
                   for i, t in enumerate(tokens)):
            continue
        group = 'registered' if path in registered else 'monster' if path.startswith('equipment/monster/') else 'unregistered'
        groups[group] += 1
        tags = collections.Counter(t for t in tokens if t.startswith('['))
        for tag, count in tags.items():
            row = table.setdefault(tag, {})
            stats = row.setdefault(group, dict(files=0, count=0, sample=registered.get(path, path)))
            stats['files'] += 1
            stats['count'] += count
    return dict(sorted(table.items())), groups


def report():
    """按实际指针定位 EQU 解析区间的字符串引用，不把字符串命中当成运行时消费证明。"""
    raw, base, sections, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert digest(raw) == EXE_HASH
    archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
    source = Archive.open(load_sources()['client'] / 'Script.pvf')
    tags, groups = declarations(archive)
    changes = {}
    for path in sorted(archive.by_path.keys() | source.by_path.keys()):
        if path not in archive.by_path or path not in source.by_path or archive.by_path[path]['crc32'] != source.by_path[path]['crc32']:
            changes[path] = [digest(a.read(path)) if path in a.by_path else None for a in (archive, source)]
    slots = []
    for index in range(23):
        address = struct.unpack_from('<I', raw, offset(0xFECB70) + index * 4)[0]
        name = raw[offset(address):offset(address)+64].decode('utf-16le', 'replace').split('\0')[0]
        slots.append(dict(slot=index, name=name, address=hex(address)))
    code = raw[offset(0x8D0000):offset(0x8DF000)]
    for tag, row in tags.items():
        hits = {}
        for m in re.finditer(re.escape((tag+'\0').encode('utf-16le')), raw, re.I):
            for _, _, rva, size, start in sections:
                if start <= m.start() < start + size:
                    ptr = base + rva + m.start() - start
                    refs = [hex(0x8D0000 + v.start()) for v in re.finditer(re.escape(struct.pack('<I', ptr)), code)]
                    if refs:
                        hits[hex(ptr)] = refs
        row['pointer_operands'] = hits
    ranges = {k: dict(begin=hex(a), end=hex(b), sha256=digest(raw[offset(a):offset(b)])) for k,(a,b) in RANGES.items()}
    # 只记录代码节内 E8/E9 相对目标及原始绝对指针，不推断间接调用的可达性。
    targets = {address: [] for address in (0xB33510, 0xB33250, 0xB32990, 0xB33020, 0xB32E70, 0xB352B0, 0x94F3A0, 0x488560, 0x488A20, 0x936050, 0x92AEB0, 0x92AEF0, 0x4F0E10, 0x4E2F70, 0x4E8500, 0x487750, 0x561AB0)}
    for name, _, rva, size, start in sections:
        if name.rstrip(bytes(1)) != b'.text':
            continue
        for m in re.finditer(rb'[\xe8\xe9]', raw[start:start+size]):
            address = base + rva + m.start()
            target = address + 5 + struct.unpack_from('<i', raw, start + m.start() + 1)[0]
            if target in targets:
                targets[target].append(hex(address))
    calls = {hex(k): dict(rel32=v, absolute_pointer_count=raw.count(struct.pack('<I',k))) for k,v in targets.items()}
    command_targets = {}
    for opcode in (19,214,219):
        case = raw[offset(0x4202B8)+opcode-1]
        command_targets[opcode] = hex(struct.unpack_from('<I',raw,offset(0x41FFF0)+4*case)[0])
    jewel_tags = collections.Counter()
    jewels = 0
    for number,path in re.findall(r'(\d+)\s+`([^`]+)`',decode(archive.read('stackable/stackable.lst'))[1]):
        text=decode(archive.read('stackable/'+path.lower().replace('\\','/')))[1]
        tokens=[m.group() for m in TOKEN_RE.finditer(text) if m.lastgroup in ('tag','quoted','atom')]
        if '`[avatar jewel]`' not in tokens:
            continue
        jewels+=1
        jewel_tags.update(t for t in tokens if t.startswith('['))
    actor_methods = {
        hex(table): {hex(slot): hex(struct.unpack_from('<I', raw, offset(table + slot))[0])
                     for slot in (0x36c, 0x43c, 0x444, 0x44c, 0x458, 0x634, 0x670, 0x678, 0x67c, 0x6a0)}
        for table in (0xDF087C, 0xDF1044, 0xDF1844, 0xDF2044, 0xDF2844, 0xDF304C, 0xDF389C)
    }
    return dict(actor_methods=actor_methods, command_targets=command_targets, jewel_tags=dict(sorted(jewel_tags.items())), jewels=jewels,
                inventory_xy=struct.unpack_from('<18i',raw,offset(0xEAE2A0)), calls=calls, exe=EXE_HASH, pvf=digest(archive.data), local_pvf=digest(source.data), differences=changes,
                slots=slots, ranges=ranges, groups=groups, tags=tags)


if __name__ == '__main__':
    output = ROOT / 'docs/pvf-script/evidence/equipment-exe.json'
    output.write_text(json.dumps(report(), ensure_ascii=False, indent=2)+'\n', encoding='utf-8')
