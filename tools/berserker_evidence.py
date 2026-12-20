"""只从 Citris-60 的技能登记表、字符串和同版可执行文件生成狂战士证据。"""
import json
import re
from swordman_evidence import Archive, ROOT, EXE_HASH, decode, load_pe, registry, sha

OUT = ROOT / 'docs/pvf-script/evidence/berserker-exe.json'
RANGES = {
    'object_coordinates': (0x4fa8f0, 0x4faa29), 'attachment': (0x4a8c30, 0x4a8ce0),
    'object_render': (0x4a6e70, 0x4a7300), 'ground_render': (0x4a7300, 0x4a76a1),
    'ground_order': (0x51c5e5, 0x51c637), 'hop_back': (0x5fc890, 0x5fca42),
    'eruption_groups': (0xfe63a8, 0xfe63c0), 'eruption_positions': (0xdbb710, 0xdbb748),
    'eruption_interval': (0xb2fa40, 0xb2fb0e), 'frenzy_color': (0x5c3800, 0x5c3900),
    'overlay': (0x4a2510, 0x4a2566), 'rave_wave': (0x77dc45, 0x77df8b),
    'rave_release': (0x782c80, 0x782f25), 'rave_hold': (0x5b93b0, 0x5b98c9),
    'rave_contact': (0x648810, 0x64888c), 'rave_control': (0x78a12e, 0x78a2eb),
    'rave_release_audio': (0x79398b, 0x7939a9), 'rave_attachment_table': (0xdbba94, 0xdbbae8),
    'attachment_target': (0x578f40, 0x5790c9), 'armor_override': (0x4f8d60, 0x4f8e20),
    'armor_body': (0x4baf30, 0x4bb0b5), 'hellbenter_cast_flip': (0x5c5d21, 0x5c5d74),
    'actor_back_front': (0x4c9f20, 0x4ca05b), 'appendage_render': (0x5797d0, 0x5798a5),
    'hellbenter_mirror': (0x5c73c0, 0x5c7576), 'column_stop': (0x6431fe, 0x64325d),
    'hellbenter_cast_reset': (0x5c64ca, 0x5c64e4), 'ani_frame_sound': (0xad8290, 0xad8409),
    'column_attachments': (0x6435c7, 0x643681), 'column_fade_layer': (0x6432cf, 0x6432f6),
    'column_play': (0x64359c, 0x6435b4),
    'personal_cast': (0x4e0560, 0x4e0849), 'personal_cast_material': (0x4e3870, 0x4e38d4),
    'cast_offsets': (0xd28464, 0xd284b4), 'cast_keys': (0xd29884, 0xd29894),
    'cast_commands': (0x4e82be, 0x4e8448), 'target_type': (0x501350, 0x501378),
    'champion': (0x4a9920, 0x4a9943), 'blast_callback': (0x63d4a0, 0x63d681),
    'column_motion': (0x64307e, 0x6431d1), 'column_contact': (0x642c10, 0x642fca),
    'column_table': (0xdbab64, 0xdbab94), 'column_color': (0x5c6870, 0x5c69b0),
    'column_hold': (0x5c72f0, 0x5c73b1), 'column_release': (0x5c5ca0, 0x5c5cdf),
    'column_expire': (0x5c61e0, 0x5c6222), 'column_hit_vtable': (0xdbab94, 0xdbabb8),
    'column_target': (0x7a6fb0, 0x7a6fe3), 'hit_target': (0x4f91c0, 0x4f928a),
    'monster_defense': (0x5067a0, 0x5067c2), 'defense_gate': (0x4bcf50, 0x4bcf78),
    'grab_target': (0x4bc280, 0x4bc362),
    'column_timing': (0x5c6610, 0x5c6659), 'outrage_particles': (0x6476b3, 0x647b04),
    'availability': (0x782170, 0x782870), 'cancel': (0x77d0d0, 0x77d3c0),
    'low_hp': (0x5c84e0, 0x5c8700), 'bleed_level': (0x77da20, 0x77db16),
    'memory': (0x783d30, 0x783f90), 'memory_clock': (0x78449e, 0x7844b2),
    'cast_target': (0x4e8e77, 0x4e8f98), 'target_list': (0x4e7cc0, 0x4e7dd4),
    'target_control': (0x4ed490, 0x4ed944), 'target_state': (0x4ea690, 0x4ea800),
    'sacrifice': (0x78cb01, 0x78ccf3), 'sacrifice_release': (0x79dac1, 0x79df84),
    'pinch': (0x78d92a, 0x78db02), 'pinch_restore': (0x79e11c, 0x79e493),
    'congestion': (0x7922ff, 0x7923ca), 'congestion_stats': (0x5c8a10, 0x5c8bc0),
    'frenzy': (0x791630, 0x7918e3), 'frenzy_cast': (0x79f315, 0x79f6bf),
    'frenzy_cost': (0x5c39d0, 0x5c3c60), 'frenzy_death': (0x5c3ca0, 0x5c42a0),
    'frenzy_ball': (0x7a1420, 0x7a1bd0), 'frenzy_combo': (0x79d7e9, 0x79d9cd),
    'frenzy_cooldown': (0x77e7cb, 0x77e899), 'dual_sword': (0x780fc0, 0x781346),
    'dual_sword_hit': (0x63e080, 0x63e480), 'blast_blood': (0x79df84, 0x79e11c),
    'blast_objects': (0x63ce40, 0x63d650), 'bloody_rave': (0x78f23f, 0x78f461),
    'rave_attach': (0x785a38, 0x785d3e), 'rave_pull': (0x5ac180, 0x5ac400),
    'rave_motion': (0x798f84, 0x799508), 'rave_slash': (0x782ff0, 0x78354b),
    'rave_cost': (0x77e8f0, 0x77e9eb), 'outrage': (0x7906a2, 0x7908be),
    'outrage_jump': (0x78969a, 0x789a29), 'outrage_motion': (0x797af0, 0x797ede),
    'outrage_floor': (0x647370, 0x647de5), 'hellbenter': (0x790eb0, 0x79103f),
    'hellbenter_scan': (0x5c5ce0, 0x5c6000), 'hellbenter_duration': (0x77cf60, 0x77cfbd),
    'hellbenter_watch_draw': (0x5c69b0, 0x5c75fe),
    'hellbenter_cast': (0x79f6bf, 0x79f901), 'hellbenter_hit': (0x5c6660, 0x5c6900),
    'receive': (0x786b41, 0x786cc9), 'hellbenter_ball': (0x7a1bd0, 0x7a2190),
    'hellbenter_speed': (0x781f20, 0x782170), 'finish': (0x79b184, 0x79b385),
    'column_create': (0x78be6b, 0x78c077), 'column': (0x642020, 0x642e60),
    'column_state': (0x6431e0, 0x643850), 'flip': (0x4ba080, 0x4ba0d7),
    'render': (0x54a6c0, 0x54aab4), 'geometry': (0xbbc420, 0xbbca5b),
}


