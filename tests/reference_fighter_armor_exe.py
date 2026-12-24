"""CNSuperArmorForFighter 的原 Buff 入口、参数、属性、描边脉冲与解除消费者。"""
import json
import re
import struct
from pathlib import Path
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_EBP,UC_X86_REG_ECX,UC_X86_REG_ESP,UC_X86_REG_EIP
from reference_game_windows_exe import OriginalGameWindows
from reference_pvf import Archive
ROOT=Path(__file__).resolve().parents[1]


class ArmorOracle:
    """所有接口 stub 一次固定安装，原浮点运算、条件门和实参生成均保留。"""
    def __init__(self):
        """提供已缓存 appendage、外部数值容器接口与粒子容器，不替换原分派。"""
        self.m=m=OriginalGameWindows()
        self.actor,self.table,self.app,self.app_table,self.settings,self.skill,self.particle,self.particle_table,self.world,self.options,self.attributes=(m.manager+n for n in (0x1000,0,0x8000,0x9000,0xA000,0x6000,0xB000,0xC000,0xD000,0xE000,0xF000))
        m.write(self.actor,self.table);m.write(self.actor+0x3624,self.app);m.write(self.app,self.app_table)
        m.write(self.app+4,self.actor);m.write(self.app+0x74,self.particle);m.write(self.particle,self.particle_table)
        m.write(self.skill+8,20);m.write(0x108BDD8,self.options)
        self.calls=[];self.virtual={};self.columns=[];self.row=[];self.static=0;self.level=1;self.time=0
        self.dead=False;self.world_valid=True;self.covered=False;self.override=False;self.computed={}
        for i,(table,slot,count) in enumerate([(self.table,0x118,4),(self.table,0x6A0,1),(self.table,0x670,1),
                (self.table,0x300,0),(self.table,0x304,0),(self.table,0x2FC,2),(self.table,0x158,4),
                (self.table,0x400,0),(self.table,0x60,0),(self.table,0x2C,1),(self.table,0x6DC,0),
                (self.table,0xF0,0),(self.table,0xA0,0),(self.table,0x9C,0),(self.table,0x98,0),
                (self.app_table,0x58,0),(self.app_table,0x50,7),
                (self.particle_table,0xC,1),(self.particle_table,0x28,3),(self.particle_table,0x5C,1)]):
            stub=m.stop+0x100+i*0x20;m.write(table+slot,stub)
            m.cpu.mem_write(stub,b'\xc2'+struct.pack('<H',count*4));self.virtual[stub]=(table,slot,count)
        for address,code in [(0x4E7290,'c20800'),(0x402180,'8b01c3'),(0x562690,'c22000'),(0x562570,'c20800'),
                (0x5BBBA0,'c3'),(0xC5BA03,'c3'),(0x578EA0,'c3'),(0xBC3B90,'c3'),(0x520160,'c21400'),(0x557BF0,'c3'),
                (0xBD3B00,'8b4424048b000101c20400'),(0x46F370,'8b442404d900d801d919c20400')]:
            m.cpu.mem_write(address,bytes.fromhex(code))
        m.cpu.hook_add(UC_HOOK_CODE,self.record)

    def call(self,entry,receiver,*args):
        """每个完整函数必须真正返回，不能把 Unicorn 指令上限当成成功完成。"""
        value=self.m.call(entry,receiver,*args)
        assert self.m.cpu.reg_read(UC_X86_REG_EIP)==self.m.stop,hex(entry)
        return value

    def record(self,cpu,address,size,user):
        """参数写回前读取原计算结果，不解释安全数值容器的内部编码。"""
        m=self.m;sp=cpu.reg_read(UC_X86_REG_ESP);receiver=cpu.reg_read(UC_X86_REG_ECX)
        if address in self.virtual:
            table,slot,count=self.virtual[address];args=[m.read(sp+4+4*i) for i in range(count)]
            self.calls.append([hex(slot),args])
            if table==self.app_table and slot==0x58:cpu.reg_write(UC_X86_REG_EAX,self.settings)
            elif slot==0x6A0:cpu.reg_write(UC_X86_REG_EAX,self.skill)
            elif slot==0x670:cpu.reg_write(UC_X86_REG_EAX,self.level)
            elif slot==0x300:cpu.reg_write(UC_X86_REG_EAX,int(self.override))
            elif slot==0x304:cpu.reg_write(UC_X86_REG_EAX,1)
            elif slot==0x2FC:self.override=bool(args[0])
            elif slot==0x400:cpu.reg_write(UC_X86_REG_EAX,int(self.dead))
            elif slot==0x60:cpu.reg_write(UC_X86_REG_EAX,self.world if self.world_valid else 0)
            elif slot==0x2C:cpu.reg_write(UC_X86_REG_EAX,1)
            elif slot==0x6DC:cpu.reg_write(UC_X86_REG_EAX,int(self.covered))
            elif slot in (0xF0,0xA0,0x9C,0x98):cpu.reg_write(UC_X86_REG_EAX,{0xF0:100,0xA0:30,0x9C:200,0x98:300}[slot])
        elif address==0x562690:
            column=m.read(sp+4);self.columns.append(column);cpu.reg_write(UC_X86_REG_EAX,self.row[column])
        elif address==0x562570:cpu.reg_write(UC_X86_REG_EAX,self.static&0xFFFFFFFF)
        elif address==0xC5BA03:cpu.reg_write(UC_X86_REG_EAX,self.actor)
        elif address==0xBC3B90:cpu.reg_write(UC_X86_REG_EAX,self.time)
        elif address==0x5BBCAA:self.computed['movement']=struct.unpack('<f',m.cpu.mem_read(cpu.reg_read(UC_X86_REG_EBP)-4,4))[0]
        elif address==0x5BBCFA:self.computed['defense']=cpu.reg_read(UC_X86_REG_EAX)
        elif address==0x5BBD68:self.computed['vitality']=cpu.reg_read(UC_X86_REG_EAX)
        elif address==0x520160:self.calls.append(['world',[m.read(sp+4+4*i) for i in range(5)]])

    def skill_install(self,level,row,static):
        """完整 6F8F10 缓存成功分支和 5BBC40 读取，属性只由完整 5BBA10 安装。"""
        self.row=row;self.level=level;self.static=static;self.calls.clear();self.computed.clear();self.columns.clear()
        m=self.m;self.call(0x6F8F10,self.actor,self.skill,level)
        assert self.columns==[0]
        duration=self.row[self.columns[0]]
        attach=next(args for slot,args in self.calls if slot=='0x50')
        assert attach==[self.actor,self.actor,1,0,3,0xFFFFFFFF,0]
        sounds=[args[0] for slot,args in self.calls if slot=='0x118']
        assert sounds==[0xDD46FC,0xDD46DC]
        self.call(0x5BBC40,self.app)
        assert set(self.computed)=={'movement','defense','vitality'} and self.columns==[0,1,2]
        # 公开 getter/setter 边界把原参数提供给最终属性消费者，避免重写其 +38/+2B8/+230 选择。
        m.cpu.mem_write(self.app+0x78,struct.pack('<f',self.computed['movement']))
        m.write(self.app+0x80,self.computed['vitality']);m.write(self.app+0x88,self.computed['defense'])
        m.write(self.attributes+0x38,0);m.write(self.attributes+0x2B8,0)
        m.cpu.mem_write(self.attributes+0x230,struct.pack('<f',1.))
        self.call(0x5BBA10,self.app,self.attributes)
        return dict(level=level,duration=duration,static=static,parameters=dict(self.computed),category=attach[4],icon=attach[3],
            vitality=m.read(self.attributes+0x38),defense=m.read(self.attributes+0x2B8),
            movement=struct.unpack('<f',m.cpu.mem_read(self.attributes+0x230,4))[0])

    def pulse(self,already):
        """完整 5BB7B0 执行 +300/+304 门、原 BC7400 插值和 +21D4 写回。"""
        m=self.m;m.write(self.app+0x70,0);m.cpu.mem_write(self.actor+0x21D4,struct.pack('<f',1.));self.override=already
        rows=[]
        for now in (0,1,2,75,150,151,152,300):
            self.time=now;self.calls.clear();self.call(0x5BB7B0,self.app)
            rows.append(dict(now=now,scale=struct.unpack('<f',m.cpu.mem_read(self.actor+0x21D4,4))[0],
                enables=[args for slot,args in self.calls if slot=='0x2fc']))
        assert any(row['scale']>1 for row in rows) and rows[-1]['scale']==1.
        return dict(already=already,samples=rows)

    def deactivate(self,quality,dead,world,covered):
        """完整 5BBA50 保留画质、死亡、世界、角色隐藏门与半身高粒子锚点。"""
        self.calls.clear();self.dead=dead;self.world_valid=world;self.covered=covered
        m=self.m;m.write(self.options+0x15C,quality)
        self.call(0x5BBA50,self.app,0)
        clears=[args for slot,args in self.calls if slot=='0x2fc']
        outline=[args for slot,args in self.calls if slot=='0x158']
        assert clears==[[0,0]] and outline==[[0,0,1,2]]
        particles=[args for slot,args in self.calls if slot=='0x28']
        assert bool(particles)==(quality!=2 and not dead and world and not covered)
        if particles:assert particles==[[300,200,80]] and any(slot=='world' for slot,_ in self.calls)
        return dict(quality=quality,dead=dead,world=world,covered=covered,particle=bool(particles),calls=list(self.calls))


