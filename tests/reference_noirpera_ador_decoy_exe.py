"""原CNAdor的完整诱饵查询、状态回调与68C830属性参数，不连接原进程。"""
import json
import hashlib
from pathlib import Path
import struct
import unittest
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows
from reference_ador_exe import command_graphics

ROOT=Path(__file__).resolve().parents[1]


def queries():
    """82A200保留真实遍历与最短比较，仅替代向量分配、对象访问和状态提交端口。"""
    m=OriginalGameWindows();obj=m.manager+0x1000;table=m.manager;world=m.manager+0x7000;array=world+0x200
    m.write(obj,table);m.write(obj+0xd4,world)
    events=[];inputs={};vectors={};counts={};candidates=[m.manager+0x8000+i*0x600 for i in range(3)]
    def port(address,pop):
        """固定桩只安装一次，变化输入由hook读取，避免Unicorn执行缓存影响结果。"""
        m.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop) if pop else b'\xc3')
    def hook(cpu,address,size,data):
        """向量和对象端口不替代原候选筛选、距离比较及视野门。"""
        sp=cpu.reg_read(UC_X86_REG_ESP);this=cpu.reg_read(UC_X86_REG_ECX)
        if address==0x4a8e70:cpu.reg_write(UC_X86_REG_EAX,int(inputs['control']))
        elif address==0x5019f0:cpu.reg_write(UC_X86_REG_EAX,inputs['sight'])
        elif address in (0x82cc30,0x406070):
            if this not in vectors:
                vectors[this]=m.manager+0xc000+len(vectors)*0x100;counts[this]=0
            begin=vectors[this];n=counts[this]
            value=m.read(m.read(sp+(4 if address==0x82cc30 else 12)))
            m.write(begin+n*4,value);counts[this]+=1;m.write(this+4,begin,begin+(n+1)*4,begin+0x80)
        elif address==m.stop+0x100:cpu.reg_write(UC_X86_REG_EAX,inputs['state'])
        elif address==m.stop+0x200:
            flags=m.read(this+0x510);mask=m.read(sp+4);cpu.reg_write(UC_X86_REG_EAX,int(flags&mask==mask))
        elif address==m.stop+0x300:cpu.reg_write(UC_X86_REG_EAX,m.read(m.read(sp+4)+0x500))
        elif address in (m.stop+0x400,m.stop+0x500):cpu.reg_write(UC_X86_REG_EAX,m.read(this+(0x504 if address==m.stop+0x400 else 0x508)))
        elif address==m.stop+0x600:events.append(['submit'])
        elif address==m.stop+0x700:
            vector=m.read(sp+8);begin=m.read(vector+4);end=m.read(vector+8)
            events.append(['state',m.read(sp+4),*[m.read(a) for a in range(begin,end,4)]])
    for address,pop in [(0x4a8e70,0),(0x5019f0,0),(0x82cc30,4),(0x406070,12),
        (m.stop+0x100,0),(m.stop+0x200,4),(m.stop+0x300,8),(m.stop+0x400,0),(m.stop+0x500,0),(m.stop+0x600,0),(m.stop+0x700,20)]:
        port(address,pop);m.cpu.hook_add(UC_HOOK_CODE,hook,begin=address,end=address)
    for slot,address in [(0x23c,m.stop+0x100),(0x2c,m.stop+0x200),(8,m.stop+0x300),(0x40,m.stop+0x400),(0x44,m.stop+0x500),(0x2a4,m.stop+0x600),(0x2a0,m.stop+0x700)]:m.write(table+slot,address)
    rows=[]
    for control in [False,True]:
        for state in [0,8]:
            for distances in [[80,40,60],[40,40,60],[300,301,320],[299,300,301]]:
                for count in [0,1,3]:
                    inputs.update(control=control,state=state,sight=300);events.clear();vectors.clear();counts.clear()
                    m.write(world+0x90,array,array+count*4)
                    for i,p in enumerate(candidates):
                        m.write(array+i*4,p);m.write(p,table);m.write(p+0x1d8,23001);m.write(p+0x500,distances[i],0xf000,100+i);m.write(p+0x510,0x21)
                    result=m.call(0x82a200,obj)&255;assert m.cpu.reg_read(UC_X86_REG_EIP)==m.stop
                    expected=None
                    if control and state==0 and count:
                        index=min(range(count),key=lambda i:distances[i])
                        if distances[index]<300:expected=['state',17,0xf000,100+index]
                    assert events==([['submit'],expected] if expected else []),(inputs,distances,count,events)
                    assert bool(result)==bool(expected)
                    rows.append(dict(control=control,state=state,distances=distances,count=count,events=events.copy(),result=bool(result)))
    assert any(r['result'] for r in rows)
    return rows


