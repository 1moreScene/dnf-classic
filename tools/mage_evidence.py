"""从固定版本 CNMage、技能清单和独立 CPU 执行生成通用技能证据。"""
import json
import re
import struct
import hashlib
from equipment_effect_evidence import Archive, EXE_HASH, ROOT, decode, load_pe, registry
from reference_game_windows_exe import OriginalGameWindows
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ESI, UC_X86_REG_ESP

OUT = ROOT / 'docs/pvf-script/evidence/mage-exe.json'
RANGES = {
    'availability': (0x72CFC0, 0x72D74A), 'use': (0x72CA70, 0x72CAEA),
    'buff': (0x737410, 0x737DD5), 'voice': (0x7535E0, 0x753668),
    'cast': (0x7406FA, 0x740F22), 'charge': (0x74E29E, 0x74E52A),
    'charge_update': (0x73ABBA, 0x73AE36), 'cool': (0x72BCA0, 0x72BF36),
    'element': (0x72BAF0, 0x72BC91), 'draw': (0x72D7C0, 0x72D91A),
    'shield_hit': (0x72C8A0, 0x72CA65), 'shield_percent': (0x72CC42, 0x72CC67),
    'shield_input': (0x73ED95, 0x73EE48), 'shield_visual': (0x5D5220, 0x5D5550),
    'particles': (0x5B4151, 0x5B4225), 'book_visual': (0x5B3F40, 0x5B400B),
    'book_draw': (0x5B1FC2, 0x5B2094), 'powder_weapon': (0x72C2B0, 0x72C345),
    'thrust': (0x744B7F, 0x744E20), 'upper_swing': (0x74740C, 0x7475D1),
    'book': (0x751FF8, 0x7521FD), 'dispel': (0x750877, 0x750C59),
    'targets': (0x4EA230, 0x4EA4EB), 'receive': (0x7397B0, 0x739BF0),
    'skill_use_receive': (0x945BA6, 0x945CE0), 'effect_receive': (0x945CFC, 0x945DA4),
    'state_receive': (0x942C54, 0x942E00), 'peer': (0x5C37C0, 0x5C3820),
    'attach': (0x578F40, 0x5790C6), 'expire': (0x578EA0, 0x578F38),
    'summon': (0x741270, 0x741780), 'summon_cast': (0x751CAD, 0x751F80),
}


def shield_rows(mastery=None):
    """隔离执行 72C927 到 72CA0E。伤害为已算出的输入，MP 查询和技能 60 等级由桩返回，保留原舍入和余额分支。"""
    m = OriginalGameWindows()
    cpu = m.cpu
    actor, table = m.manager+0x1000, m.manager
    m.write(actor, table)
    m.write(table+0x670, m.stop+0x100)
    if mastery is None:
        cpu.mem_write(m.stop+0x100, bytes.fromhex('31c0c20400'))
    else:
        # 72C967、72C977 提供已学等级及技能指针，读取 S0 后继续执行原有乘法和带符号除法。
        m.write(table+0x6a0, m.stop+0x100)
        cpu.mem_write(m.stop+0x100, bytes.fromhex('b801000000c20400'))
        cpu.mem_write(0x562570, bytes.fromhex('b8') + struct.pack('<i', mastery) + bytes.fromhex('c20800'))
    m.write(table+0x41c, m.stop+0x200)
    cpu.mem_write(m.stop+0x200,b'\xa1'+struct.pack('<I',m.stop+0x400)+b'\xc3')
    # 原 449F70 读取 0.5 的常量，替换外部存储读函数，保留两个浮点转换调用和原分支。
    m.write(0x108D90C, 1)
    cpu.mem_write(0x438B60, bytes.fromhex('d905') + struct.pack('<I',m.stop+0x300) + bytes.fromhex('c3'))
    cpu.mem_write(m.stop+0x300,struct.pack('<f',0.5))
    rows=[]
    for level, percent, cost in [(1,20,250),(4,30,167),(10,50,100)]:
        m.write(actor+0x3444, percent)
        cpu.mem_write(actor+0x3448,struct.pack('<f',cost*0.01))
        for damage in (1,5,51,100,257):
            for mp in (0,1,7,50,400):
                m.write(m.stop+0x400, mp)
                for reg,value in [(UC_X86_REG_EAX,damage),(UC_X86_REG_ESI,actor),
                                  (UC_X86_REG_EBP,m.stack-0x80),(UC_X86_REG_ESP,m.stack-0x1000)]:
                    cpu.reg_write(reg,value)
                cpu.emu_start(0x72C927,0x72CA0E,count=3000)
                rows.append(dict(level=level, damage=damage, mp=mp,
                                 spent=cpu.reg_read(UC_X86_REG_EBX),remaining=m.read(actor+0x344C)))
    return rows


def sha(data):
    """原文件及指令区间的完整性校验。"""
    return hashlib.sha256(data).hexdigest()


def weapon_tables(pvf):
    """保留 CHR 表内的第六行空槽，职业可装备的五类武器取前五行。"""
    raw = pvf.read('character/mage/mage.chr')
    text = ' '.join(decode(raw)[1].split())
    tables = {'sha256': sha(raw)}
    for name in ('weapon wav', 'weapon skill info', 'weapon hit info'):
        tables[name] = re.findall(r'\['+name+r'\] (.*?)\[/'+name+r'\]', text)
        tables[name] = [s.strip() for s in tables[name]]
    tables['equipment'] = {}
    for entry in registry(pvf,'equipment/equipment.lst'):
        if entry['id'] not in (33023,33324,33622,33925,34236):
            continue
        item = pvf.read(entry['path'])
        tables['equipment'][str(entry['id'])] = dict(path=entry['path'],sha256=sha(item))
    return tables


def build():
    """只取职业 3 且未转职时可学习的本职业行。六职业公共技能有自己的回归。"""
    raw,_,_,off=load_pe(ROOT/'raw-exe/DNF.exe')
    assert sha(raw)==EXE_HASH
    path=ROOT/'dnf-client/Script.pvf'
    pvf=Archive.open(path)
    names=dict(s.split('>',1) for s in (path.parent/'Strings/skill.txt').read_bytes().decode('gbk').splitlines() if '>' in s)
    skills={}
    for entry in registry(pvf,registry(pvf,'skill/skilllist.lst')[3]['path']):
        if entry['id']>=169 or not entry['path'].startswith('skill/mage/'):
            continue
        data=pvf.read(entry['path'])
        text=' '.join(decode(data)[1].split())
        limits=re.search(r'\[growtype maximum level\] ([\d -]*)',text)
        if limits and (limit:=int(limits[1].split()[0]))>0:
            name=names[re.search(r'\[name\] <12::([^>]+)>',text)[1]]
            effect=re.search(r'\[weapon effect type\] `\[(\w+)\]`',text)
            skills[str(entry['id'])]=dict(name=name,limit=limit,path=entry['path'],sha256=sha(data),
                                          weapon_effect_type=effect[1] if effect else None)
    return dict(exe_sha256=EXE_HASH,pvf_sha256=sha(pvf.data),version=pvf.version,skills=skills,weapons=weapon_tables(pvf),
                ranges={k:[hex(a),hex(z),sha(raw[off(a):off(z)])] for k,(a,z) in RANGES.items()},
                elements=list(struct.unpack_from('<111i',raw,off(0xDDBDB8))),
                mark_offsets=list(struct.unpack_from('<8i4B',raw,off(0xDDBD20))),
                shield=shield_rows())


if __name__=='__main__':
    OUT.write_text(json.dumps(build(),ensure_ascii=False,indent=2)+'\n',encoding='utf8')
