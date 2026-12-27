"""离线重建魔道学者学习表、原版武器消耗与实验随机数证据。"""
import json
import re
import struct

from mage_evidence import ROOT, EXE_HASH, Archive, decode, load_pe, registry, sha, weapon_tables
from reference_game_windows_exe import OriginalGameWindows
from reference_mage_exe import level_columns, static_columns
from reference_skill_exe import OriginalSkills
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EBP, UC_X86_REG_ESI

OUT = ROOT / 'docs/pvf-script/evidence/witch-exe.json'
RANGES = {
    'affinity': (0x753CE0, 0x754028), 'cool_time': (0x72BCA0, 0x72BF39),
    'experiment': (0x733030, 0x733455), 'candy_release': (0x7521FD, 0x752318),
    'candy_clock': (0x5D9150, 0x5D95FD), 'candy_gauge': (0x72DFD0, 0x72E024),
    'candy_notification': (0x73A87C, 0x73A8C9), 'premonition_draw': (0x72FC60, 0x72FEF5),
    'book_input': (0x740E61, 0x740EB3), 'book_apply': (0x751FF8, 0x7521FD),
    'missile_extra': (0x74EA95, 0x74EB32), 'missile_read': (0x69D0E0, 0x69D326),
    'animation': (0xADDAC0, 0xADDC30), 'word': (0x4F2E70, 0x4F2EA7),
    'enhanced': (0x752A02, 0x752C90), 'trigger': (0x7407DD, 0x740F60),
    'lantern_factory': (0x698E9F, 0x698F0E), 'lantern_16': (0x72C400, 0x72C478),
    'lantern_attack': (0x7D3790, 0x7D38FE), 'lantern_parameters': (0x7D3900, 0x7D3A4E),
    'lantern_explosion': (0x7D3A50, 0x7D3C92), 'lantern_update': (0x7D3CA0, 0x7D3E09),
    'frost_spin': (0x69450F, 0x69453C), 'frost_spin_projectile': (0x72EE90, 0x72F018),
    'origin': (0x74CF07, 0x74CF3B), 'pluto_camera': (0x69EC28, 0x69ECDA),
    'pluto_recoil': (0x735A10, 0x735B50), 'recoil_instance': (0x7552D0, 0x755320),
    'recoil_update': (0x5E2E10, 0x5E2F40), 'recoil_cleanup': (0x5E2140, 0x5E21CE),
    'factory_scale': (0x698C10, 0x698CDF), 'factory_exit': (0x6990E0, 0x699169),
    'frost_exit': (0x694748, 0x6947D0),
    'gravity_appendage': (0x688461, 0x68865A), 'gravity_contact': (0x688CA0, 0x688F54),
    'gravity_selection': (0x687FB0, 0x68808A), 'gravity_notice': (0x688090, 0x688263),
    'gravity_attack': (0x6883B6, 0x688684), 'gravity_explosion': (0x68893F, 0x688A72),
    'gravity_smoke': (0x688A72, 0x688C8D),
    'gravity_landing': (0x5D5040, 0x5D51B0), 'graphic_order': (0x51F18F, 0x51F1FB),
    'skill_effect': (0x945CFC, 0x945DA4), 'state': (0x942C54, 0x942E00)
}


def numbers(text, tag):
    """保留同名标签第一段数值，包括零值列。"""
    m = re.search(re.escape('[' + tag + ']') + r' ([-\d ]+)', text)
    return list(map(int, m[1].split())) if m else []


def inventory(pvf):
    """转职从第五列选取，觉醒从第五对的第一列选取，不以编号区间代替职业表。"""
    names = dict(s.split('>', 1) for s in (ROOT/'dnf-client/Strings/skill.txt').read_bytes()
                 .decode('gbk').splitlines() if '>' in s)
    skills = {}
    for row in registry(pvf, registry(pvf, 'skill/skilllist.lst')[3]['path']):
        path = row['path']
        if not path.startswith('skill/mage/'):
            continue
        raw = pvf.read(path)
        t = ' '.join(decode(raw)[1].split())
        g = numbers(t, 'growtype maximum level')
        a = numbers(t, 'second growtype maximum level') or [0]*10
        if not g or g[0] or max(g[4], a[8]) <= 0:
            continue
        effect = re.search(r'\[weapon effect type\] .\[(\w+)\].', t)
        skills[str(row['id'])] = dict(path=path, sha256=sha(raw), normal=g[4], awakened=a[8],
            name=names[re.search(r'\[name\] <12::([^>]+)>', t)[1]],
            active='[active]' in t, weapon=effect[1] if effect else None,
            required=numbers(t,'required level')[0], interval=(numbers(t,'required level range') or [0])[0],
            prerequisite=numbers(t,'pre required skill'), cost=numbers(t,'purchase cost'))
    return skills