def build():
    """用转职下标 3 和二次成长上限列 6 分开确定职业技能及觉醒技能。"""
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert sha(raw) == EXE_HASH
    path = ROOT / 'dnf-client/Script.pvf'
    pvf = Archive.open(path)
    strings = (path.parent / 'Strings/skill.txt').read_bytes().decode('gbk')
    names = dict(line.split('>', 1) for line in strings.splitlines() if '>' in line)
    skills = {}
    for entry in registry(pvf, registry(pvf, 'skill/skilllist.lst')[0]['path']):
        if not entry['path'].startswith('skill/swordman/'):
            continue
        body = pvf.read(entry['path'])
        text = ' '.join(decode(body)[1].split())

        def values(tag):
            """读取标签后的全部连续整数。"""
            match = re.search(re.escape('[' + tag + ']') + r' ([\d -]*)', text)
            return list(map(int, match[1].split())) if match else []

        first, second = values('growtype maximum level'), values('second growtype maximum level')
        if values('skill fitness growtype') == [3] and first[3] > 0 and first[0] == 0:
            limit, awakening = first[3], False
        elif 1 in values('skill fitness second growtype') and second[6] > 0:
            limit, awakening = second[6], True
        else:
            continue
        name = re.search(r'\[name\] <12::([^>]+)>', text)[1]
        skills[str(entry['id'])] = dict(name=names[name], path=entry['path'], sha256=sha(body),
            awakening=awakening, limit=limit, requires=values('pre required skill'))
    return dict(exe_sha256=EXE_HASH, version=pvf.version, pvf_sha256=sha(path.read_bytes()), skills=skills,
                ranges={k: [hex(a), hex(b), sha(raw[offset(a):offset(b)])] for k, (a, b) in RANGES.items()})


if __name__ == '__main__':
    evidence = build()
    OUT.write_bytes((json.dumps(evidence, indent=2, ensure_ascii=False) + '\n').encode())
    print({i: s['name'] for i, s in evidence['skills'].items()})
