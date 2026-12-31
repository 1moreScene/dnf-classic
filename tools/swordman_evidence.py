"""从 Citris-60 的转职与觉醒适合度、等级上限和同版映像生成剑魂技能索引。"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import struct

from equipment_effect_evidence import Archive, EXE_HASH, ROOT, decode, load_pe, registry

OUT = ROOT / 'docs/pvf-script/evidence/swordman-exe.json'
RANGES = {
    'field_fade': (0x643d60, 0x643eec), 'flip_frame_at': (0xad8030, 0xad8079),
    'flip_frames': (0x4ba080, 0x4ba0d7), 'field_flip': (0x643cb0, 0x643d56),
    'flip_draw': (0xad5da0, 0xad5ed1), 'flip_dispatch': (0x54a6c0, 0x54aab4),
    'flip_texture': (0xbcbd10, 0xbcbd6f), 'texture_geometry': (0xb96ef0, 0xb97130),
    'mirror_vertices': (0xbbc420, 0xbbca5b), 'charge_input': (0x78f96c, 0x78fcb9),
    'charge_start': (0x79a36a, 0x79a604), 'charge_key_group': (0xb47150, 0xb47189),
    'charge_speed': (0x4c4570, 0x4c45d6), 'charge_blast': (0x78b304, 0x78b4c8),
    'charge_match': (0x56b360, 0x56b4c0), 'charge_clock': (0xbc3b90, 0xbc3bf0),
    'charge_percent': (0x43f720, 0x43f749), 'charge_interpolate': (0xbc7400, 0xbc742a),
    'grand_wave_input': (0x7908db, 0x790ab0),
    'skill_steel': (0x91dc26, 0x91dc77), 'steel_load': (0x565720, 0x56576a),
    'steel_teacher': (0x98b4b0, 0x98b8c3), 'steel_sp': (0x91d180, 0x91d1bd),
    'steel_list': (0x98a2b0, 0x98a348), 'steel_buy': (0x98a8e7, 0x98a9cc),
    'steel_quest': (0xa710cb, 0xa710e4),
    'swordman_cancel': (0x77d0d0, 0x77d3c0), 'swordman_equip': (0x77d3c0, 0x77d4a0),
    'weapon_required': (0x4c74f4, 0x4c75cc), 'weapon_passive': (0x792700, 0x7928b0),
    'weapon_mastery': (0x7919b0, 0x791c61), 'armor_mastery': (0x4e298f, 0x4e29b5),
    'hard_input': (0x78c38d, 0x78c554), 'hard_enter': (0x79447e, 0x794e05),
    'hard_step': (0x7881bc, 0x78829e),
    'flash': (0x600f60, 0x601250), 'tail': (0x63c860, 0x63c970),
    'tail_draw': (0x87e090, 0x87e310), 'tail_path': (0x87e660, 0x87f0b0),
    'finish_draw': (0x77e0c6, 0x77e230), 'field_cleanup': (0x643df1, 0x643ef0),
    'casting': (0x4e8aed, 0x4e8d10), 'release_input': (0x78ce73, 0x78cfb9),
    'release_cast': (0x79e78b, 0x79e921), 'release_end': (0x5f4280, 0x5f42b6),
    'release_exit': (0x793196, 0x7931dc), 'upper_enter': (0x79d14a, 0x79d2ae),
    'attack_event': (0x4deb40, 0x4deb90), 'attack_success': (0x4beac0, 0x4beb48),
    'release_direction': (0x5f3890, 0x5f38a4),
    'bremen_cast': (0x79e5a7, 0x79e631), 'bremen_status': (0x5c1d30, 0x5c20ba),
    'bremen_scan': (0x6403d0, 0x640d15), 'blood_input': (0x7900eb, 0x79022c),
    'blood_enter': (0x796170, 0x796480), 'blood_contact': (0x785647, 0x78572b),
    'blood_follow': (0x5c4e40, 0x5c5070), 'blood_release': (0x785280, 0x785410),
    'blood_hit': (0x78ab89, 0x78af7f), 'blood_rate': (0x79fc50, 0x79fca1),
    'blood_blast': (0x641720, 0x641ad0),
    'grand_input': (0x7908d9, 0x790db7), 'grand_enter': (0x799b0d, 0x799ecd),
    'grand_charge': (0x78af7f, 0x78b202), 'grand_exit': (0x793a7d, 0x793b46),
    'grand_wave': (0x641af0, 0x641e20), 'grand_dust': (0x44ed59, 0x44ed82),
    'auto_input': (0x78c554, 0x78c5fe), 'overdrive_input': (0x78de3d, 0x78df17),
    'buff_entry': (0x4e940b, 0x4e9588), 'buff_exit': (0x4e8976, 0x4e89fb),
    'buff_sound': (0x79f9fc, 0x79fa7c), 'overdrive': (0x792110, 0x7922f6),
    'auto_guard': (0x7923c9, 0x7924f6), 'guard': (0x784d5d, 0x785135),
    'hit_seed': (0x944608, 0x944653), 'hit_random': (0x93f9d0, 0x93fa14),
    'defense': (0x77d030, 0x77d0ca), 'durability_up': (0x791c61, 0x791cc0),
    'wear': (0x780ed0, 0x780f53), 'draw': (0x45c950, 0x45caa6),
    'critical_report': (0x944890, 0x944cc7), 'critical': (0x783f90, 0x7840b4),
    'status': (0x4770b0, 0x477149), 'status_attach': (0x5b5fc0, 0x5b6005),
    'limit': (0x578f40, 0x5790c6), 'expire': (0x579630, 0x57964e),
    'hitback_roll': (0x785135, 0x785259), 'hitback_request': (0x786134, 0x786284),
    'hitback': (0x794e05, 0x794f4f), 'pause_receive': (0x945da4, 0x945e98),
    'hitback_end': (0x7885e9, 0x788610), 'hitback_skill': (0x4d9b00, 0x4d9b21),
    'pause_send': (0x40fa20, 0x40fa3c), 'pause': (0x4a7960, 0x4a7c50),
    'state_pause': (0x942d75, 0x942e00), 'active_source': (0x43e3d0, 0x43e3d8),
    'illusion_input': (0x78ef8f, 0x78f21c), 'illusion': (0x798d2d, 0x798f7f),
    'illusion_effect': (0x77e580, 0x77e6f0), 'illusion_wave': (0x789ea4, 0x78a12e),
    'hundred_input': (0x7910b3, 0x791215), 'hundred': (0x79b393, 0x79bf08),
    'illusion_1a': (0x78686f, 0x786910), 'illusion_input_rate': (0x4e4970, 0x4e4a80),
    'illusion_object': (0x645eb0, 0x646750), 'illusion_ctor': (0x5fcb70, 0x5fccd0),
    'illusion_send': (0x6fb680, 0x6fb720), 'effect_receive': (0x945cfc, 0x945da4),
    'hundred_hit': (0x78ba5c, 0x78be6b), 'hundred_position': (0x77d820, 0x77d8b2),
    'hundred_group': (0x787290, 0x787780), 'hundred_slash': (0x7928b0, 0x792d20),
    'hundred_ground_draw': (0x643ba0, 0x643caa),
    'hundred_object': (0x643cb0, 0x644086), 'hundred_sword': (0x644570, 0x64543c),
    'afterimage_layers': (0xad8bd0, 0xad8d80),
    'afterimage_setup': (0x8803d0, 0x880559), 'afterimage_draw': (0x5ba150, 0x5ba37e),
    'hundred_dash': (0x644370, 0x6444b6), 'illusion_wave_hit': (0x646610, 0x6467af),
    'hundred_point': (0x6438f0, 0x643993), 'hundred_ctor': (0x5fe590, 0x5fe600),
    'moonlight_input': (0x7903e9, 0x790684), 'moonlight': (0x79a609, 0x79aa8c),
    'moonlight_layers': (0x78b572, 0x78b5d4), 'moonlight_leave': (0x793bad, 0x793bd9),
    'gore_cost': (0x78e99c, 0x78eacc), 'gore_object': (0x7893ee, 0x78969a),
    'object_factory': (0x6127e0, 0x6131b2), 'normal_wave': (0x5f20b0, 0x5f22d0),
    'vane_object': (0x7890b6, 0x7893ee), 'hop_object': (0x789a5d, 0x789ea4),
    'normal_wave_input': (0x78c9a0, 0x78cae3), 'normal_wave_entry': (0x795a65, 0x795edb),
    'normal_wave_cast': (0x788610, 0x788736), 'khazan_input': (0x78dcdf, 0x78de3d),
    'khazan_cast': (0x79e493, 0x79e51d), 'khazan_ctor': (0x5f3080, 0x5f3100),
    'khazan_area': (0x640640, 0x640d10), 'khazan_motion': (0x641160, 0x641590),
    'vane_input': (0x78e860, 0x78e989), 'vane_entry': (0x79740a, 0x7978fd),
    'vane_contact': (0x78572b, 0x78584e), 'vane_release': (0x785410, 0x785582),
    'vane_follow': (0x5c5170, 0x5c55a0), 'vane_wind': (0x6494a0, 0x649850),
    'vane_ctor': (0x5fbf40, 0x5fbfa0), 'vane_bind': (0x7a0590, 0x7a0670),
    'gore_entry': (0x7978fd, 0x797ae3), 'gore_rate': (0x79fd10, 0x79fd90),
    'gore_bleed': (0x77da20, 0x77db00), 'hop_entry': (0x797ede, 0x798304),
    'hop_input': (0x78eafc, 0x78ecea), 'hop_parameters': (0x5fc5b0, 0x5fca40),
    'move_horizontal': (0x4f8320, 0x4f8450), 'timer': (0xb2fa40, 0xb2fb10),
    'gore_parameters': (0x5fc2b0, 0x5fc570),
}


def sha(data):
    """固定本次核对所用文件或指令区间。"""
    return hashlib.sha256(data).hexdigest()


def skill_index(path):
    """按剑魂的转职下标 1 和第一次觉醒列过滤，排除通用技能与其他职业的同号觉醒。"""
    pvf = Archive.open(path)
    strings = (path.parent/'Strings/skill.txt').read_bytes().decode('gbk')
    names = dict(line.split('>', 1) for line in strings.splitlines() if '>' in line)
    skills, base, shared, steal = {}, {}, {}, {}
    for entry in registry(pvf, registry(pvf, 'skill/skilllist.lst')[0]['path']):
        if not entry['path'].startswith('skill/swordman/'):
            continue
        body = pvf.read(entry['path'])
        text = ' '.join(decode(body)[1].split())

        def values(tag):
            """读回连续数值，空声明保留空表。"""
            match = re.search(re.escape('[' + tag + ']') + r' ([\d -]*)', text)
            return list(map(int, match[1].split())) if match else []

        first = values('growtype maximum level')
        second = values('second growtype maximum level')
        if values('skill fitness growtype') == [1] and first[1] > 0:
            collection, limit, growth = skills, first[1], 1
        elif 1 in values('skill fitness second growtype') and second[2] > 0:
            collection, limit, growth = skills, second[2], 0x11
        elif first[0] > 0:
            collection, limit, growth = base, first[0], 0
        elif first[1] > 0:
            collection = steal if values('steel learning skill') else shared
            limit, growth = first[1], 1
        else:
            continue
        name = re.search(r'\[name\] <12::([^>]+)>', text)[1]
        collection[str(entry['id'])] = dict(
            name=names[name], path=entry['path'], sha256=sha(body),
            growth=growth, limit=limit, limits=first, second_limits=second,
            fitness=values('skill fitness growtype'), requires=values('pre required skill'),
            steal=values('steel learning skill'))
    return dict(version=pvf.version, skills=skills, base=base, shared=shared, steal=steal)


def build(original=None):
    """显式指定原包时保留原始 PVF 指纹，同时逐项核对运行包的技能表和脚本摘要。"""
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert sha(raw) == EXE_HASH
    runtime = ROOT / 'dnf-client/Script.pvf'
    path = Path(original or os.environ.get('CITRIS_TEST_PVF') or runtime)
    index = skill_index(path)
    if not runtime.samefile(path):
        installed = skill_index(runtime)
        for key, data in index.items():
            assert installed[key] == data, f'剑魂 {key} 与原包不一致'

    def word(va):
        """读回本版虚表和分派表中的四字节项。"""
        return struct.unpack_from('<I', raw, offset(va))[0]

    return dict(exe_sha256=EXE_HASH, **index, pvf_sha256=sha(path.read_bytes()), overdrive=word(0xfe8958),
                tables={hex(start): [word(start + n*4) for n in range(count)]
                        for start, count in [(0xdea100, 8), (0xdea130, 24), (0xdea190, 24),
                                             (0xdea1f0, 6), (0xdea208, 6), (0xdea220, 24),
                                             (0xdea280, 14), (0xdea2b8, 7)]},
                virtual={hex(i): hex(word(0xdf1844+i)) for i in
                         [0x128, 0x1c4, 0x270, 0x274, 0x278, 0x27c, 0x650, 0x784, 0x7b4]},
                hitback_end=word(0x7918f4 + raw[offset(0x791978 + 21)] * 4),
                states={str(i): hex(word(0x79fb64+4*(i-8))) for i in range(19, 53)},
                update={str(i): hex(word(0x7918f4+4*raw[offset(0x791978+i)]))
                        for i in range(19, 53)},
                ranges={key: [hex(start), hex(end), sha(raw[offset(start):offset(end)])]
                        for key, (start, end) in RANGES.items()})


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    result = build()
    if parser.parse_args().check:
        assert result == json.loads(OUT.read_bytes())
    else:
        OUT.write_text(json.dumps(result, ensure_ascii=False, indent=2)+'\n', encoding='utf8')