def costs(pvf, skills):
    """用原 5631F0 与 563460 分别测试五类武器及指令优惠，角色倍率均设为一。"""
    m = OriginalSkills()
    rows = []
    rates = list(map(float, weapon_tables(pvf)['weapon skill info'][0].split()))
    chain = dict(job=3, mode=0, slots=[dict(equipment=[], appendage=[]) for _ in range(23)], ai=None)
    for index, entry in skills.items():
        if not entry['active']:
            continue
        text = ' '.join(decode(pvf.read(entry['path']))[1].split())
        advantage = numbers(text, 'skill command advantage') or [0, 0]
        data = dict(weapon_effect_type=(entry['weapon'] or 'none').title(),
                    command_cool_time_reduction=advantage[0], command_mp_reduction=advantage[1],
                    consume_mp=numbers(text,'consume MP')[:1], cool_time=numbers(text,'cool time')[:1],
                    static_data=[], level_info=[], consume_items=[])
        for kind in range(5):
            for command in (False, True):
                owner = dict(skill_mp_multiplier=1, chain=chain, cool_time_multiplier=1,
                             weapon_multipliers=rates[kind*4:kind*4+4])
                values = m.skill_case(dict(index=int(index), level=1, data=data, command_advantage=command,
                                           owner=owner, reads=[], now_ms=0, duration_ms=0, clocks=[],
                                           consume_maximum=2))
                rows.append([int(index), kind, int(command), values['mp'], values['cool_time']])
    return rows


def experiment(pvf, skills):
    """执行 733030 全函数。只替换查询、外部附加与通知接口，记录随机调用次数和 L0 命中后写入的时长。"""
    m = OriginalGameWindows()
    cpu = m.cpu
    table, actor, node, iterator, candy, passive, out = (m.manager+n for n in
        (0, 0x1000, 0x6000, 0x7000, 0x8000, 0x9000, 0xa000))
    for base in (actor, candy, passive):
        m.write(base, table)
    m.write(actor+0x3978, node+0x100)
    m.write(0xfc5cac, 32, out, 0)
    for offset, stub, code in ((0x1dc,0x100,'33c0c3'), (0x670,0x200,'c20400'),
            (0x6a0,0x300,'c20400'), (0x44,0x400,'33c0c3'), (0x40,0x500,'33c0c3'),
            (0x68,0x600,'c3'), (0x58,0x700,'8bc1c3'), (0x50,0x800,'c21c00')):
        m.write(table+offset,m.stop+stub)
        cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x562570,'c20800'),(0x562690,'c22000'),(0x421300,'c20800'),
                         (0x92b830,'c3'),(0x4f8e50,'c3'),(0x404540,'c20400')):
        cpu.mem_write(address,bytes.fromhex(code))
    static = {int(i):static_columns(pvf,e['path']) for i,e in skills.items()}
    level = {i:level_columns(pvf,skills[str(i)]['path'],1) for i in (85,86,87,88,97,110)}
    friends = {id_:i for i in (85,86,87,88) for id_ in static[i]}
    m.write(iterator,node)

    def hook(uc, address, size, data):
        """角色技能指针由编号标识，档位比较和追加通知正文仍由原 x86 构造。"""
        sp = uc.reg_read(UC_X86_REG_ESP)
        ecx = uc.reg_read(UC_X86_REG_ECX)
        if address == m.stop+0x200:
            result = 1
        elif address == m.stop+0x300:
            result = m.read(sp+4)
        elif address == m.stop+0x600:
            result = int(ecx==candy or active)
        elif address == 0x562570:
            result = static[ecx][m.read(sp+4)]
        elif address == 0x562690:
            result = level[ecx][m.read(sp+4)]
        elif address == 0x421300:
            result = iterator
        elif address == 0x92b830:
            result = draws.pop(0)
        elif address == 0x404540:
            m.write(ecx,m.read(m.read(sp+4)))
            return
        else:
            return
        uc.reg_write(UC_X86_REG_EAX,result)

    cpu.hook_add(UC_HOOK_CODE, hook)
    rows = []
    for skill,friend in sorted(friends.items()):
        if skill == 92:
            continue
        m.write(node+0x10,friend)
        for stock,active in ((0,False),(1,False),(1,True)):
            success,great=static[skill][1:3]
            success+=level[friend][static[skill][4]]+stock*level[97][2]+active*level[110][1]
            great+=level[friend][static[skill][5]]+stock*level[97][3]+active*level[110][2]
            for first,second in ((0,299),(0,300),(great-1,300),(great,0),
                                (great+success-1,999),(great+success,0)):
                assert 0<=first<1000
                m.write(actor+0x3b58, candy if stock else 0)
                m.write(actor+0x3cbc, passive)
                m.write(candy+0x88,stock)
                m.write(passive+0x3c,0)
                m.write(out,255)
                draws=[first,second]
                grade=m.call(0x733030,actor,skill)
                assert grade in (0,1,2)
                rows.append([skill,stock,int(active),first,second,grade,2-len(draws),m.read(passive+0x3c),m.read(out)])
    return rows


