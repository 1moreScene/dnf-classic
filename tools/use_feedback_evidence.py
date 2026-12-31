"""复核本地 Citris-60 施放失败、物品冷却和频道入口，不执行来源程序。"""
import hashlib
import json
import os
from pathlib import Path
from version_manifest import load_sources
from exe_disasm import ROOT, load_pe
from npk_img_probe import EXE_HASH

# 所有终点为开区间。职业字符串另从映像读取，不依赖音频文件名。
RANGES = {
    "skill": (0x4EE9E0, 0x4EF195), "requirements": (0x5636D0, 0x563860),
    "resolve": (0xB081A0, 0xB081EE), "first_slot": (0x486370, 0x486422),
    "name": (0x483830, 0x48388A), "delete": (0x487D50, 0x487FB0),
    "receive_skill": (0x945B70, 0x945CE0), "random": (0xBD3C60, 0xBD3CAE),
    "constants": (0xCFDA20, 0xCFDA60), "chat": (0xA5BD20, 0xA5BD90),
    "failure": (0x4DB130, 0x4DB16D), "update": (0x4EE742, 0x4EE758),
    "offset": (0x4E2470, 0x4E24E4), "triangle": (0x4A2510, 0x4A2566),
    "linear": (0xBC7400, 0xBC742A), "set": (0x4A6A60, 0x4A6A79),
    "draw": (0x4A71F0, 0x4A7236), "reset_actor": (0x4F1E93, 0x4F1EB2),
    "voices": (0x7A7F30, 0x7A7FA2), "wizard": (0x7AA6F0, 0x7AA786),
    "wizard_gate": (0x72C270, 0x72C28E), "object_voice": (0x4A5F60, 0x4A5FBB),
    "swordman": (0x784426, 0x784462), "fighter": (0x6DD119, 0x6DD155),
    "gunner": (0x707FC6, 0x708016), "mage": (0x735E9E, 0x735EDA),
    "priest": (0x75D9AB, 0x75D9E7), "stk": (0x8D892A, 0x8D89FD),
    "instance": (0x480514, 0x4807F1), "dispatch": (0x48A720, 0x48A78A),
    "item": (0x48A400, 0x48A589), "equip": (0x488BBE, 0x488CB0),
    "item_use": (0x47F722, 0x47F7E8), "start": (0x483F30, 0x483F6C),
    "duration_end": (0x47E550, 0x47E60A), "write": (0x47FC20, 0x47FDDC),
    "defaults": (0x8E62D9, 0x8E6358), "maintenance": (0x8E6E46, 0x8E6E4F),
    "notification185": (0x43871C, 0x438720), "restore": (0x437093, 0x437127),
    "fast_equip": (0x77D3C0, 0x77D442), "equip_start": (0x487849, 0x48798B),
    "equip_write": (0x4F7AB0, 0x4F7AE0), "use_notification": (0x4E9CE0, 0x4E9DE0),
    "skill_cooling": (0x561440, 0x561480), "skill_write": (0x563460, 0x5636D0),
    "skill_lock": (0x561F10, 0x561F90), "skill_timer": (0x5613A0, 0x561440),
    "mode": (0x443F80, 0x443FF5), "town": (0x4440CC, 0x444231),
    "select": (0x44432F, 0x444397), "modes": (0x4446E8, 0x444714),
    "reset_player": (0x77CFE0, 0x77CFF9), "reset_local": (0x4EC6B0, 0x4EC7D5),
    "death": (0x42B5CD, 0x42B5DC), "reset_skills": (0x4E31A0, 0x4E3229),
    "reset_skill": (0x4F33F0, 0x4F3469), "initial_skill": (0x4E0950, 0x4E0B6F),
    "random_data": (0xEEB4D8, 0xEEB4E0), "reset": (0x484CF0, 0x484E49),
    "remaining": (0x48BEC0, 0x48BEFB), "mask": (0x483A20, 0x483AEC),
    "item_icon": (0x483CFB, 0x483D29), "skill_icon": (0x561B97, 0x561DCB),
}


def evidence():
    """读取原地址、校验虚表字段及字符串，输出可重复比对的字节摘要。"""
    raw, _, _, off = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert hashlib.sha256(raw).hexdigest() == EXE_HASH
    assert int.from_bytes(raw[off(0x43871C):off(0x438720)], 'little') == 0x437093
    # 原版证据绑定来源 PVF。项目的运行时包另由真实回放验证。
    configured = os.environ.get("CITRIS_TEST_PVF")
    original = Path(configured) if configured else load_sources()["client"] / "Script.pvf"
    with original.open("rb") as pvf:
        result = dict(exe=EXE_HASH, pvf=hashlib.file_digest(pvf, 'sha256').hexdigest())
    result['ranges'] = {k: [hex(a), hex(b), hashlib.sha256(raw[off(a):off(b)]).hexdigest()]
                        for k, (a, b) in RANGES.items()}
    result['vtables'] = {}
    for v in (0xDF1844, 0xDF1044, 0xDF2044, 0xDF2844, 0xDF304C, 0xDF389C, 0xD20D0C, 0xD29DFC):
        fields = (0x118, 0x35C, 0x5C8, 0x688, 0x68C, 0x6B4, 0x750, 0x754) if v >= 0xDF0000 else (0x70, 0x74, 0x84, 0x98, 0x9C, 0xA0, 0xA4, 0xC0)
        result['vtables'][hex(v)] = {hex(t): hex(int.from_bytes(raw[off(v+t):off(v+t)+4], 'little')) for t in fields}
    result['strings'] = {}
    for a in (0xD20BFC, 0xDEB334, 0xDCFFD4, 0xDD5DA4, 0xDD5D8C, 0xDD5D70, 0xDDD2A4, 0xDE4C2C, 0xDE4C14,
              0xE95338, 0xE95314, 0xE952F0, 0xE952C0):
        result['strings'][hex(a)] = raw[off(a):off(a)+64].decode('utf-16le', 'replace').split(chr(0))[0]
    return result


if __name__ == '__main__':
    dest = ROOT / 'docs/resources/evidence/use-feedback-exe.json'
    dest.write_text(json.dumps(evidence(), indent=2) + chr(10), encoding='utf8', newline=chr(10))
