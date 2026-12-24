"""原 30503 光环的完整扫描/成员容器、进入参数及退出回调；不改写原分支。"""
import hashlib
import json
import struct
from pathlib import Path
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ECX,UC_X86_REG_EIP,UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows

ROOT=Path(__file__).resolve().parents[1]


class AuraOracle:
    """CRT、RTTI、数值容器API和虚拟场景getter使用固定stub，扫描/哈希成员及原回调保留。"""
    def __init__(self):
        """执行原容器构造；全部可执行stub仅安装一次，循环输入由数据与hook返回。"""
        self.m=m=OriginalGameWindows()
        self.owner,self.target,self.module,self.wrapper,self.world,self.array=(m.manager+n for n in (0x1000,0x5000,0xA000,0xB000,0xC000,0xD000))
        self.wrapper=self.owner+0x87C
        self.ot,self.tt,self.wt=(m.manager+n for n in (0,0xE000,0xF000))
        m.write(self.owner,self.ot);m.write(self.target,self.tt);m.write(self.wrapper,self.wt,self.module)
        m.write(self.module+4,self.owner,self.wrapper,0x12)
        self.now=0;self.owner_team=1;self.target_team=0;self.distance=100;self.dead=False;self.level=7;self.power=100
        self.events=[];self.numbers={};self.parameters=[];self.virtual={}
        self.controlled=True
        self.writer,self.network,self.writer_table,self.network_table=(m.manager+n for n in (0x11000,0x12000,0x13000,0x14000))
        m.write(self.writer,self.writer_table);m.write(self.network,self.network_table)
        m.write(0x108C6E8,self.writer);m.write(0x114F928,self.network)
        for i,(table,slot,count) in enumerate(((self.ot,0x60,0),(self.ot,8,2),(self.ot,0x1D0,0),(self.ot,0x1D8,1),
                (self.tt,0x1D0,0),(self.tt,0x400,0),(self.tt,0x2C,1),(self.tt,0x42C,7),(self.tt,0x428,7),
                (self.wt,4,1),(self.wt,8,1),(self.tt,0x40,0),(self.tt,0x44,0),
                (self.writer_table,8,2),(self.writer_table,0x20,1),(self.writer_table,0x24,1),(self.network_table,0x44,4))):
            at=m.stop+0x100+i*0x20;m.write(table+slot,at);m.cpu.mem_write(at,b'\xc2'+struct.pack('<H',count*4));self.virtual[at]=(table,slot,count)
        m.write(self.wt+0xC,0x6C12C0,0x577E00)
        for pc,code in ((0xC5BA03,'c3'),(0xBC3B90,'c3'),(0x402180,'c3'),(0x402320,'c20400'),
                (0x476490,'c20400'),(0xBD4970,'c20400'),(0xBD4FC0,'c3'),(0x4A8E70,'c3'),(0x524430,'c3')):
            m.cpu.mem_write(pc,bytes.fromhex(code))
        m.cpu.hook_add(UC_HOOK_CODE,self.record)
        m.call(0x5E4150,self.module+0x64,m.stack+0x800,m.stack+0x800);self.returned()
        m.call(0xB2FA40,self.module+0x4C,250,0xFFFFFFFF,1,1);self.returned()
        m.call(0xB2FA60,self.module+0x4C);self.returned()
        m.write(self.world+0x90,self.array,self.array+4,self.array+4);m.write(self.array,self.target)

    def returned(self):
        """不能把耗尽指令预算当作函数已经正常返回。"""
        assert self.m.cpu.reg_read(UC_X86_REG_EIP)==self.m.stop

    def record(self,cpu,address,size,user):
        """容器数值只在已证实公开API边界记录，不检查或重写其内部存储。"""
        m=self.m;sp=cpu.reg_read(UC_X86_REG_ESP);receiver=cpu.reg_read(UC_X86_REG_ECX)
        if address in self.virtual:
            table,slot,count=self.virtual[address];args=[m.read(sp+4+4*i) for i in range(count)]
            if table==self.ot:
                value={0x60:self.world,8:self.distance,0x1D0:self.owner_team}.get(slot,0)
                if slot==0x1D8:value=self.level if args[0]==4 else self.power
            elif table==self.tt:
                value={0x1D0:self.target_team,0x400:int(self.dead),0x2C:1,0x40:0x111,0x44:22}.get(slot,0)
                if slot in (0x428,0x42C):self.events.append([hex(slot),args,list(self.parameters)])
            elif table==self.wt:
                value=0;self.events.append(['enter' if slot==4 else 'leave',args[0]])
            else:
                value=0;self.events.append(['send' if table==self.network_table else 'write',slot,args])
            cpu.reg_write(UC_X86_REG_EAX,value)
            if table==self.tt and slot==0x42C and self.dead:
                # 死亡受体执行真正4C4000的+400拒绝分支，4BF9E0仍须继续写0E。
                cpu.reg_write(UC_X86_REG_EIP,0x4C4000)
        elif address==0xC5BA03:cpu.reg_write(UC_X86_REG_EAX,m.read(sp+4))
        elif address==0xBC3B90:cpu.reg_write(UC_X86_REG_EAX,self.now)
        elif address==0x402180:cpu.reg_write(UC_X86_REG_EAX,300)
        elif address==0x402320:self.numbers[receiver]=m.read(m.read(sp+4))
        elif address==0x476490:self.parameters.append(self.numbers[m.read(sp+4)])
        elif address==0x4A8E70:cpu.reg_write(UC_X86_REG_EAX,int(self.controlled))
        elif address==0x524430:
            out=m.read(sp+4);m.write(out,0,0,0,0)

    def scan(self,now,distance=100,team=0,dead=False):
        """完整 578430→B2FAA0→578320→578030/578260，包含原哈希成员插入与删除。"""
        self.now=now;self.distance=distance;self.target_team=team;self.dead=dead;self.events=[]
        self.m.call(0x578430,self.module);self.returned()
        return dict(now=now,distance=distance,team=team,dead=dead,events=list(self.events))

    def remove(self,owner):
        """5782C0 的来源注销和目标注销均立即执行，不等下轮250毫秒扫描。"""
        self.events=[];self.m.call(0x5782C0,self.module,self.owner if owner else self.target);self.returned()
        return dict(owner=owner,events=list(self.events))

    def parameters_case(self,level,power):
        """完整6C5460保留原乘法、四整数向量和目标+42C实参；整数API为记录边界。"""
        self.level=level;self.power=power;self.events=[];self.parameters=[]
        self.m.call(0x6C5460,self.owner+0x87C,self.target);self.returned()
        assert len(self.events)==1 and self.events[0][0]=='0x42c'
        _,args,values=self.events[0]
        assert args[:5]==[9,level,self.owner,0,86400000] and args[6]==0
        assert values==[(power*86400)&0xFFFFFFFF,1,0,3000]
        return dict(level=level,power=power,kind=args[0],duration=args[4],parameters=values)

    def leave(self):
        """完整6C12F0只调用+428等级零；不会把来源和父对象混入解除包。"""
        self.events=[];self.parameters=[];self.m.call(0x6C12F0,self.wrapper,self.target);self.returned()
        assert self.events==[['0x428',[9,0,0,0,0,0,0],[]]]
        return list(self.events)

    def request(self,controlled,dead=False):
        """完整4BF9E0等级零请求仍写0E，不读取旧槽；受体非控制端不调用+42C也不发包。"""
        self.events=[];self.parameters=[];self.controlled=controlled;self.dead=dead
        self.m.call(0x4BF9E0,self.target,9,0,0,0,0,0,0);self.returned()
        sent=[e for e in self.events if e[0]=='send']
        assert bool(sent)==controlled
        if controlled:
            assert len(sent)==1 and sent[0][2]==[1,0xFFFFFFFF,self.target,3]
            assert ['write',8,[14,1]] in self.events
            assert [e for e in self.events if e[0]=='write' and e[1]==0x24][0][2]==[0x111]
        else:assert self.events==[]
        return dict(controlled=controlled,dead=dead,events=list(self.events))