def missile(pvf, skills):
    """隔离执行原 74EAB6 写入和 69D1AA 消费，替换 562690 列查询及 ADDAC0 调用边界。"""
    m=OriginalGameWindows()
    cpu=m.cpu
    table, actor, out, tail, layers = (m.manager+n for n in (0,0x1000,0x6000,0x7000,0x8000))
    m.write(actor,table)
    m.write(actor+0x87c,tail)
    m.write(tail+0x14,layers,layers+7*28)
    for offset in (0x670,0x6a0):
        m.write(table+offset,m.stop+0x100)
    cpu.mem_write(0xaddac0,bytes.fromhex('c20400'))
    cpu.mem_write(m.stop+0x100,b'\xa1'+struct.pack('<I',m.stop+0x200)+bytes.fromhex('c20400'))
    cpu.mem_write(0x562690,b'\xa1'+struct.pack('<I',m.stop+0x204)+bytes.fromhex('c22000'))
    rows=[]
    for lv in (0,1,2,10):
        size = level_columns(pvf,skills['86']['path'],lv)[8] if lv else 0
        m.write(m.stop+0x200,lv,size)
        m.write(0xfc5cac,32,out,5)
        m.write(0xfc5cb8,out,5)
        for n in range(7):
            m.write(layers+n*28+4,10 if n<5 else 9)
        for reg,value in ((UC_X86_REG_ESI,actor),(UC_X86_REG_EBP,m.stack-0x100),
                          (UC_X86_REG_ESP,m.stack-0x1000)):
            cpu.reg_write(reg,value)
        cpu.emu_start(0x74eab6,0x74eafe,count=200)
        length=m.read(0xfc5cb4)
        from unicorn.x86_const import UC_X86_REG_EBX
        cpu.reg_write(UC_X86_REG_EBX,length)
        cpu.emu_start(0x69d1aa,0x69d31d,count=2000)
        assert length==m.read(0xfc5cbc)==(7 if lv else 5)
        assert not lv or int.from_bytes(cpu.mem_read(out+5,2),'little')==size
        rows.append(dict(level=lv,size=size,length=length,read=m.read(0xfc5cbc),
                         spacing=[m.read(layers+n*28+4) for n in range(7)]))
    return rows


