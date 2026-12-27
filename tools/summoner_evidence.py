"""Citris-60 原表、施法入口及召唤阵的独立证据。仅访问固定 EXE 和本地脚本。"""
import json
import re
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_EIP)
from mage_evidence import ROOT, EXE_HASH, Archive, decode, load_pe, registry, sha, weapon_tables
from reference_game_windows_exe import OriginalGameWindows
from reference_skill_exe import OriginalSkills

OUT = ROOT/'docs/pvf-script/evidence/summoner.json'
RANGES = [(0x4C1C73,0x4C1C87),(0x4C5DB0,0x4C5E22),(0x4BE060,0x4BE11C),
          (0x577F10,0x577F70),(0x578320,0x578438),(0x5D8A30,0x5D8CB0),
          (0x5E4A00,0x5E4B90),(0x5E5770,0x5E58D0),(0x5E5EE0,0x5E61C0),
          (0x811330,0x811660),(0x813350,0x813590),(0x83BD40,0x83C2E0),(0x7F4B50,0x7F4D48),
          (0x578170,0x5781F3),(0xDDBD48,0xDDBDB8),(0x72B9B0,0x72BA36),(0x731190,0x7311F8),(0x7313B0,0x73145D),
          (0x733BC0,0x733D26),(0x7350B0,0x735305),(0x738170,0x73895C),(0x74124F,0x7417F6),
          (0x751BF0,0x751FED),(0x753ADB,0x753BB3),(0x756440,0x756587),(0x5D8CB0,0x5D914E),
          (0x749643,0x749788),(0x73D6BE,0x73D76A),(0x732E11,0x732E6F),(0x4FAB70,0x4FAF10),
          (0x6BD638,0x6BE4EA),(0x945597,0x945828),(0x550997,0x550FC0)]


def numbers(text, tag):
    """取原始数值段。空段和未声明段均无列。"""
    m = re.search(r'\['+re.escape(tag)+r'\]\s*([\d -]*)',text)
    return [] if not m else list(map(int,m[1].split()))


def read(pvf,path):
    """保持游戏脚本编码并归一分隔空白。"""
    return ' '.join(decode(pvf.read(path))[1].split())


def catalog(pvf):
    """逐行判断基础和觉醒上限，不以技能名称或路径猜测职业。"""
    text = (ROOT/'dnf-client/Strings/skill.txt').read_bytes().decode('gbk')
    names = dict(line.split('>',1) for line in text.splitlines() if '>' in line)
    job = next(e['path'] for e in registry(pvf,'skill/skilllist.lst') if e['id']==3)
    skills,common={},[]
    for e in registry(pvf,job):
        i,p=e['id'],e['path']
        if not p.startswith('skill/mage/'):
            continue
        t=read(pvf,p)
        g=numbers(t,'growtype maximum level')
        g2=numbers(t,'second growtype maximum level')
        if not ((g and g[2]) or (g2 and g2[4])):
            continue
        if g[0] and i not in (20,25):
            common.append(i)
            continue
        row={'file':p,'sha256':sha(pvf.read(p)),'name':names[re.search(r'\[name\] <12::([^>]+)>',t)[1]],
             'growth':g, 'awakening':g2}
        for tag in ('purchase cost','required level','required level range','pre required skill',
                    'casting time','consume item','consume MP','cool time','skill command advantage'):
            row[tag]=numbers(t,tag)
        row['active']='[type] `[active]`' in t
        row['weapon']=re.findall(r'\[weapon effect type\] `\[(\w+)\]`',t)
        for mode in ('dungeon','pvp'):
            part=re.search(r'\['+mode+r'\](.+?)\[/'+mode+r'\]',t)
            block=part[1] if part else t.split('[pvp]')[0]
            lv=numbers(block,'level info') or numbers(t.split('[pvp]')[0],'level info')
            row[mode]=dict(static=numbers(block,'static data') or numbers(t,'static data'),
                           first=lv[1:1+lv[0]] if lv else [], width=lv[0] if lv else 0)
        skills[i]=row
    return skills,sorted(common)