def evidence():
    """区分完整原扫描与外部API边界，不把隔离回调对照称为原联网运行。"""
    o=AuraOracle()
    rows=[o.scan(0),o.scan(249,301),o.scan(250,301),o.scan(499),o.scan(500),o.scan(750,team=1),o.scan(1000),o.scan(1250,dead=True),o.scan(1500)]
    assert [r['events'][0][0] if r['events'] else None for r in rows]==['enter',None,'leave',None,'enter','leave','enter','leave','enter']
    rows.append(o.remove(False));assert rows[-1]['events'][0][0]=='leave'
    rows.append(o.scan(1750));rows.append(o.remove(True));assert rows[-1]['events'][0][0]=='leave'
    return dict(exe_sha256=hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest(),
        scope='578430/B2FAA0/578320/578030/578260/5782C0完整入口与实际哈希成员；CRT、RTTI、场景虚拟getter/距离值为边界。6C5460完整入口，数值容器API为不透明记录边界；6C12F0完整入口；4BF9E0等级零完整入口，4A8E70控制权getter、524430空参数容器及报文writer/network为边界，连续两次均发送0E；不执行完整渲染或真实网络。',
        scans=rows,parameters=[o.parameters_case(l,p) for l in (1,7,60) for p in (0,100,2147483647)],leave=o.leave(),
        requests=[o.request(c,d) for c,d in ((True,False),(True,True),(False,True))])


if __name__=='__main__':
    print(json.dumps(evidence(),ensure_ascii=False,indent=2))
