"""从本机 Citris-60 登记表重建鬼泣、阿修罗技能范围及本次核对的原版指令片段。"""
import argparse
import json
import re

from swordman_evidence import Archive, ROOT, EXE_HASH, decode, load_pe, registry, sha

OUT = ROOT / 'docs/pvf-script/evidence/soulbringer-asura-exe.json'
RANGES = {
    'career_particle': (0x4eb8f0, 0x4ebbe1), 'particle_parent': (0x456960, 0x456990),
    'particle_emit': (0x93c1b0, 0x93c213), 'particle_bind': (0x521b70, 0x521d00),
    'particle_parent_update': (0x522d96, 0x523240),
    'hard_charge_input': (0x78c38d, 0x78c554), 'hard_charge': (0x787eae, 0x78829e),
    'hard_attack': (0x79447e, 0x794e05), 'ghost_drive': (0x640d80, 0x64114c),
    'sleep_apply': (0x4c40b2, 0x4c4146), 'sleep_update': (0x528ad0, 0x528c18),
    'sleep_before_hit': (0x4c01bc, 0x4c020d), 'sleep_after_hit': (0x526d3a, 0x526d7f),
    'sleep_end': (0x52936c, 0x529415), 'sleep_recovery': (0x7a6b50, 0x7a6b8a),
    'damage_fall': (0x4ca65e, 0x4cadce), 'damage_recovery': (0x4c9660, 0x4c96df),
    'damage_landing': (0x4cc623, 0x4ccc39),
    'ghost_step_fade': (0x5c44a0, 0x5c4760), 'ghost_step_draw': (0x5c4b50, 0x5c4d30),
    'ghost_step_protection': (0x4be267, 0x4be310), 'ghost_step_body': (0x4a4b30, 0x4a4ba0),
    'rasa_mark': (0x63e820, 0x63e895), 'rasa_bind': (0x63fbdc, 0x63fc5a),
    'kalla_return': (0x78f6f0, 0x78f8f0), 'kalla_air_limit': (0x78258c, 0x782645),
    'blache_ball_receive': (0x786cf6, 0x786dbe), 'blache_ball': (0x63c4cd, 0x63c860),
    'blache_ball_flight': (0x63a1c0, 0x63a3f0), 'blache_ball_reward': (0x783c70, 0x783d40),
    'blache_bonus_forward': (0x5b5fc0, 0x5b6005), 'appendage_icon_gate': (0x57908a, 0x5790c9),
    'swordman_cast_armor': (0x78873b, 0x7887cd), 'tombstone_armor_exit': (0x7932a4, 0x7932e4),
    'blache_aura_compare': (0x63ac50, 0x63acea), 'blache_aura_leave': (0x63ab30, 0x63ac44),
    'blache_aura_type': (0x639ed0, 0x639f32), 'blache_ball_tail': (0x63c860, 0x63c965),
    'draw_tail_project': (0x87e0a0, 0x87e187), 'draw_tail_order': (0x87e210, 0x87e3a4),
    'draw_tail_path': (0x87e660, 0x87f4dc), 'draw_tail_angle': (0xd48d70, 0xd48d74),
    'keiga_start_and_loop': (0x5c7b50, 0x5c7c09), 'keiga_break': (0x5c80b0, 0x5c8370),
    'appendage_defense': (0x579990, 0x5799e8), 'keiga_hit': (0x946cf0, 0x946d7c),
    'hit_notification': (0x944700, 0x9447bd), 'checked_hit': (0x4f91c0, 0x4f9280),
    'ghost_slash_fade': (0x7a12ef, 0x7a1417), 'ghost_slash_remove': (0x786de0, 0x786e60),
    'aura_field_range': (0x577e00, 0x577e44), 'aura_field_scan': (0x578320, 0x578480),
    'aura_field_clear': (0x577ff0, 0x578030), 'aura_relation': (0x6403d0, 0x640420),
    'aura_clock': (0xb2fa40, 0xb2faa0), 'aura_dismiss': (0x6404d0, 0x640506),
    'rasa_dismiss': (0x63e740, 0x63e780), 'rasa_attached': (0x63fce8, 0x63fdba),
    'rasa_status': (0x63f3a4, 0x63f752), 'tombstone_tick': (0x649280, 0x6493a5),
    'tombstone_child': (0x648c70, 0x648f43), 'dark_passive': (0x791b85, 0x791c40),
    'moon_input': (0x78271f, 0x782778), 'moon_stage': (0x79a614, 0x79a63c),
    'blache_coordinate': (0x4f2e70, 0x4f2ea7), 'effect_message': (0x5c37c0, 0x5c3880),
    'attribute_stuck': (0x5b0a53, 0x5b0a74), 'shake_timer': (0x548e20, 0x548eee),
    'bremen_interval': (0x6411dc, 0x64144b), 'bremen_priority': (0x640ad0, 0x640d0d),
    'field_disappear': (0x640821, 0x64092d), 'fear_priority': (0x5c2407, 0x5c243e),
    'tombstone_level': (0x64904d, 0x64905a), 'tombstone_drop': (0x649355, 0x64936c),
    'ghost_step_input': (0x78d50e, 0x78d681), 'ghost_step_stage_names': (0xfe2180, 0xfe2194),
    'ghost_step_clips': (0x5c4340, 0x5c449f), 'ghost_step_stage': (0x5c4760, 0x5c489c),
    'ghost_step_run': (0x5c4950, 0x5c4b50), 'ghost_slash_input': (0x78e3f9, 0x78e614),
    'ghost_slash': (0x7968d0, 0x796e05), 'ghost_slash_targets': (0x78707c, 0x787275),
    'ghost_slash_hit': (0x788ab3, 0x788d9e), 'ghost_slash_release': (0x782870, 0x7829bb),
    'keiga_input': (0x78d7ea, 0x78d90d), 'keiga_damage': (0x5c7d60, 0x5c80b0),
    'tombstone_input': (0x78db26, 0x78dce2), 'rasa_tombstone_cast': (0x79e63c, 0x79e78b),
    'rasa_field': (0x63edbc, 0x63f1da), 'kalla_input': (0x78f485, 0x78f6f0),
    'kalla_attack': (0x78a2f0, 0x78aa05), 'kalla_state': (0x79959e, 0x799a00),
    'blache_spawn': (0x77eb30, 0x77eda0), 'blache_trigger': (0x63aa75, 0x63ab02),
    'blache_attack_change': (0x63b3b8, 0x63b530), 'blache_layers': (0x63b99b, 0x63bb90),
    'blache_floor_layout': (0xdba104, 0xdba198), 'blache_floor': (0x63bc2a, 0x63bd61),
    'blache_recede': (0x63a9d0, 0x63ab21), 'blache_finished': (0x63b788, 0x63b7d1),
    'blache_floor_end': (0x63c2d2, 0x63c4cd), 'blache_floor_scale': (0xaddac0, 0xaddc30),
    'attached_offset': (0x4a7269, 0x4a72a5),
    'blache_spread': (0x63bd70, 0x63bf99), 'blache_particles': (0x63b2f8, 0x63b788),
    'blache_aura': (0x63b7e0, 0x63b929), 'blache_visual_release': (0x639f40, 0x639f99),
    'blache_particle_factory': (0x4b07e0, 0x4b089c), 'particle_owner': (0x93b340, 0x93b390),
    'particle_reset': (0x456910, 0x45693e), 'particle_credit': (0x93d4e0, 0x93d53f),
    'particle_batch': (0x93bda0, 0x93c243), 'particle_scene': (0x520160, 0x5201bf),
    'particle_visual_angle': (0x4a5ec0, 0x4a5f56), 'particle_angle_draw': (0x4a73bb, 0x4a73da),
    'blache_bubbles': (0x63cbb0, 0x63cd09), 'blache_bubble_layout': (0xdba198, 0xdba21c),
    'blache_read_data': (0x63a580, 0x63a776), 'blache_field_clocks': (0x63bb80, 0x63bc2a),
    'blache_kill_before_after': (0x639ff0, 0x63a1af), 'blache_bubble_clear': (0x63b140, 0x63b1bf),
    'blache_progress': (0x63bdb0, 0x63c2d2),
    'dark_friendship': (0x791b6c, 0x791c61), 'sense_violent_temper': (0x791cc0, 0x791e70),
    'armor_wear': (0x780f60, 0x780fb2), 'back_stuck': (0x5b0997, 0x5b09f0),
    'stuck_defense': (0x4bd0e0, 0x4bd200), 'counter_passive': (0x791f76, 0x792034),
    'counter_check': (0x4dd2d0, 0x4dd325), 'counter_states': (0x4c96e0, 0x4c9720),
    'counter_apply': (0x7a0c70, 0x7a0cb5), 'ghost_power_up': (0x792700, 0x7927ca),
    'dark_aura': (0x791e70, 0x791f76), 'dark_aura_entry': (0x7a27c0, 0x7a283d),
    'aura_update': (0x5e41c0, 0x5e4410), 'aura_compare': (0x578030, 0x5781f3),
    'dark_aura_effect': (0x5c20e0, 0x5c24ff), 'ghost_input': (0x78dcdf, 0x78de3d),
    'ghost_skills': (0xfe8960, 0xfe8970), 'ghost_cast': (0x79e51d, 0x79e5a7),
    'ghost_start': (0x641160, 0x641582), 'ghost_update': (0x640640, 0x640979),
    'periodic': (0xb2faa0, 0xb2fb10), 'authority': (0x4a8e70, 0x4a8ead),
    'wave_skills': (0xfe8970, 0xfe897c), 'wave_input': (0x78c9a0, 0x78caa3),
    'wave_start': (0x795a65, 0x795edb), 'wave_update': (0x788610, 0x78873b),
    'ice_wave': (0x6456f0, 0x645e82), 'ice_wave_particles': (0x44ed96, 0x44ee15),
    'fire_wave': (0x63ffe0, 0x640320), 'weapon': (0x4dcbd0, 0x4dcbf2),
    'create': (0x4fa3a0, 0x4fa610), 'coordinates': (0x4fa8f0, 0x4faa29),
    'receive_hit': (0x944433, 0x944890), 'receive_damage': (0x944890, 0x944cee),
    'receive_create': (0x944cee, 0x944e50), 'attachment': (0x4a8c30, 0x4a8ce0),
    'flip': (0x4ba080, 0x4ba0d7), 'scale': (0xaddac0, 0xaddc20),
    'render': (0x54a6c0, 0x54aab4), 'geometry': (0xbbc420, 0xbbca5b),
    'blache_input': (0x791222, 0x791418), 'blache_cast': (0x79bf1b, 0x79c1f5),
    'blache_owned_ghosts': (0x63adb0, 0x63afd0), 'blache_consume': (0x63afd0, 0x63b134),
    'blache_attached': (0x77d8c0, 0x77d9be), 'blache_attack': (0x63b1c0, 0x63b2b0),
    'swamp_update': (0x63bd70, 0x63c066), 'ghost_disappear': (0x6404d0, 0x640506),
    'rasa_disappear': (0x63e740, 0x63e776), 'ghost_step': (0x79eaf7, 0x79ec2b),
    'keiga': (0x79ef0e, 0x79f056), 'kalla': (0x79f910, 0x79f9fc),
    'eye_input': (0x791459, 0x791540), 'eye_cast': (0x79c1f5, 0x79c4ce),
    'eye_check': (0x77d9c0, 0x77d9de), 'eye_attack': (0x793eae, 0x793ed9),
    'eye_spear': (0x781514, 0x7816ac), 'eye_claw': (0x78c119, 0x78c221),
    'eye_wheel': (0x7879d5, 0x787a50), 'eye_finish': (0x5c8f30, 0x5c8ffb),
}