def commands(skills,ids):
    """运行 74134F…7417A8，保留原列号、上限比较、HP 门、灵魂支配和状态向量写入。"""
    m=OriginalGameWindows()
    cpu=m.cpu
    table,actor,skill,master,arr,mob=(m.manager+n for n in (0,0x1000,0x6000,0x7000,0x8000,0x9000))
    m.write(actor,table)
    stubs={0x6a0:4,0x670:4,0x78c:16,0x244:0,0x240:0,0x40c:12,0x2a0:20}
    for v,n in stubs.items():
        m.write(table+v,m.stop+v)
        cpu.mem_write(m.stop+v,b'\xc2'+struct.pack('<H',n))
    for a,n in [(0x562570,8),(0x562690,32),(0x562520,8),(0x7350b0,16),(0x4db750,0)]:
        cpu.mem_write(a,b'\xc2'+struct.pack('<H',n))
    outputs=[]

    def hook(c,a,size,user):
        """外部技能、场景及 HP 查询提供原表输入和受控边界，分支、向量、乘除仍执行原代码。"""
        if a==0x7417e1:
            c.emu_stop()
            return
        sp=c.reg_read(UC_X86_REG_ESP)
        key=m.read(sp+4)
        v=a-m.stop
        if v==0x6a0:
            value=master if key==75 else skill
        elif v==0x670:
            value=1 if key!=75 else passive
        elif v==0x78c:
            result['used']=key
            value=1
        elif v==0x244:
            value=1000
        elif v==0x240:
            value=hp
        elif v==0x40c:
            result['hp_after']=key
            value=1
        elif v==0x2a0:
            vec=m.read(sp+8)
            start,end=m.read(vec+4),m.read(vec+8)
            result['args']=list(struct.unpack('<8i',c.mem_read(start,end-start)))
            value=1
        elif a==0x562570:
            value=static[key] if key<len(static) else 0
        elif a==0x562690:
            source=skills[75]['dungeon']['first'] if c.reg_read(UC_X86_REG_ECX)==master else lv
            value=source[key]
        elif a==0x562520:
            value=prepare
        elif a==0x7350b0:
            vector=m.read(sp+8)
            if vector:
                m.write(mob+0x1d8,medium)
                m.write(arr,mob)
                m.write(vector+4,arr,arr+(4 if medium else 0),arr+4)
                value=int(bool(medium))
            else:
                value=int(bool(medium)) if m.read(sp+16) else count
        elif a==0x4db750:
            value=0
        else:
            return
        c.reg_write(UC_X86_REG_EAX,value)

    cpu.hook_add(UC_HOOK_CODE,hook)
    for j,i in enumerate(ids):
        static=skills[i]['dungeon']['static']
        lv=skills[i]['dungeon']['first']
        prepare=skills[i]['casting time'][0]
        correct={76:60008,77:60009,78:60006,79:60007,47:60020}.get(i,0)
        cases=[(0,correct,0,1000),(1,correct,0,1000),(0,correct,lv[2],1000)]
        if correct:
            cases.append((0,0,0,1000))
        if i in range(76,80):
            cases.append((0,60009 if correct!=60009 else 60008,0,1000))
        if i==82:
            cases.extend([(0,0,0,200),(0,0,0,201)])
        for passive,medium,count,hp in cases:
            result=dict(skill=i,passive=passive,medium=medium,count=count,hp=hp)
            bp=m.stack-0x100
            cpu.mem_write(m.stack-0x2000,bytes(0x2000))
            for reg,val in [(UC_X86_REG_ESI,actor),(UC_X86_REG_EBP,bp),(UC_X86_REG_ESP,m.stack-0x1000)]:
                cpu.reg_write(reg,val)
            m.write(bp-0x28,0xddbd48+4*j)
            cpu.emu_start(0x74134f,0x7417a8,count=8000)
            assert cpu.reg_read(UC_X86_REG_EIP) in (0x7417e1,0x7417a8)
            outputs.append(result)
    return outputs


