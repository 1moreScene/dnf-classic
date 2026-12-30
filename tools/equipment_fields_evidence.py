"""逐作用域核对部位 9 至 18 的注册 EQU 和本机 DNF.exe 的属性消费区间。"""
import argparse
from collections import Counter
import hashlib
import json

from equipment_effect_evidence import Archive, EXE_HASH, ROOT, decode, lex, load_pe, registry

OUTPUT = ROOT / 'docs/pvf-script/evidence/equipment-fields-exe.json'
SLOTS = {'[weapon]', '[title name]', '[coat]', '[shoulder]', '[pants]',
         '[shoes]', '[waist]', '[amulet]', '[wrist]', '[ring]'}
TAGS = ('[push aside]', '[lift up]', '[attack info]', '[change status on change hp]',
        '[active status control info]', '[hardcoding cooltime]', '[y move dash speed]',
        '[int data]', '[custom wav]', '[custom animation]', '[spectrum]')
RANGES = {
    'item_group_table': (0x44e008, 0x44e032), 'item_group': (0x8de165, 0x8de1c0),
    'npc_prefer': (0x8fb785, 0x8fb7f0), 'npc_unprefer': (0x8fb95c, 0x8fb9cc),
    'custom_animation': (0x8db8e1, 0x8db934), 'custom_wav': (0x8dd95b, 0x8dda01),
    'int_data': (0x8ddcd5, 0x8ddd36), 'spectrum': (0x8db683, 0x8db6e7),
    'damage_gate': (0x4700d0, 0x47010a), 'power_getter': (0x525380, 0x525396),
    'attack_read': (0x8d7633, 0x8d769f), 'attack_file': (0x8db590, 0x8db5b6),
    'attack_instance': (0x46a853, 0x46a896), 'install': (0x463730, 0x46393f),
    'integer_add': (0xbd3b00, 0xbd3b80), 'fall': (0x4c20a6, 0x4c2290),
    'weakness_draw': (0x4f92f0, 0x4f934c), 'room_random': (0x93f9d0, 0x93fa14),
    'weakness_hp': (0x4fd290, 0x4fd42e), 'weakness_visual': (0x4c1a56, 0x4c1b25),
    'hell_monster': (0x904c95, 0x904cc3), 'hell_instance': (0x5130f7, 0x513106),
    'control_read': (0x8d7e14, 0x8d800d), 'status_names': (0x8d1040, 0x8d1298),
    'control_add': (0x45c53d, 0x45c948), 'control_chance': (0x464316, 0x464377),
    'control_request': (0x4bf9e0, 0x4bfc40), 'control_instance': (0x525189, 0x525254),
    'power_slots': (0x8cfe40, 0x8cfea0), 'power_scale': (0x4c42f0, 0x4c4365),
    'hp_read': (0x8de200, 0x8de3c6), 'speed_names': (0x92b2a0, 0x92b2ee),
    'hp_copy': (0x46b51b, 0x46b539), 'hp_factory': (0x5987c6, 0x598d0c),
    'hp_notification': (0x4c3f8c, 0x4c3fe7), 'hp_vtable': (0xd42d1c, 0xd42f08),
    'hp_effect': (0x5a9d80, 0x5aa4e2), 'hp_interpolate': (0x45a2f0, 0x45a390),
    'speed_change': (0x5b0d33, 0x5b0e4d), 'cooltime_read': (0x8de139, 0x8de162),
    'cooltime_clock': (0x45a270, 0x45a2e9), 'dash_y_read': (0x8d60e8, 0x8d611e),
    'speed_projection': (0x45be18, 0x45c233),
    'axis_slots': (0x4dc350, 0x4dc3c2), 'axis_ability': (0x4f78a0, 0x4f78a7),
    'axis_walk': (0x4ca190, 0x4ca1e0), 'axis_run': (0x4e9030, 0x4e9080),
    'axis_jump': (0x4cb280, 0x4cb2d0), 'weapon_sounds': (0x4e3e70, 0x4e4138),
    'gun_info': (0x705710, 0x70590c), 'gun_weapon': (0x706660, 0x70669e),
    'gun_piercing': (0x6798f0, 0x679938), 'title_create': (0x466400, 0x466597),
    'title_lookup': (0x4c6e60, 0x4c6f44), 'title_mode': (0x4e6cf4, 0x4e6d91),
    'title_dungeon': (0x4b4d9c, 0x4b4dec), 'title_town': (0x4b52d6, 0x4b5379),
    'spectrum_copy': (0x46b484, 0x46b49c), 'spectrum_queue': (0x4c9b40, 0x4c9f20),
    'spectrum_layers': (0x4cd0f0, 0x4cd1d7), 'town_layers': (0x4b88f0, 0x4b8969),
    'cooltime_initial': (0x465628, 0x4657c3), 'attack_slots': (0x4bbd20, 0x4bbd69),
    'attack_object': (0x4aa978, 0x4aa9bd), 'skill_notice': (0x58e580, 0x58e5ad),
    'coat_factory': (0x597712, 0x59774f), 'necklace_factory': (0x599555, 0x5996d1),
    'wrist_factory': (0x5997b6, 0x59981c), 'axe_factory': (0x59d430, 0x59d44b),
    'sword_factory': (0x59a567, 0x59a5cf), 'sword_table': (0x59dc70, 0x59dd38),
    'apophis': (0x5a9750, 0x5a9846), 'party_count': (0x571010, 0x5710a9),
    'party_speed': (0x5a8930, 0x5a8c40), 'extra_summon': (0x5a9a60, 0x5a9d2f),
    'summon_selection': (0x72bac0, 0x72baea), 'summon_skills': (0xddbd48, 0xddbd84),
    'freeze_soul': (0x5a8640, 0x5a88be), 'meca_tau': (0x5a9890, 0x5a9a15),
    'warning_create': (0x4faa40, 0x4fab60), 'warning_child': (0x6cbd8b, 0x6cc080),
    'wave_factory': (0x6192b7, 0x6193b5), 'wave_table': (0x61b440, 0x61b47c),
    'wave_constructor': (0x5f1630, 0x5f16f3), 'wave_vtable': (0xd59370, 0xd59708),
    'wave_update': (0x6bf5c0, 0x6bfec6), 'wave_reset': (0x43e6f0, 0x43e70a),
    'soul_chaser_factory': (0x599544, 0x599555), 'soul_chaser_new': (0x59926e, 0x5992c6),
    'soul_chaser_vtable': (0xd3df70, 0xd3e16c), 'soul_chaser_init': (0x591f30, 0x59209c),
    'soul_chaser_instance': (0x5a3ec0, 0x5a41fe), 'equipment_attack': (0x4beac0, 0x4beb50),
    'equipment_attach': (0x4c84af, 0x4c84c0), 'equipment_detach': (0x4c86e8, 0x4c86fe),
    'equipment_tick': (0x4ee726, 0x4ee742), 'equipment_tick_gate': (0x459df0, 0x459e3f),
    'equipment_tick_reset': (0x459c90, 0x459cc9), 'equipment_control': (0x4a8e70, 0x4a8e8f),
    'material_lookup': (0x4862a0, 0x486422), 'material_request': (0x487d50, 0x487f98),
    'status_constructor': (0x477160, 0x477208), 'status_records': (0x5b01d0, 0x5b0331),
    'status_attach': (0x578f40, 0x5790ba), 'status_display': (0x5b5fc0, 0x5b6061),
    'status_disable': (0x4712a0, 0x4712b4), 'weapon_rates': (0x5b0ae7, 0x5b0ba6),
    'weapon_getters': (0x4c45e0, 0x4c4728),
}


