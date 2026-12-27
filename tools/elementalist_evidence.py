"""从本地 Citris-60 技能清单和原代码获取元素师转职与觉醒的证据。"""
import json
import re
import struct
from unittest.mock import patch
from mage_evidence import (ROOT, EXE_HASH, Archive, decode, load_pe, registry, sha, weapon_tables,
                            OriginalGameWindows, UC_X86_REG_ESI, UC_X86_REG_ESP)
from unicorn.x86_const import UC_X86_REG_EDI, UC_X86_REG_EBP
import reference_mage_exe as mage
from reference_skill_exe import OriginalSkills

OUT = ROOT / 'docs/pvf-script/evidence/elementalist-exe.json'
RANGES = {
    'commands': (0x72CFC0, 0x72D74A), 'entry': (0x7407DD, 0x740CB5),
    'charge': (0x74E29E, 0x74E59A), 'release': (0x73ABBA, 0x73AE36),
    'move': (0x73EAB6, 0x73EB67), 'move_rates': (0x72FF10, 0x7300F3),
    'move_hit': (0x72CC68, 0x72CCDF), 'cast_exit': (0x7433EF, 0x7434FC),
    'charge_exit': (0x743741, 0x743781), 'cooldown': (0x74473F, 0x7447E7),
    'flame': (0x74F524, 0x74F719), 'passive': (0x75398F, 0x753A5D),
    'mastery': (0x754028, 0x7540ED), 'mp': (0x754200, 0x7543AC),
    'damage': (0x72D990, 0x72DB30), 'spell_dispatch': (0x74E59A, 0x751100),
}


def charge_limits(pvf, skills):
    """执行 74E3FC 的两个附加对象检查，保留每段独立取整和下限选择。"""
    m = OriginalGameWindows()
    cpu = m.cpu
    table, actor, buff, memory = (m.manager + n for n in (0, 0x1000, 0x6000, 0x7000))
    m.write(actor, table)
    m.write(buff, table)
    m.write(memory, table)
    for offset, stub, code in ((0x670, 0x100, 'b801000000c20400'),
                               (0x6A0, 0x200, '8b442404c20400'), (0x68, 0x300, 'b801000000c3')):
        m.write(table + offset, m.stop + stub)
        cpu.mem_write(m.stop + stub, bytes.fromhex(code))
    for address, code in ((0x402180, '8b01c3'), (0x404540, '8b4424048b108911c20400'),
                          (0x404590, '8b4424048b108911c20400'), (0x402320, '8b4424048b1089118bc1c20400'),
                          (0x4020F0, 'c3')):
        cpu.mem_write(address, bytes.fromhex(code))
    # ECX 是上一查询返回的技能编号。栈上的列序和两张只读等级表均由模拟调用方提供。
    cpu.mem_write(0x562690, b'\x8b\x04\x8d'+struct.pack('<I', m.stop+0x400)+b'\xc2\x20\x00')
    result = []
    show = list(registry(pvf, registry(pvf, 'skill/skilllist.lst')[3]['path']))
    show = next(e['path'] for e in show if e['id'] == 2)
    for a in (0, 1, 10):
        for b in (0, 1, 10):
            m.write(actor + 0x339C, buff if a else 0)
            m.write(actor + 0x38E8, memory if b else 0)
            m.write(m.stop+0x400+2*4, mage.level_columns(pvf, show, a)[3] if a else 0)
            m.write(m.stop+0x400+19*4, mage.level_columns(pvf, skills['19']['path'], b)[1] if b else 0)
            for base in (1, 500, 800, 1000, 1500):
                m.write(actor+0x3930, base)
                m.write(m.stack-0x138, 0)
                for reg, val in ((UC_X86_REG_ESI, actor), (UC_X86_REG_EBP, m.stack-0x100),
                                 (UC_X86_REG_ESP, m.stack-0x1000)):
                    cpu.reg_write(reg, val)
                cpu.emu_start(0x74E3FC, 0x74E59A, count=700)
                assert cpu.reg_read(UC_X86_REG_ESP) == m.stack-0x1000
                result.append([a, b, base, m.read(actor+0x3930)])
    return result


def mobile_hits():
    """执行 72CC68 中原有的状态筛选、乘法及整数除法，仅替换外部字段和等级查询。"""
    m = OriginalGameWindows()
    cpu = m.cpu
    table, actor, percent = m.manager, m.manager + 0x1000, m.manager + 0x6000
    m.write(actor, table)
    for offset, stub in [(0x670, 0x100), (0x6A0, 0x200)]:
        m.write(table + offset, m.stop + stub)
        cpu.mem_write(m.stop + stub, bytes.fromhex('b801000000c20400'))
    cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
    cpu.mem_write(0x562690, b'\xa1' + struct.pack('<I', m.stop + 0x400) + b'\xc2\x20\x00')
    rows = []
    for state in (0, 10, 11, 4):
        m.write(actor + 0x1E20, state)
        for charge in (-1, 26):
            m.write(actor + 0x3920, charge)
            for value in (600, 561):
                m.write(m.stop + 0x400, value)
                for base in (100, 79, 0):
                    m.write(percent, base)
                    cpu.reg_write(UC_X86_REG_ESI, actor)
                    cpu.reg_write(UC_X86_REG_EDI, percent)
                    cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x1000)
                    cpu.emu_start(0x72CC68, 0x72CCDF, count=300)
                    rows.append([state, charge, value, base, m.read(percent)])
    return rows