def releases(skills,ids):
    '''7384C2 到角色 +2DC。隔离外部查询并传空介质表，直接取原 16 个入栈参数。'''
    m=OriginalGameWindows()
    c=m.cpu
    table,actor,skill,master=(m.manager+n for n in (0,0x1000,0x6000,0x7000))
    m.write(actor,table)
    for v,n in [(0x670,4),(0x6a0,4),(0x98,0),(0x9c,0),(0xcc,0),(0x1d0,0),(0x2dc,64)]:
        m.write(table+v,m.stop+v)
        c.mem_write(m.stop+v,b'\xc2'+struct.pack('<H',n))
    for a,n in [(0x562570,8),(0x562690,32),(0x402180,0),(0x733bc0,12),(0x52b3b0,4)]:
        c.mem_write(a,b'\xc2'+struct.pack('<H',n))
    output=[]
    bp=m.stack-0x100

    def hook(c,a,size,user):
        '''查询静态列、等级列、主体方向和 XY；未知调用保留原执行。'''
        v=a-m.stop
        sp=c.reg_read(UC_X86_REG_ESP)
        key=m.read(sp+4)
        if v==0x2dc:
            args=struct.unpack('<16I',c.mem_read(sp+4,64))
            flags=struct.unpack('<3Bi',c.mem_read(args[13],7))
            effect=c.mem_read(args[8],1)[0]
            output.append(dict(skill=i,mode=mode,passive=passive,index=args[0],level=args[2],
                               target=list(args[3:6]),right=args[6],effect=effect,options=list(flags)))
            c.emu_stop()
            return
        if v in (0x670,0x6a0,0x98,0x9c,0xcc,0x1d0):
            value={0x670:passive,0x6a0:master,0x98:321,0x9c:230,0xcc:right,0x1d0:0}[v]
        elif a==0x562570:
            value=skills[i][mode]['static'][key]
        elif a==0x562690:
            source=75 if c.reg_read(UC_X86_REG_ECX)==master else i
            value=skills[source][mode]['first'][key]
        elif a==0x402180:
            value=i
        elif a==0x733bc0:
            value=bp-0x48
        else:
            return
        c.reg_write(UC_X86_REG_EAX,value)

    c.hook_add(UC_HOOK_CODE,hook)
    for i in ids:
        for mode in ('dungeon','pvp'):
            for passive in (0,1):
                for right in (0,1):
                    c.mem_write(m.stack-0x2000,bytes(0x2000))
                    m.write(bp+12,1)
                    for reg,val in [(UC_X86_REG_ESI,actor),(UC_X86_REG_EDI,skill),(UC_X86_REG_EBP,bp),(UC_X86_REG_ESP,m.stack-0x1000)]:
                        c.reg_write(reg,val)
                    c.emu_start(0x7384c2,0x738800,count=600)
                    assert c.reg_read(UC_X86_REG_EIP)==m.stop+0x2dc
                    assert output[-1]['right']==right
    return output


def overlap():
    '''5D9010 把候选首次变更和已有首项作真实 x87 比较。在 5781B5 返回非零会跳过移除。'''
    m=OriginalGameWindows()
    c=m.cpu
    candidate,old,vector=m.manager+0x1000,m.manager+0x2000,m.manager+0x3000
    m.write(old+0x74,vector,vector+24)
    # 438B60 根据传入对象返回已安装的单精度值。保留调用方 FCOMP、FNSTSW、JP 全部分支。
    c.mem_write(0x438B60,b'\xd9\x01\xc3')
    rows=[]
    for current in (1.,2.,3.):
        for new in (1.,2.,3.):
            c.mem_write(vector+16,struct.pack('<f',current))
            c.mem_write(candidate+12,struct.pack('<f',new))
            m.write(m.stack,m.stop,old,0)
            c.reg_write(UC_X86_REG_ESP,m.stack)
            c.reg_write(UC_X86_REG_ECX,candidate)
            c.emu_start(0x5d9010,m.stop,count=100)
            assert c.reg_read(UC_X86_REG_EIP)==m.stop
            rows.append([int(current),int(new),c.reg_read(UC_X86_REG_EAX)&255])
    return rows


def damage_deal(pvf,skills):
    """4C5DB0 调用 5E5F30。只替换活动性、RTTI 与来源生命读写，记录 +40C 的三个参数。"""
    m=OriginalGameWindows()
    c=m.cpu
    collection,vector,appendage,owner,table,ptr,stub=[m.manager+v*0x1000 for v in range(1,8)]
    m.write(collection+4,vector,vector+4)
    m.write(vector,appendage)
    m.write(appendage,table)
    m.write(table+0x30,0x5E5F30)
    c.mem_write(stub,b"\xb0\x00\xc3\xb0\x01\xc3")
    m.write(owner,table)
    m.write(table+0x240,stub+16)
    m.write(table+0x40C,stub+32)
    c.mem_write(0xC5BA03,b'\x8b\x44\x24\x04\xc3')
    c.mem_write(stub+16,b'\xb8\xe8\x03\x00\x00\xc3')
    c.mem_write(stub+32,b'\xc2\x0c\x00')
    calls=[]

    def record(cpu,address,size,user):
        """模拟实际来源接到的 +40C，保持接收对象与栈原样。"""
        assert cpu.reg_read(UC_X86_REG_ECX)==owner
        calls.append(list(struct.unpack('<3i',cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP)+4,12))))
    c.hook_add(UC_HOOK_CODE,record,begin=stub+32,end=stub+32)
    levels=numbers(read(pvf,skills[44]['file']),'level info')
    rows=[]
    for level in (1,5,15,20):
        percent=levels[1+(level-1)*levels[0]+11]
        m.write(appendage+0x80,percent)
        for active,attached in [(0,1),(1,0),(1,1)]:
            m.write(table+0x68,stub+3*active)
            m.write(appendage+0x38,owner if attached else 0)
            for damage in [1,19,101,9999]:
                m.write(ptr,damage)
                calls.clear()
                m.call(0x4C5DB0,collection,ptr,0)
                assert c.reg_read(UC_X86_REG_EIP)==m.stop
                rows.append([level,percent,active,attached,damage,m.read(ptr),calls.copy()])
    return rows