def frost_spin(pvf, skills):
    """执行 72EE90 至 4FA610 的真实 PTL 改写，收集方向标志、三轴、动图和等级列。"""
    m=OriginalGameWindows()
    cpu=m.cpu
    table,actor,out,ptl=(m.manager+n for n in (0,0x1000,0x6000,0x7000))
    m.write(actor,table)
    m.write(0xfc5cac,32,out,0)
    d=' '.join(decode(pvf.read('character/mage/particle/frostspin.ptl'))[1].split())
    axes=[int(v) for pair in re.findall(r'\[move variable 1\] (\d+) (\d+)',d) for v in pair]
    m.write(ptl+18,*axes)
    for offset,stub,code in ((0x2d4,0x100,'c20400'),(0x670,0x200,'c20400'),
                            (0x6a0,0x300,'c20400'),(0x1dc,0x400,'c3')):
        m.write(table+offset,m.stop+stub)
        cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x562760,'c21800'),(0x92b830,'c3'),(0x4fa610,'c3')):
        cpu.mem_write(address,bytes.fromhex(code))
    level=level_columns(pvf,skills['109']['path'],1)
    rows=[]

    def hook(uc, address, size, data):
        """只代替外部调用，按 4FA610 栈布局截取实际实参。"""
        sp=uc.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x100:
            result=ptl
        elif address==m.stop+0x200:
            result=1
        elif address==m.stop+0x300:
            result=m.read(sp+4)
        elif address==0x92b830:
            result=draws.pop(0)
        elif address==0x562760:
            assert uc.reg_read(UC_X86_REG_ECX)==109 and m.read(sp+4)==6
            result=level[6]
        elif address==0x4fa610:
            assert m.read(sp+4)==actor and m.read(sp+8)==23066 and m.read(sp+28)==1
            block=m.read(sp+16)
            assert [m.read(block+i*4) for i in range(3)]==[450,230,135]
            rows.append(dict(draw=values,axes=[m.read(block+18+i*8) for i in range(3)],
                left=uc.mem_read(block+88,1)[0],variant=uc.mem_read(m.read(sp+32),1)[0],damage=m.read(sp+12)))
            return
        else:
            return
        uc.reg_write(UC_X86_REG_EAX,result)

    cpu.hook_add(UC_HOOK_CODE,hook)
    for values in ([0,0,0,0,0,0],[159,0,39,99,1,1],[319,1,79,199,5,2],[160,3,40,100,3,7]):
        draws=values.copy()
        m.call(0x72ee90,actor,450,230,135)
        assert not draws
    assert len(rows)==4
    return rows


def gravity_landing(pvf, skills):
    """从原 A8 的 +4 受体和 +38 施术者分别取控制权和伤害，截获 4FA3A0。"""
    m=OriginalGameWindows()
    table,app,target,actor,other,ids,out=(m.manager+i*0x1000 for i in range(7))
    m.write(app,table,target)
    m.write(app+0x38,actor)
    m.write(app+0x78,ids,ids+8)
    m.write(ids,target,other)
    m.write(target,table,0x01110016)
    m.write(other,table,0x01110021)
    m.write(actor,table,0x0111000b)
    m.write(0xfc5cac,64,out,0)
    for offset,stub,code in ((0x68,0x100,'b801000000c3'),(0x64,0x120,'c20400'),
                             (0xa0,0x140,'c3'),(0x98,0x160,'b8d6010000c3'),
                             (0x9c,0x180,'b8e6000000c3'),(0x48,0x1a0,'8b4104c3'),
                             (0x670,0x200,'b801000000c20400'),(0x6a0,0x240,'8b442404c20400'),
                             (0x1dc,0x280,'33c0c3')):
        m.write(table+offset,m.stop+stub)
        m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x578ea0,'c3'),(0x4a8e70,'c3'),(0xc5ba03,'8b442404c3'),
                          (0x562690,'c22000'),(0x4fa3a0,'c3')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    damage=level_columns(pvf,skills['103']['path'],1)[0]
    rows=[]

    def hook(uc,address,size,data):
        """只替代时钟、坐标及技能查询，附加区由原 BYTE、DWORD 写入器构造。"""
        sp=uc.reg_read(UC_X86_REG_ESP)
        this=uc.reg_read(UC_X86_REG_ECX)
        if address==m.stop+0x140:
            assert this==target
            uc.reg_write(UC_X86_REG_EAX,z)
        elif address==0x4a8e70:
            assert this==target
            row['control']=m.read(this+4)
            uc.reg_write(UC_X86_REG_EAX,controlled)
        elif address==0x562690:
            assert this==103 and m.read(sp+4)==0
            uc.reg_write(UC_X86_REG_EAX,damage)
        elif address==0x4fa3a0:
            row['packet']=[m.read(m.read(sp+4)+4),*[m.read(sp+i*4) for i in range(2,8)]]
            row['data']=bytes(uc.mem_read(m.read(sp+40),m.read(sp+36))).hex()
        elif address==m.stop+0x120:
            row['removed']=True

    m.cpu.hook_add(UC_HOOK_CODE,hook)
    for grade in (1,2):
        for controlled in (0,1):
            m.write(app+0x70,grade)
            row=dict(grade=grade,controlled=controlled)
            for z in (0,40,10,0):
                m.call(0x5d5040,app)
                assert ('removed' in row)==(z==0 and m.read(app+0x71)==1)
            rows.append(row)
    return rows