def state_callbacks():
    """82B270的17/18/19保留真实指针存取和次序，基类、资源及受体虚函数只记录。"""
    m=OriginalGameWindows();obj=m.manager+0x1000;table=m.manager;decoy=m.manager+0x8000;vector=m.manager+0xa000;args=vector+0x100
    m.write(obj,table);m.write(decoy,table);m.write(vector+4,args,args+8);m.write(args,0xf000,100)
    inputs={};events=[];ports={}
    for i,(slot,name,pop) in enumerate([(0x60,'world',0),(0x118,'sound',16),(0x4b0,'axis',24),
        (0x3b0,'motion',4),(0xfc,'body',4),(0x170,'destroy',4),(0x618,'mode',4)]):
        address=m.stop+0x100+i*0x40;m.write(table+slot,address);m.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop) if pop else b'\xc3');ports[address]=(name,pop//4)
    for address,name,pop in [(0x402180,'value',0),(0x4a8e70,'control',0),(0x51cc50,'lookup',8),
        (0xc5ba03,'cast',0),(0x4c34a0,'exclamation',8),(0x50ef20,'base',16),(0xad9bc0,'restart',4),(0x68c830,'effect',4)]:
        m.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop) if pop else b'\xc3');ports[address]=(name,pop//4)
    def record(cpu,address,size,data):
        """记录状态回调和所有原吞食端口，不把控制条件复制进桩。"""
        name,count=ports[address];sp=cpu.reg_read(UC_X86_REG_ESP);this=cpu.reg_read(UC_X86_REG_ECX)
        if name=='value':cpu.reg_write(UC_X86_REG_EAX,m.read(this))
        elif name=='control':cpu.reg_write(UC_X86_REG_EAX,int(inputs['controls']))
        elif name in ('lookup','cast'):cpu.reg_write(UC_X86_REG_EAX,decoy if inputs['present'] else 0)
        elif name=='world':cpu.reg_write(UC_X86_REG_EAX,m.manager+0x7000)
        else:
            events.append([name,'decoy' if this==decoy else 'ador',*[m.read(sp+4+4*i) for i in range(count)]])
            if name=='motion':cpu.reg_write(UC_X86_REG_EAX,m.manager+0xb000)
    for address in ports:m.cpu.hook_add(UC_HOOK_CODE,record,begin=address,end=address)
    rows=[]
    for state in [17,18,19]:
        for controls in [False,True]:
            for present in [False,True]:
                inputs.update(controls=controls,present=present);events.clear();m.write(obj+0x1e20,0);m.write(obj+0x3090,decoy if present else 0)
                m.call(0x82b270,obj,state,vector,0,0);assert m.cpu.reg_read(UC_X86_REG_EIP)==m.stop
                if state==17:assert bool(m.read(obj+0x3090))==present
                if state==19:assert m.read(obj+0x3090)==0
                effect=[r for r in events if r[0]=='effect'];destroy=[r for r in events if r[0]=='destroy']
                assert bool(effect)==(state==18 and present);assert bool(destroy)==bool(effect)
                axes=[r[2:] for r in events if r[0]=='axis']
                assert axes==([[i,0,0,0,0,0] for i in (0,1)] if effect else [])
                if destroy:assert destroy==[['destroy','decoy',0]]
                assert bool([r for r in events if r[0]=='mode'])==(state==18 and present and controls)
                rows.append(dict(state=state,controls=controls,present=present,bound=bool(m.read(obj+0x3090)),events=events.copy()))
    return rows


def decoy_changes():
    """68C830完整保留五列读取和四次浮点传参；仅隔离技能表与CNChangeStatus分配/安装。"""
    m=OriginalGameWindows();decoy=m.manager+0x1000;target=m.manager+0x8000;appendage=m.manager+0xa000;table=m.manager
    m.write(decoy+0x528,m.manager+0xb000);m.write(table+0x98,m.stop+0x100);m.write(table+0x50,m.stop+0x200)
    ports={0x5658e0:('skill',0),0x401e80:('allocate',0),0x562690:('level',32),0x4f5920:('construct',8),
        m.stop+0x100:('change',12),m.stop+0x200:('attach',28)};events=[];rank=0
    for address,(_,pop) in ports.items():m.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop) if pop else b'\xc3')
    def record(cpu,address,size,data):
        """列值使用唯一标号，便于辨认原函数传给kind11/10/0/1的数据流。"""
        name,pop=ports[address];sp=cpu.reg_read(UC_X86_REG_ESP)
        if name=='skill':events.append(['skill',m.read(sp+4),m.read(sp+8)]);cpu.reg_write(UC_X86_REG_EAX,m.manager+0xc000)
        elif name=='allocate':cpu.reg_write(UC_X86_REG_EAX,appendage)
        elif name=='level':
            column=m.read(sp+4);events.append(['read',column,m.read(sp+8)]);cpu.reg_write(UC_X86_REG_EAX,rank*100+column)
        elif name=='construct':
            events.append(['construct',m.read(sp+4),m.read(sp+8)]);m.write(appendage,table);cpu.reg_write(UC_X86_REG_EAX,appendage)
        elif name=='change':events.append(['change',m.read(sp+4),m.read(sp+8),struct.unpack('<f',m.cpu.mem_read(sp+12,4))[0]])
        elif name=='attach':events.append(['attach',*[m.read(sp+4+4*i) for i in range(7)]])
    for address in ports:m.cpu.hook_add(UC_HOOK_CODE,record,begin=address,end=address)
    rows=[]
    for rank in [1,10,20]:
        events.clear();m.write(decoy+0x880,rank);m.call(0x68c830,decoy,target);assert m.cpu.reg_read(UC_X86_REG_EIP)==m.stop
        assert [e for e in events if e[0]=='read']==[['read',c,rank] for c in range(1,6)]
        assert [e for e in events if e[0]=='change']==[['change',k,0,float(rank*100+c)] for c,k in [(2,11),(3,10),(4,0),(5,1)]]
        assert [e for e in events if e[0]=='attach']==[['attach',target,m.manager+0xb000,1,0,10,0xffffffff,0]]
        rows.append(dict(rank=rank,events=events.copy()))
    return rows