def weapon_rows(pvf, skills, active):
    """执行公共 MP 和冷却入口。技能表、指令优惠和武器来自归档，所有者倍率作为独立边界传入。"""
    m = OriginalSkills()
    rows = []
    rates = list(map(float, weapon_tables(pvf)['weapon skill info'][0].split()))
    chain = dict(job=3, mode=0, slots=[dict(equipment=[], appendage=[]) for _ in range(23)], ai=None)
    for skill in active:
        entry = skills[str(skill)]
        text = ' '.join(decode(pvf.read(entry['path']))[1].split())
        advantage = re.search(r'\[skill command advantage\] (\d+) (\d+)', text)
        data = dict(weapon_effect_type='Magical' if entry['weapon_effect_type'] else 'None',
                    command_cool_time_reduction=int(advantage[1]) if advantage else 0,
                    command_mp_reduction=int(advantage[2]) if advantage else 0,
                    consume_mp=[int(re.search(r'\[consume MP\] (\d+)', text)[1])],
                    cool_time=[int(re.search(r'\[cool time\] (\d+)', text)[1])],
                    static_data=[], level_info=[], consume_items=[])
        for kind in range(5):
            for command in (False, True):
                owner = dict(skill_mp_multiplier=1 if skill == 74 else 0.8, chain=chain,
                             cool_time_multiplier=1, weapon_multipliers=rates[kind * 4:kind * 4 + 4])
                values = m.skill_case(dict(index=skill, level=1, data=data, command_advantage=command,
                                           owner=owner, reads=[], now_ms=0, duration_ms=0, clocks=[],
                                           consume_maximum=2))
                rows.append([skill, kind, int(command), values['mp'], values['cool_time']])
    return rows


def build():
    """按成长类型一及其觉醒列筛选，不从 Rust 的已接技能号反推范围。"""
    raw, _, _, off = load_pe(ROOT/'raw-exe/DNF.exe')
    assert sha(raw) == EXE_HASH
    root = ROOT/'dnf-client'
    pvf = Archive.open(root/'Script.pvf')
    names = dict(s.split('>', 1) for s in (root/'Strings/skill.txt').read_bytes().decode('gbk').splitlines() if '>' in s)
    skills = {}
    active = {}
    for e in registry(pvf, registry(pvf, 'skill/skilllist.lst')[3]['path']):
        if e['id'] >= 169 or not e['path'].startswith('skill/mage/'):
            continue
        data = pvf.read(e['path'])
        text = ' '.join(decode(data)[1].split())
        first = re.search(r'\[growtype maximum level\] ([\d -]*)', text)
        second = re.search(r'\[second growtype maximum level\] ([\d -]*)', text)
        if not first or int(first[1].split()[0]):
            continue
        normal = int(first[1].split()[1])
        awakened = int(second[1].split()[2]) if second else 0
        if max(normal, awakened) <= 0:
            continue
        name = names[re.search(r'\[name\] <12::([^>]+)>', text)[1]]
        effect = re.search(r'\[weapon effect type\] .\[(\w+)\].', text)
        skills[str(e['id'])] = dict(name=name, normal=normal, awakened=awakened, path=e['path'],
                                     sha256=sha(data), weapon_effect_type=effect[1] if effect else None)
        if re.search(r'\[type\] .\[active\].', text):
            active[e['id']] = e['path'].split('/')[-1][:-4]
    with patch.dict(mage.SPELLS, active, clear=True):
        rows = [r for r in mage.casting_arguments() if r['state'] == 0]
    return dict(exe_sha256=EXE_HASH, pvf_sha256=sha(pvf.data), version=pvf.version, skills=skills,
                ranges={k: [hex(a), hex(z), sha(raw[off(a):off(z)])] for k, (a, z) in RANGES.items()},
                order=list(struct.unpack_from('<26i', raw, off(0xFE8428))), weapons=weapon_tables(pvf),
                casts=rows, charge_limits=charge_limits(pvf, skills), mobile_hits=mobile_hits(), costs=weapon_rows(pvf, skills, active))


if __name__ == '__main__':
    OUT.write_text(json.dumps(build(), ensure_ascii=False, indent=2)+'\n', encoding='utf8')
