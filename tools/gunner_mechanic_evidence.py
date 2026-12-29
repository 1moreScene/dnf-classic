"""在本机对照男机械师学习表、对象工厂、同版服务端和 Ez-8 的原版蓄力换算。"""
from pathlib import Path
import json
import math
import re
import struct
import zipfile
from gunner_common_evidence import Archive, ROOT, decode, registry, sha, load_pe, OriginalGameWindows
from gunner_mechanic_air import split
from gunner_mechanic_resources import CLIENT
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EBX, UC_X86_REG_FPCW, UC_X86_REG_EIP

OUTPUT = ROOT / 'docs/pvf-script/evidence/gunner-mechanic.json'
SERVER = Path.home() / 'Downloads/源码/Citris60-Server-src-20261206.zip'
RANGES = {
    '设置动作': (0x7113B7,0x7114E0), '设置与出手': (0x722D1B,0x7232AF),
    '被击召唤': (0x70979E,0x70996C), '蓄力收包': (0x708C36,0x708C8A),
    '伪装接收': (0x708482,0x7085C3), '俯仰角': (0x4A6130,0x4A6196),
    '伪装目标表': (0x7179DA,0x717A2A), '引爆目标表': (0x717F13,0x718158),
    '引爆收包': (0x7085C3,0x708873), '准星': (0x700E80,0x701030),
    '机械改良': (0x728775,0x7288E6), '属性安装': (0x729040,0x729151),
    '改良筛选与叠加': (0x5D4150,0x5D4628), '改良粒子': (0x5B3E4E,0x5B3F1F),
    '倒计时显示': (0x7CADB0,0x7CAF93), '毒蛇炮切换动作': (0x7CAA9E,0x7CAB99),
    '追击者指令': (0x7CC070,0x7CC148), '追击距离': (0x7CDEF6,0x7CDF3C),
    '自爆者': (0x7CB193,0x7CB590), '自爆者跳跃': (0x7CB900,0x7CBBC4),
    '毒蛇炮': (0x7C9E11,0x7CA03A), '毒蛇炮发射': (0x7CA590,0x7CA977),
    '毒蛇炮炮弹': (0x5F3950,0x5F3A68), '机器人表': (0xDD4D28,0xDD4D54),
}


def charge(limit, low, high, elapsed):
    """7CB3F4 至 7CB477 保留 BC7400 与 C5C294，仅替换角色等级和技能数据查询。"""
    m = OriginalGameWindows()
    actor, table = m.manager, m.manager + 0x5000
    m.write(actor, table)
    m.write(actor+0x38F4, elapsed)
    m.write(table+0x1DC, m.stop+0x100)
    m.cpu.mem_write(m.stop+0x100,bytes.fromhex('b83c000000c3'))
    log = []

    def read(cpu, pc, size, data):
        """原调用栈读取列号，结果只能从指定输入查得。"""
        index = m.read(cpu.reg_read(UC_X86_REG_ESP)+4)
        log.append(index)
        cpu.reg_write(UC_X86_REG_EAX, {0:limit,4:low,5:high}[index])

    for pc, count in [(0x562570,8),(0x562690,32)]:
        m.cpu.mem_write(pc,bytes([194,count,0]))
        m.cpu.hook_add(UC_HOOK_CODE,read,begin=pc,end=pc)
    for register,value in [(UC_X86_REG_ESP,m.stack-128),(UC_X86_REG_EBP,m.stack),(UC_X86_REG_ESI,actor)]:
        m.cpu.reg_write(register,value)
    m.cpu.emu_start(0x7CB3F4,0x7CB477,count=1000)
    assert log == [0,4,5]
    return m.cpu.reg_read(UC_X86_REG_EAX)