def expenses(pvf,skills):
    """五种原 CHR 武器行送入 5631F0、563460；此处无额外装备词条、药剂和增益。"""
    m=OriginalSkills()
    rates=list(map(float,weapon_tables(pvf)['weapon skill info'][0].split()))
    chain=dict(job=3,mode=0,slots=[dict(equipment=[],appendage=[]) for _ in range(23)],ai=None)
    rows=[]
    for skill,row in skills.items():
        if not row['active']:
            continue
        a=row['skill command advantage'] or [0,0]
        data=dict(weapon_effect_type=row['weapon'][0].capitalize() if row['weapon'] else 'None',
                  command_cool_time_reduction=a[0],command_mp_reduction=a[1],
                  consume_mp=row['consume MP'][:1],cool_time=row['cool time'][:1],
                  static_data=[],level_info=[],consume_items=[])
        for kind in range(5):
            for command in (False,True):
                owner=dict(skill_mp_multiplier=1,chain=chain,cool_time_multiplier=1,
                           weapon_multipliers=rates[kind*4:kind*4+4])
                v=m.skill_case(dict(index=skill,level=1,data=data,command_advantage=command,
                                    owner=owner,reads=[],now_ms=0,duration_ms=0,clocks=[],consume_maximum=2))
                rows.append([skill,kind,int(command),v['mp'],v['cool_time']])
    return rows


def equipment(pvf,skills):
    '''从完整 EQU 登记逐段筛选法师技能增量。只保留命中的词条，时装选项和穿戴等级分开。'''
    rows=[]
    tags=('skill levelup','skill data up','avatar select ability')
    linked={tag:{} for tag in tags}
    entries=registry(pvf,'equipment/equipment.lst')
    for e in entries:
        t=read(pvf,e['path'])
        if '[mage]' not in t:
            continue
        for tag in tags:
            for block in re.findall(r'\['+tag+r'\](.+?)\[/'+tag+r'\]',t):
                for m in re.finditer(r'\x60\[mage\]\x60 (\d+) (.+?)(?= \x60\[(?!static|level)\w+\]\x60 \d+ | \x60\[SKILL_LEVEL\]\x60|$)',block,re.I):
                    skill=int(m[1])
                    if skill not in skills:
                        continue
                    linked[tag][skill]=linked[tag].get(skill,0)+1
                    if tag!='avatar select ability':
                        rows.append([e['id'],skill,tag,m[2].strip()])
    samples={}
    for e in entries:
        if e['id'] in (33023,33324,33622,33925,34236,33655):
            p=e['path']
            t=read(pvf,p)
            samples[e['id']]=dict(path=p,sha256=sha(pvf.read(p)),sub=numbers(t,'sub type'),
                                  required=numbers(t,'required skill'),layers=re.findall(r'\[layer variation\] (\d+ \x60[^\x60]+\x60)',t))
    return dict(entries=len(entries),samples=samples,linked=linked,rows=rows)


def build():
    """对固定映像及 PVF 做版本检查，导出学习表与原指令样本。"""
    raw,_,_,off=load_pe(ROOT/'raw-exe/DNF.exe')
    path=ROOT/'dnf-client/Script.pvf'
    assert sha(raw)==EXE_HASH
    pvf=Archive.open(path)
    ids=struct.unpack_from('<15i',raw,off(0xddbd48))
    skills,common=catalog(pvf)
    chr_text=read(pvf,'character/mage/mage.chr').split('[growtype 3]')[1].split('[growtype 4]')[0]
    sd=read(pvf,'data/skill/mage.sd')
    return dict(exe=EXE_HASH,pvf=sha(path.read_bytes()),summons=list(ids),skills=skills,common=common,
                initial=numbers(chr_text,'skill'),awakened=numbers(chr_text,'awakening skill'),
                mage_sd=dict(sha256=sha(pvf.read('data/skill/mage.sd')),keys=re.findall(r'`([^`]+)`',sd)),
                instructions={f'{a:08X}-{b:08X}':sha(raw[off(a):off(b)]) for a,b in RANGES},
                damage_deal=damage_deal(pvf,skills),aura_comparison=overlap(),equipment=equipment(pvf,skills),weapons=weapon_tables(pvf),commands=commands(skills,ids),releases=releases(skills,ids),expenses=expenses(pvf,skills))


if __name__=='__main__':
    OUT.write_text(json.dumps(build(),ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
