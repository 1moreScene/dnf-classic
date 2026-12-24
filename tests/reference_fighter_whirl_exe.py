"""CNFighter 旋风腿原缓存入口和完整周期分支，外部查询与状态向量为显式边界。"""
import hashlib
import json
import struct
from pathlib import Path
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_fighter_skills_exe import FighterEntryOracle,dungeon_data
from reference_pvf import Archive
from reference_ani import parse
ROOT=Path(__file__).resolve().parents[1]


class WhirlOracle(FighterEntryOracle):
    """固定所有 stub 机器码，只在数据和回调里切换输入，避免 Unicorn 翻译缓存污染。"""
    def __init__(self,duration):
        """保留原 AD8720、B2FA40/60/A0 计算，模拟资源对象及公开属性查询。"""
        super().__init__()
        self.duration=duration; self.height=0; self.time=0; self.jump=False; self.vectors={};self.restarts=[];self.states=[]
        m=self.m
        self.physics=m.manager+0xA000
        self.physics_table=m.manager+0xB000
        m.write(self.actor+0xC8,self.physics);m.write(self.physics,self.physics_table)
        for slot,count in [(0xA0,0),(0x98,0),(0x9C,0),(0x8C,3),(0x1AC,0),(0x75C,0),(0x2A0,5)]:
            stub=m.stop+0x100+slot
            self.virtual[stub]=(slot,count);m.write(self.table+slot,stub)
            m.cpu.mem_write(stub,b'\xc2'+struct.pack('<H',count*4))
        for slot,count in [(0xC,2),(0x48,2)]:
            stub=m.stop+0x2000+slot
            self.virtual[stub]=(slot,count);m.write(self.physics_table+slot,stub)
            m.cpu.mem_write(stub,b'\xc2'+struct.pack('<H',count*4))
        for address,code in [(0x423160,'c3'),(0x4C9380,'c20800'),
                (0xAD8630,'8b4158c3'),(0xBC3B90,'c3'),
                (0x407070,'c20400'),(0x557BF0,'c3')]:
            m.cpu.mem_write(address,bytes.fromhex(code))

    def record(self,cpu,address,size,user):
        """仅原函数之外的资源、坐标、时钟和队列容器边界；三动画重启调用由原分支产生。"""
        m=self.m;sp=cpu.reg_read(UC_X86_REG_ESP);receiver=cpu.reg_read(UC_X86_REG_ECX)
        if address in self.virtual:
            slot,count=self.virtual[address]
            if slot in (0xA0,0x98,0x9C,0x8C,0x1AC,0x75C,0x2A0,0xC,0x48):
                args=[m.read(sp+4+4*i) for i in range(count)]
                self.calls.append([f'{slot:X}',args])
                if slot==0xA0:cpu.reg_write(UC_X86_REG_EAX,self.height)
                elif slot==0x98:cpu.reg_write(UC_X86_REG_EAX,300)
                elif slot==0x9C:cpu.reg_write(UC_X86_REG_EAX,200)
                elif slot==0x75C:cpu.reg_write(UC_X86_REG_EAX,self.physics)
                elif slot==0x48:cpu.reg_write(UC_X86_REG_EAX,int(self.jump))
                elif slot==0x2A0:self.states.append([args[0],list(self.vectors[args[1]])])
                else:cpu.reg_write(UC_X86_REG_EAX,0)
                return
        if address==0x423160:cpu.reg_write(UC_X86_REG_EAX,self.physics)
        elif address==0xBC3B90:cpu.reg_write(UC_X86_REG_EAX,self.time)
        elif address==0x407070:
            value=m.read(m.read(sp+4));self.vectors.setdefault(receiver,[]).append(value)
        elif address==0xAD9BC0:self.restarts.append(receiver)
        else:super().record(cpu,address,size,user)

    def enter_whirl(self,level,values,speed,height):
        """从 6F0981 的真实 switch 目标进入已有缓存分支，保存原参数和定时器布局。"""
        m=self.m;self.values=values;self.level=level;self.speed=speed;self.height=height;self.static=[250,50]
        self.calls.clear();self.columns.clear();self.restarts.clear();self.states.clear();self.vectors.clear()
        m.write(self.actor+0x3698,self.animation+0x1000,self.animation+0x2000)
        m.write(self.animation+0x58,self.duration)
        percent=struct.unpack('<f',struct.pack('<f',speed*struct.unpack('<f',struct.pack('<f',0.1))[0]))[0]
        m.cpu.mem_write(self.animation+0x104,struct.pack('<f',percent))
        m.write(self.actor+0xD8,self.animation)
        for reg,val in [(UC_X86_REG_ESI,self.actor),(UC_X86_REG_EDI,0),(UC_X86_REG_EBX,0),
                (UC_X86_REG_EBP,m.stack+0x400),(UC_X86_REG_ESP,m.stack)]:m.cpu.reg_write(reg,val)
        m.cpu.emu_start(0x6F0981,0x6F5D64,count=5000)
        assert m.cpu.reg_read(UC_X86_REG_EIP)==0x6F5D64
        calls=list(self.calls)
        assert any(slot=='1A4' for slot,_ in calls)
        assert sum(slot=='104' for slot,_ in calls)==2
        assert [args for slot,args in calls if slot=='4B0']==[[0,250,250,0,0,0],[1,50,50,1,0,0]]
        timer=list(struct.unpack('<5I',m.cpu.mem_read(self.actor+0x3684,20)))
        assert timer[1]==values[1] and timer[2]&0xFFFFFF==0
        return dict(level=level,speed=speed,height=height,values=values,calls=calls,
            percent=100+struct.unpack('<i',m.cpu.mem_read(self.actor+0x244,4))[0],timer=timer)

    def update_whirl(self,time,controls,jump):
        """完整执行原周期分支和控制端跳跃向量生产，不由 Python 判断末轮。"""
        m=self.m;self.time=time;self.controls=controls;self.jump=jump
        self.calls.clear();self.restarts.clear();self.states.clear();self.vectors.clear()
        for reg,val in [(UC_X86_REG_EBX,self.actor),(UC_X86_REG_EDI,1),
                (UC_X86_REG_EBP,m.stack+0x2000),(UC_X86_REG_ESP,m.stack)]:m.cpu.reg_write(reg,val)
        m.cpu.emu_start(0x6E8C88,0x6E8DF0,count=5000)
        assert m.cpu.reg_read(UC_X86_REG_EIP)==0x6E8DF0
        return dict(now=time,controls=controls,jump=jump,count=m.read(self.actor+0x3694),
            restarts=[p-self.animation for p in self.restarts],
            clears=sum(slot=='1AC' for slot,_ in self.calls),reaction=m.read(self.actor+0x320),states=list(self.states))