def muzzle():
    """4A6130 → 7CA5BF…7CA754。安装脚底坐标查询和原三角表，保留俯仰钳制、炮口偏移和整数截断。"""
    m=OriginalGameWindows()
    a,b,table,sin,cos=[m.manager+i for i in (0,0x4000,0x5000,0x6000,0x6800)]
    m.write(a,table,410,288,0)
    m.write(b,table)
    m.write(a+0x2430,b)
    m.write(table+0xd8,0x4A6130)
    for i,slot in enumerate([0x98,0x9c,0xa0,0xcc]):
        pc=m.stop+0x100+16*i
        m.write(table+slot,pc)
        m.cpu.mem_write(pc,bytes([0x8b,0x41,4+i*4,0xc3]))
    m.write(0x1291afc,sin,cos)
    for addr,calculate in [(sin,math.sin),(cos,math.cos)]:
        m.cpu.mem_write(addr,struct.pack('<360f',*(calculate(math.radians(n)) for n in range(360))))
    rows=[]
    for right in [0,1]:
        m.write(a+16,right)
        for dx,z in [(100,0),(100,99),(100,100),(80,130),(0,241)]:
            m.write(b+4,410+dx,288,z)
            for reg,v in [(UC_X86_REG_FPCW,0x37f),(UC_X86_REG_ESP,m.stack-128),(UC_X86_REG_EBP,m.stack),(UC_X86_REG_ESI,a),(UC_X86_REG_ECX,a),(UC_X86_REG_EBX,0)]:
                m.cpu.reg_write(reg,v)
            m.cpu.emu_start(0x7ca5af,0x7ca62a,count=1000)
            m.cpu.emu_start(0x7ca643,0x7ca754,count=1000)
            assert m.cpu.reg_read(UC_X86_REG_EIP)==0x7ca754
            angle=struct.unpack('<f',m.cpu.mem_read(a+0x3038,4))[0]
            rows.append([right,dx,z,int(angle),m.read(m.stack-32),m.read(m.stack-20),m.cpu.reg_read(UC_X86_REG_EAX)])
    return rows


def scope(source, installed):
    """保留职业列、觉醒列、适用职业、偷学和前置，排除其他职业的觉醒。"""
    path='skill/gunnerskill.lst'
    names=dict(t.split('>',1) for t in (ROOT/'dnf-client/Strings/skill.txt').read_bytes().decode('gbk').splitlines() if '>' in t)
    assert source.read(path)==installed.read(path)
    rows=[]
    for entry in registry(source,path):
        raw=source.read(entry['path'])
        script=' '.join(decode(raw)[1].split())
        def numbers(tag):
            """只解析本行标签，遇到新的标签即停止。"""
            return [int(x) for x in script.partition('['+tag+']')[2].partition('[')[0].split()]
        normal=numbers('growtype maximum level')
        advanced=numbers('second growtype maximum level')
        if not ((normal and normal[3]) or (advanced and any(advanced[6:8]))):
            continue
        assert raw==installed.read(entry['path'])
        key=re.search(r'\[name\] <12::([^>]+)>',script)[1]
        rows.append(dict(id=entry['id'],name=names[key],path=entry['path'],sha256=sha(raw),
            normal=normal,advanced=advanced,fitness=numbers('skill fitness growtype'),
            second=numbers('skill fitness second growtype'),steal=numbers('steel learning skill'),
            requires=numbers('pre required skill')))
    return sorted(rows,key=lambda r:r['id'])


def evidence():
    """记录从本地原脚本和特定地址读取的值，不向游戏提供运行时常量。"""
    source=Archive.open(CLIENT/'Script.pvf')
    installed=Archive.open(ROOT/'dnf-client/Script.pvf')
    skills=scope(source,installed)
    raw,_,_,off=load_pe(ROOT/'raw-exe/DNF.exe')
    files={}
    with zipfile.ZipFile(SERVER) as z:
        for path in z.namelist():
            if path.endswith(('/CharacterGrowthAndSkills.cs','/PeerRelayServer.cs','/SkillHandlers.cs','/CharacterStore.Skills.cs')):
                data=z.read(path)
                files[path]=sha(data)
                if path.endswith('/CharacterGrowthAndSkills.cs'):
                    assert b'character.GrowType * 2 + character.AwakeningType - 1' in data
                if path.endswith('/PeerRelayServer.cs'):
                    assert b'destination.Output.Enqueue(forwarded)' in data
    assert len(files)==4
    ranges={label:[hex(start),hex(end),sha(raw[off(start):off(end)])] for label,(start,end) in RANGES.items()}
    ez=source.read(next(s['path'] for s in skills if s['id']==28))
    delays=[]
    for mode in ['dungeon','pvp']:
        for level in [1,3]:
            static,row=split(ez,mode,level)
            for t in [0,static[0]//2,static[0]]:
                delays.append([mode,level,t,row[2]+charge(static[0],row[4],row[5],t)])
    return dict(exe=sha(raw),pvf=sha(source.data),server=files,skills=skills,ranges=ranges,
                robots=list(struct.unpack_from('<11I',raw,off(0xDD4D28))),lifetimes=delays,muzzles=muzzle())


if __name__=='__main__':
    result=evidence()
    OUTPUT.write_text(json.dumps(result,ensure_ascii=False,indent=2)+'\n')
    print(len(result['skills']),result['robots'],result['lifetimes'])