def build():
    """适合度与成长上限必须同时满足，普通技能和觉醒技能各取相应上限。"""
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    if sha(raw) != EXE_HASH:
        raise ValueError('DNF.exe 版本与已核对地址不符')
    path = ROOT / 'dnf-client/Script.pvf'
    pvf = Archive.open(path)
    strings = (path.parent / 'Strings/skill.txt').read_bytes().decode('gbk')
    names = dict(line.split('>', 1) for line in strings.splitlines() if '>' in line)
    skills = {'2': {}, '4': {}}
    for entry in registry(pvf, registry(pvf, 'skill/skilllist.lst')[0]['path']):
        if not entry['path'].startswith('skill/swordman/'):
            continue
        body = pvf.read(entry['path'])
        text = ' '.join(decode(body)[1].split())

        def values(tag):
            """读连续整数，适合度为空时保留空列。"""
            match = re.search(re.escape('[' + tag + ']') + r' ([\d -]*)', text)
            return list(map(int, match[1].split())) if match else []

        first, second = values('growtype maximum level'), values('second growtype maximum level')
        for growth in (2, 4):
            if values('skill fitness growtype') == [growth] and first[growth] > 0 and first[0] == 0:
                limit, awakening = first[growth], False
            elif 1 in values('skill fitness second growtype') and second[growth * 2] > 0:
                limit, awakening = second[growth * 2], True
            else:
                continue
            name = re.search(r'\[name\] <12::([^>]+)>', text)[1]
            skills[str(growth)][str(entry['id'])] = dict(
                name=names[name], path=entry['path'], sha256=sha(body), awakening=awakening,
                limit=limit, requires=values('pre required skill'))
    return dict(exe_sha256=EXE_HASH, version=pvf.version, pvf_sha256=sha(path.read_bytes()),
                skills=skills, ranges={k: [hex(a), hex(b), sha(raw[offset(a):offset(b)])]
                                      for k, (a, b) in RANGES.items()})


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--check', action='store_true')
    evidence = build()
    if parser.parse_args().check:
        if json.loads(OUT.read_bytes()) != evidence:
            raise SystemExit('本地证据与仓库记录不一致')
    else:
        OUT.write_bytes((json.dumps(evidence, indent=2, ensure_ascii=False) + '\n').encode())
    for growth, entries in evidence['skills'].items():
        print(growth, len(entries), {i: s['name'] for i, s in entries.items()})