def evidence():
    """三十级三档攻速三种高度与完整周期、控制端和提前跳出分别核验。"""
    pvf=Archive((ROOT/'dnf-client/Script.pvf').read_bytes())
    width,values,_=dungeon_data(pvf,'skill/fighter/whirlwindkick.skl');assert width==2
    animation=parse(pvf.read('character/fighter/animation/whirlwindkick.ani'))
    duration=sum(p['value']['value'] for f in animation['frames'] for p in f['parameters'] if p['code']==12)
    assert all(p['code'] not in (25,26) for f in animation['frames'] for p in f['parameters'])
    m=WhirlOracle(duration);entries=[];updates=[]
    for level in range(1,len(values)//width+1):
        data=values[(level-1)*width:level*width]
        for speed in (750,1000,1500):
            for height in (0,20,80):entries.append(m.enter_whirl(level,data,speed,height))
    for level in (1,21):
        data=values[(level-1)*width:level*width]
        for speed in (750,1000,1500):
            for controls in (False,True):
                for jump in (False,True):
                    entry=m.enter_whirl(level,data,speed,0);interval=entry['timer'][0]
                    m.m.write(m.actor+0x320,1)
                    samples=[]
                    for time in [0,interval-1,*range(interval,interval*(data[1]+1),interval)]:
                        samples.append(m.update_whirl(time,controls,jump))
                        if samples[-1]['states']:break
                    assert any(s['restarts'] for s in samples) or controls and jump
                    updates.append(dict(level=level,speed=speed,controls=controls,jump=jump,interval=interval,samples=samples))
    return dict(exe_sha256=hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest(),
        pvf_sha256=hashlib.sha256((ROOT/'dnf-client/Script.pvf').read_bytes()).hexdigest(),
        scope='6F0981缓存分支、AD8720、B2FA40/60/A0、6E8C88周期/状态向量。资源、属性、坐标、时钟和向量容器边界；非来源客户端联机/绘制验收。',duration=duration,entries=entries,updates=updates)


if __name__=='__main__':
    print(json.dumps(evidence(),indent=2,ensure_ascii=False))
