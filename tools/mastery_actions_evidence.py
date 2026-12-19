"""固定同版本 CNSwordman 入口、动作表、无 PTL 子对象和命中链的证据范围。"""
import argparse
import hashlib
import json
import struct
from equipment_effect_evidence import ROOT, Archive, registry, load_pe, EXE_HASH

OUT = ROOT / 'docs/pvf-script/evidence/mastery-actions-exe.json'
RANGES = {
    'rapid_input': (0x78ecf0, 0x78ef8f), 'rapid': (0x798304, 0x798d2d),
    'rapid_hit': (0x785f13, 0x785f95), 'rapid_exit': (0x7937fa, 0x7938a2),
    'ashen_input': (0x78df17, 0x78e064), 'ashen': (0x795ee0, 0x796170),
    'ashen_height': (0x780d40, 0x780ea8), 'ashen_fall': (0x78aa0a, 0x78ab89),
    'ashen_object': (0x639c50, 0x639e13), 'timer': (0xb2fa40, 0xb2fb15),
    'guard_input': (0x78c26a, 0x78c38d), 'guard': (0x793ef9, 0x79447e),
    'guard_pre': (0x784d5d, 0x785132), 'guard_response': (0x77d030, 0x77d110),
    'guard_recoil': (0x787aad, 0x787ea9), 'guard_wave': (0x5fd450, 0x5fd5c0),
    'dual_hit': (0x78584e, 0x785919), 'dual_create': (0x780fc0, 0x781346),
    'dual_send': (0x4f8e50, 0x4f8eba), 'dual_receive': (0x945cfc, 0x945da6),
    'dual_input': (0x63e080, 0x63e534), 'dual_active': (0x63dee0, 0x63e07a),
    'dual_resolve': (0x63d8d0, 0x63dcab), 'dual_release': (0x786e9a, 0x786ed3),
    'stuck': (0x4faf50, 0x4fb384),
    'input': (0x782170, 0x782840),
    'combo_action': (0x78142c, 0x781520), 'combo_motion': (0x7818d6, 0x781a00),
    'combo_upper_input': (0x78fcb9, 0x78ff64), 'combo_window': (0x77ea80, 0x77eae5),
    'combo_command': (0x4ede2b, 0x4edf1b), 'combo_index_reset': (0x79cff9, 0x79d051),
    'combo_normal': (0x79d6e5, 0x79d708), 'combo_init': (0x77cff9, 0x77d010),
    'combo_layers': (0x79d2ba, 0x79d6e6), 'armor': (0x787a44, 0x787b30),
    'exit': (0x792d20, 0x7931d0), 'common': (0x79c78a, 0x79c7f0),
    'upper_input': (0x78fe38, 0x78ff63), 'upper_cancel': (0x79d01c, 0x79d039),
    'upper': (0x79addc, 0x79afbc), 'upper_fx': (0x790063, 0x7900eb),
    'triple_draw_input': (0x78c5fe, 0x78c982), 'triple_draw': (0x794f4f, 0x795a65),
    'draw_layers': (0x7883fc, 0x78860b), 'draw_input': (0x78c7c9, 0x78c982),
    'draw_enter': (0x795428, 0x795a65), 'draw_enabled': (0x782751, 0x782765),
    'back_step_cutter': (0x79022c,0x7902f0),
    'jump_dash_input': (0x78e064, 0x78e225), 'jump': (0x79c7f0, 0x79cff9),
    'dash': (0x79aa8c, 0x79addc), 'dash_bonus': (0x5eccb0, 0x5ecd1e),
    'crash_input': (0x78f9ca, 0x78fcb9), 'crash': (0x799ecd, 0x79a607),
    'interpolate': (0x43f720, 0x43f749), 'crash_dash_jump_fx': (0x78b202, 0x78b6f4),
    'crash_object': (0x63d6b0, 0x63d850),
    'blunt_hit': (0x7855bf, 0x78563c), 'blunt_condition': (0x77d4a0, 0x77d503),
    'blunt_phase': (0x4ca6bb, 0x4ca779), 'blunt_poll': (0x781c40, 0x781d62),
    'blunt_object': (0x602fe2, 0x60337c), 'blunt_damage': (0x5ec9d0, 0x5eca60),
    'exclude': (0x4fec00, 0x4fec84), 'relative': (0x4fa8f0, 0x4faa3e),
    'create': (0x4fa3a0, 0x4fa60c), 'receive': (0x944cee, 0x94500b),
    'hit': (0x944433, 0x944800), 'remove': (0x9459a1, 0x945a40),
}


def build():
    """从映像地址映射取表和半开指令区间，从归档清单取技能及对象正文。"""
    exe, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert hashlib.sha256(exe).hexdigest() == EXE_HASH
    path = ROOT / 'dnf-client/Script.pvf'
    pvf = Archive.open(path)

    def ints(address, count=1):
        """表项按有符号整数读取以保留空槽。"""
        return list(struct.unpack_from(f'<{count}i', exe, offset(address)))

    def scripts(lst, ids):
        """核对注册号均能解析并记录对应原文摘要。"""
        rows = {str(r['id']): [r['path'], hashlib.sha256(pvf.read(r['path'])).hexdigest()]
                for r in registry(pvf, lst) if r['id'] in ids}
        assert len(rows) == len(ids)
        return rows

    return dict(exe_sha256=EXE_HASH, version=pvf.version,
                pvf_sha256=hashlib.sha256(path.read_bytes()).hexdigest(),
                ranges={k: [hex(v), hex(z), hashlib.sha256(exe[offset(v):offset(z)]).hexdigest()]
                        for k, (v, z) in RANGES.items()},
                virtual={hex(i): hex(ints(0xdf1844+i)[0])
                         for i in [0x2a0, 0x2cc, 0x644, 0x670, 0x698, 0x69c, 0x6a0, 0x78c]},
                states={str(i): hex(ints(0x79fb64 + 4*(i-8))[0]) for i in [8, 19, 22, 23, 25, 29, 30, 37, 39]},
                combo={hex(a): ints(a, 24) for a in [0xde9fc8, 0xdea028, 0xdea088]},
                lengths=ints(0xdea0e8, 6),
                swordman_sd=hashlib.sha256(pvf.read('data/skill/swordman.sd')).hexdigest(),
                skills=scripts(registry(pvf, 'skill/skilllist.lst')[0]['path'],
                               [1, 4, 8, 9, 11, 12, 13, 14, 15, 16, 17, 27, 46, 49, 67, 68, 72]),
                objects=scripts('passiveobject/passiveobject.lst', [20016, 20020, 20029, 20030, 20039, 20059]))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    data = build()
    if parser.parse_args().check:
        assert json.loads(OUT.read_bytes()) == data
    else:
        OUT.write_text(json.dumps(data, ensure_ascii=False, indent=1) + '\n', encoding='utf8')