def evidence():
    """地下城与决斗场每级原参数独立取值，不把现有 Rust 结果作为期待。"""
    import hashlib
    pvf=Archive((ROOT/'dnf-client/Script.pvf').read_bytes());text=pvf.read('skill/fighter/superarmor.skl').decode('cp949')
    m=ArmorOracle();skills=[]
    for mode in ('dungeon','pvp'):
        block=re.search(r'\['+mode+r'\](.*?)\[/'+mode+r'\]',text,re.S)[1]
        values=list(map(int,re.search(r'\[level info\](.*?)\[/level info\]',block,re.S)[1].split()))
        static=int(re.search(r'\[static data\]\s+(-?\d+)',block)[1]);width=values.pop(0);assert width==3
        for level in range(1,len(values)//width+1):
            skills.append(dict(mode=mode,**m.skill_install(level,values[(level-1)*width:level*width],static)))
    return dict(exe_sha256=hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest(),
        pvf_sha256=hashlib.sha256((ROOT/'dnf-client/Script.pvf').read_bytes()).hexdigest(),
        scope='6F8F10缓存成功、5BBC40参数、5BBA10属性、5BB7B0脉冲、5BBA50解除完整原分支；资源/技能/数值容器/基础期限/世界创建是外部边界。Base期限与房间保留尚未由本脚本闭合。',
        skills=skills,pulses=[m.pulse(flag) for flag in (False,True)],
        deactivation=[m.deactivate(q,d,w,c) for q in (0,1,2) for d in (False,True) for w in (False,True) for c in (False,True)])


if __name__=='__main__':
    print(json.dumps(evidence(),indent=2,ensure_ascii=False))