def digest(raw):
    """区间和脚本均按原始字节计算，不受编码转换影响。"""
    return hashlib.sha256(raw).hexdigest()


def fields(raw):
    """按结束标记回收子段，允许根与条件中的同名标签有不同闭合形式。"""
    tokens, _, errors = lex(decode(raw)[1])
    assert not errors, errors
    result = []
    for token in tokens:
        if token['kind'] == 'tag':
            tag = token['value'].lower()
            if tag.startswith('[/'):
                i = max(i for i, row in enumerate(result) if row[0] == '[' + tag[2:])
                result[i][2].extend(result[i+1:])
                del result[i+1:]
            else:
                result.append((tag, [], []))
        elif result:
            result[-1][1].append(token['value'].strip(chr(96)))
    return result


def walk(rows, scope=''):
    """分别统计根、计件、整套、条件和效果段，重复记录逐条计数。"""
    for name, values, children in rows:
        yield scope + name, values
        yield from walk(children, scope + name)


def build(path=ROOT / 'dnf-client/Script.pvf'):
    """只保留实际注册的角色普通装备，记录本次追踪的字段与关联 ATK 摘要。"""
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert digest(raw) == EXE_HASH
    # 逐项确认实际虚表和跳转项，区间摘要之外同时防止错误的类映射。
    def word(va):
        """按原 PE 文件偏移读取小端表项。"""
        return int.from_bytes(raw[offset(va):offset(va)+4], 'little')
    assert word(0x59dc70+4*raw[offset(0x59dca0+27564-0x6b6c)]) == 0x59a585
    assert word(0x59dab4+4*raw[offset(0x59dad0+22125-0x5625)]) == 0x5997d2
    assert word(0x61b440+4*(48080-0xbbc9)) == 0x61937b
    assert [word(t+0xd0) for t in (0xd41f1c, 0xd4271c, 0xd4291c)] == [0x5a8670,0x5a9780,0x5a98c0]
    assert word(0xd42b1c+0xd8) == 0x5a9a90 and word(0xd59374+0x194) == 0x6bf8a0
    for table, name, entries in [
            (0xd3df74, b'CNEquipmentSoulChaser', {0xd0: 0x5a3fe0, 0xdc: 0x5a3fd0, 0xe0: 0x5a3f30, 0x1e4: 0x5a3f80}),
            (0xd20144, b'CNChangeStatus', {0x50: 0x5b5fc0, 0x64: 0x4712a0})]:
        start = offset(word(word(table-4)+12)+8)
        assert raw.startswith(b'.?AV'+name+b'@@\0', start)
        assert all(word(table+slot) == handler for slot, handler in entries.items())
    assert word(0x599545) == 20143 and word(0x5a404b) == word(0x5a405b) == 3187
    assert word(0x5a4087) == 60000 and word(0x591f78) == 1000
    assert [word(0x5b1668+i*4) for i in (4, 31)] == [0x5b0ae7, 0x5b0b4e]
    assert [word(i) for i in range(0xddbd48,0xddbd84,4)] == [21,22,23,24,25,44,45,46,47,76,77,78,79,80,82]
    pvf = Archive.open(path)
    group_table = pvf.read('etc/itemgroupname.tbl')
    tokens, _, errors = lex(decode(group_table)[1])
    assert not errors and len(tokens) % 2 == 0
    numbers = {name['value'].strip(chr(96)): int(number['value'])
               for number, name in zip(tokens[::2], tokens[1::2])}
    groups = Counter()
    scopes, slots = Counter(), Counter()
    selected = []
    for row in registry(pvf, 'equipment/equipment.lst'):
        data = pvf.read(row['path'])
        tree = fields(data)
        slot = next(v[0] for k, v, _ in tree if k == '[equipment type]')
        if slot not in SLOTS:
            continue
        slots[slot] += 1
        scopes.update(k for k, _ in walk(tree))
        for key, values, _ in tree:
            if key == '[item group name]':
                name, = values
                groups[name] += 1
        records = [(k, v) for k, v, _ in tree if k in TAGS]
        if records:
            item = dict(id=row['id'], path=row['path'], sha256=digest(data), records=records)
            for k, values in records:
                if k == '[attack info]':
                    path = row['path'].rsplit('/', 1)[0] + '/' + values[0]
                    item['attack'] = dict(path=path, sha256=digest(pvf.read(path)))
            selected.append(item)
    return dict(exe_sha256=EXE_HASH, pvf_sha256=digest(pvf.data), version=pvf.version,
                ranges={name: [hex(a), hex(b), digest(raw[offset(a):offset(b)])]
                        for name, (a, b) in RANGES.items()},
                item_group_table_sha256=digest(group_table),
                item_groups={name: [numbers[name], count] for name, count in sorted(groups.items())},
                slots=slots, counts_by_scope=dict(sorted(scopes.items())), equipment=selected)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    report = build()
    if args.check and report['pvf_sha256'] != json.loads(OUTPUT.read_bytes())['pvf_sha256']:
        # 逐件校验两包的 EQU、关联 ATK 和作用域，完整证据仍以登记时的原包为准。
        from version_manifest import load_sources
        original = build(load_sources()['client'] / 'Script.pvf')
        assert report == dict(original, pvf_sha256=report['pvf_sha256']), '项目装备作用域或 EXE 区间已变化'
        report = original
    content = (json.dumps(report, ensure_ascii=False, indent=2) + '\n').encode()
    if args.check:
        assert content == OUTPUT.read_bytes(), '装备作用域或 EXE 区间已变化'
    else:
        OUTPUT.write_bytes(content)
    print(sum(report['slots'].values()), len(report['counts_by_scope']), len(report['equipment']))