def bound_ai():
    """825060保留绑定分支的50/51与严格视野门；时钟、基类和对象虚接口外置。"""
    m=OriginalGameWindows();obj=m.manager+0x1000;table=m.manager;decoy=m.manager+0x8000;m.write(obj,table);m.write(decoy,table)
    events=[];inputs={};ports={0x50b180:('base',0),0x4a8e70:('control',0),0x5019f0:('sight',0)}
    for i,(slot,name,pop) in enumerate([(8,'distance',8),(0x98,'x',0),(0x9c,'y',0),(0x618,'mode',4),(0x648,'goal',8),(0x2a0,'state',20)]):
        address=m.stop+0x100+i*0x40;m.write(table+slot,address);ports[address]=(name,pop)
    for address,(_,pop) in ports.items():m.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop) if pop else b'\xc3')
    def record(cpu,address,size,data):
        """固定桩动态读测试数据，比较与分派均由原函数执行。"""
        name,pop=ports[address];sp=cpu.reg_read(UC_X86_REG_ESP)
        if name in ('control','sight','distance','x','y'):cpu.reg_write(UC_X86_REG_EAX,dict(control=int(inputs['control']),sight=300,distance=inputs['distance'],x=600,y=400)[name])
        elif name=='mode':m.write(obj+0x22dc,m.read(sp+4))
        elif name=='base':events.append(['base'])
        else:events.append([name,*[m.read(sp+4+4*i) for i in range(pop//4)]])
    for address in ports:m.cpu.hook_add(UC_HOOK_CODE,record,begin=address,end=address)
    rows=[]
    for control in [False,True]:
        for mode in [4,7,25]:
            for fury in [-1,0,2]:
                for distance in [0,50,51,299,300,301]:
                    inputs.update(control=control,distance=distance);events.clear();m.write(obj+0x22dc,mode);m.write(obj+0x2430,1);m.write(obj+0x3090,decoy);m.write(obj+0x30b0,fury)
                    m.call(0x825060,obj);assert m.cpu.reg_read(UC_X86_REG_EIP)==m.stop
                    relevant=[e for e in events if e[0]!='base'];expected=[]
                    if fury!=2 and mode!=7 and control:
                        if distance>=300:expected=[['state',19,0,0,0,0]]
                        elif distance<51:expected=[['state',18,0,0,0,0]]
                        elif mode!=25:expected=[['goal',600,400]]
                    assert relevant==expected,(control,mode,fury,distance,events)
                    rows.append(dict(control=control,mode=mode,fury=fury,distance=distance,events=events.copy()))
    return rows


def constructor():
    """68C590完整执行随机首帧、构造等级、Z运动与+538清零，仅替代公共存储/随机端口。"""
    m=OriginalGameWindows();obj=m.manager+0x1000;link=m.manager+0x7000;physics=link+0x100;table=m.manager
    m.write(obj+0xc8,link);m.write(link,physics);m.write(physics,table);m.write(table+0xc,m.stop+0x100)
    inputs={};calls=[]
    for a,code in [(0x92b830,b'\xc3'),(0xc5abcd,b'\xc3'),(0x403410,b'\xc2\x08\0'),(m.stop+0x100,b'\xc2\x08\0')]:m.cpu.mem_write(a,code)
    def record(cpu,address,size,data):
        """首帧随机返回是显式输入，Z设值仍从原函数压栈读取。"""
        if address==0x92b830:cpu.reg_write(UC_X86_REG_EAX,inputs['draw'])
        elif address==0xc5abcd:cpu.reg_write(UC_X86_REG_EAX,0)
        elif address==m.stop+0x100:
            sp=cpu.reg_read(UC_X86_REG_ESP);calls.append([m.read(sp+4),struct.unpack('<f',m.cpu.mem_read(sp+8,4))[0]])
    for a in [0x92b830,0xc5abcd,m.stop+0x100]:m.cpu.hook_add(UC_HOOK_CODE,record,begin=a,end=a)
    rows=[]
    for draw in [0,1,2,3,100,32767]:
        for rank in [1,10,20]:
            inputs['draw']=draw;calls.clear();m.write(obj+0x538,1);m.call(0x68c590,obj,rank);assert m.cpu.reg_read(UC_X86_REG_EIP)==m.stop
            assert m.read(obj+0x538)&255==0;assert m.read(physics+0x24)==((-800)&0xffffffff);assert calls==[[2,200.]]
            assert m.read(obj+0x87c)==draw%3;assert m.read(obj+0x880)==rank
            rows.append(dict(draw=draw,rank=rank,frame=m.read(obj+0x87c),vanish_on_collision=bool(m.read(obj+0x538)&255),z_velocity=calls[0][1],z_acceleration=-800))
    return rows


class AdorDecoy(unittest.TestCase):
    """真正选择与发包参数必须非空，避免只比对未执行分支。"""
    def test_queries(self):
        """48组输入同时保留无候选、等距顺序和严格视野边界。"""
        rows=queries();self.assertEqual(len(rows),48)
        exclamation=command_graphics(((False,0x4c34a0),))
        self.assertEqual(len(exclamation),24)
        for row in exclamation:
            self.assertTrue(any(e[0]=='position' for e in row['events']))
            self.assertEqual(next(e[1] for e in row['events'] if e[0]=='animation'),'Common/CommonEffect/Animation/Exclamation.ani')
        path=ROOT/'docs/pvf-script/evidence/noirpera-ador-decoy.json'
        path.write_text(json.dumps(dict(exe_sha256='93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a',
            query_entry='0082a200',external_interfaces=['vector allocation','object flags/distance/identity','controller','state submission','sight',
                'base state callback','resource playback','RTTI/world lookup','skill level table','CNChangeStatus creation/attach'],
            queries=rows,state_callbacks=state_callbacks(),decoy_changes=decoy_changes(),
            procedures={f'{a:08X}':hashlib.sha256((ROOT/f'artifacts/noirpera/native/c/{a:08x}.c').read_bytes()).hexdigest()
                for a in [0x82a200,0x825060,0x82b270,0x8272d0,0x8241a0,0x68c830,0x68c590,0x4c34a0]},
            constructor=constructor(),bound_ai=bound_ai(),exclamation=exclamation),indent=2)+'\n')


if __name__=='__main__':unittest.main()