def fusion_recoil():
    """执行 735A10 的状态与控制门、朝向反转和参数向量，止于 7552D0 附加对象分配之前。"""
    m = OriginalGameWindows()
    actor, table = m.manager, m.manager + 0x4000
    m.write(actor, table)
    m.write(table + 0x84, m.stop + 16)
    m.write(table + 0x2a0, m.stop + 32)
    m.cpu.mem_write(m.stop + 16, bytes.fromhex('c20c00'))
    m.cpu.mem_write(m.stop + 32, bytes.fromhex('c21000'))
    for addr in (0x402180, 0x4a8e70, 0x401e80):
        m.cpu.mem_write(addr, bytes.fromhex('c3'))
    rows = []

    def hook(uc, addr, size, data):
        """拦截外部查询和虚表出口，核对真实动态数组长度与顺序。"""
        sp = uc.reg_read(UC_X86_REG_ESP)
        if addr == 0x402180:
            assert uc.reg_read(UC_X86_REG_ECX) == actor + 0x1e20
            uc.reg_write(UC_X86_REG_EAX, state)
        elif addr == 0x4a8e70:
            uc.reg_write(UC_X86_REG_EAX, local)
        elif addr == 0x401e80:
            m.allocate(uc, addr, size, data)
        elif addr == m.stop + 16:
            row['point'] = [m.read(sp + i*4) for i in range(1,4)]
        elif addr == m.stop + 32:
            vec = m.read(sp + 8)
            first, end = m.read(vec+4), m.read(vec+8)
            assert end - first == 20
            row['state'] = [m.read(sp+4), m.read(sp+12), m.read(sp+16), m.read(sp+20)]
            row['args'] = [m.read(a) for a in range(first, end, 4)]
        elif addr == 0x735af9:
            uc.emu_stop()

    m.cpu.hook_add(UC_HOOK_CODE, hook)
    for state, local, right in ((44,1,0), (45,0,0), (45,1,0), (45,1,1)):
        row = dict(entry=state, control=local, right=right)
        m.write(actor+0x3c50, 350,230,0,right)
        m.call(0x735a10, actor)
        rows.append(row)
    return rows


def build():
    """检查基准，收录职业、装备与原指令证据；取样不代表运行原客户端。"""
    raw,_,_,off=load_pe(ROOT/'raw-exe/DNF.exe')
    assert sha(raw)==EXE_HASH
    pvf=Archive.open(ROOT/'dnf-client/Script.pvf')
    skills=inventory(pvf)
    chr_text=' '.join(decode(pvf.read('character/mage/mage.chr'))[1].split()).split('[growtype 5]')[1]
    sd=pvf.read('data/skill/mage.sd')
    return dict(exe_sha256=sha(raw),pvf_sha256=sha(pvf.data),version=pvf.version,skills=skills,
        chr=numbers(chr_text,'skill'),awakening=numbers(chr_text,'awakening skill'),
        sd=dict(sha256=sha(sd),int=[list(v) for v in re.findall(r'\x60((?:emm|eb|md|fc) [^\x60]+)\x60\s*(-?\d+)',decode(sd)[1])]),
        ranges={name:[hex(a),hex(b),sha(raw[off(a):off(b)])] for name,(a,b) in RANGES.items()},
        weapons=weapon_tables(pvf),costs=costs(pvf,skills),experiment=experiment(pvf,skills),
        recoil=fusion_recoil(),priest_sd=sha(pvf.read('data/skill/priest.sd')),
        gravity_landing=gravity_landing(pvf,skills),frost_spin=frost_spin(pvf,skills),missile=missile(pvf,skills))


if __name__=='__main__':
    OUT.write_text(json.dumps(build(),ensure_ascii=False,indent=2)+'\n',encoding='utf8')
