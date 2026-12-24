"""执行原火抗光环子附加的构造、延迟、粒子、去重、退出和实际类别清理入口。"""
import hashlib,json,struct
from pathlib import Path
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ECX,UC_X86_REG_EIP,UC_X86_REG_ESP,UC_X86_REG_FPCW
from reference_game_windows_exe import OriginalGameWindows
ROOT=Path(__file__).resolve().parents[1]

class FireAuraOracle:
    """仅替换分配、时钟、RTTI、数值getter和外部资源/属性构造API，原条件与浮点运算保留。"""
    def __init__(self):
        """所有stub只安装一次；目标附加列表由真实调用的+50接口保存，循环不改指令。"""
        self.m=m=OriginalGameWindows();self.target,self.table,self.app,self.change,self.particle,self.ptable,self.wrapper,self.list,self.array=(m.manager+n for n in (0x1000,0,0x6000,0x8000,0x9000,0xA000,0xB000,0xC000,0xD000))
        self.now=0;self.controlled=True;self.alive=True;self.paused=0;self.valid={};self.apps=[];self.events=[];self.created=0
        self.visual_origin=0;self.visual_duration=300;self.virtual={}
        m.write(self.target,self.table);m.write(self.particle,self.ptable);m.write(self.wrapper+0xC,25,3000)
        for i,(table,slot,n) in enumerate(((self.table,0x68,0),(self.table,0x130,0),(self.table,0x3E8,0),(self.table,0x98,0),(self.table,0x9C,0),
                (self.table,0xA0,0),(self.table,0x60,0),(self.ptable,0,1),(self.ptable,0xC,1),(self.ptable,0x28,3),(self.ptable,0x5C,1))):
            at=m.stop+0x100+i*0x20;m.write(table+slot,at);m.cpu.mem_write(at,b'\xc2'+struct.pack('<H',n*4));self.virtual[at]=(table,slot,n)
        for address,code in ((0x4725A0,'c3'),(0x577CE0,'c3'),(0x405070,'c3'),(0x401E80,'c3'),(0xC5BA03,'c3'),
                (0x4A8E70,'c3'),(0x4776F0,'c21800'),(0x578F40,'c21c00'),(0x4712B0,'c3'),
                (0x577C90,'c20400'),(0x4712A0,'c20400'),(0x402180,'c3'),(0xBC3B90,'c3'),
                (0xBC3C70,'c3'),(0xBC3BF0,'c20800'),(0x520160,'c21400')):
            m.cpu.mem_write(address,bytes.fromhex(code))
        m.cpu.hook_add(UC_HOOK_CODE,self.record);m.cpu.reg_write(UC_X86_REG_FPCW,0x27F)
        self.sync()

    def sync(self):
        """场景getter读取当前仍登记的附加列表；无效对象保留到外层正常回收。"""
        m=self.m;m.write(self.list+4,self.array,self.array+4*len(self.apps));m.write(self.array,*self.apps)

    def call(self,entry,receiver,*args):
        """执行完整入口并验证真正返回，避免指令预算耗尽时产生空输出假阳性。"""
        value=self.m.call(entry,receiver,*args);assert self.m.cpu.reg_read(UC_X86_REG_EIP)==self.m.stop,hex(entry);return value

    def record(self,cpu,address,size,user):
        """仅在外部API读写参数；原5E6860、578EA0、5E6C40、5E6B50、5E6A00、5E6770、5E6900不替身。"""
        m=self.m;sp=cpu.reg_read(UC_X86_REG_ESP);receiver=cpu.reg_read(UC_X86_REG_ECX)
        if address in self.virtual:
            table,slot,n=self.virtual[address];args=[m.read(sp+4+4*i) for i in range(n)]
            if table==self.table:
                cpu.reg_write(UC_X86_REG_EAX,{0x68:int(self.alive),0x130:self.paused,0x3E8:self.list,0x98:500,0x9C:300,0xA0:40,0x60:0x2000000}[slot])
            else:
                self.events.append(['particle',slot,args])
                if slot==0x5C:m.write(args[0],0,0,0,0)
        elif address==0x401E80:
            cpu.reg_write(UC_X86_REG_EAX,self.app);self.created+=1
        elif address==0xC5BA03:
            obj=m.read(sp+4);kind=m.read(sp+16);table=m.read(obj) if obj else 0
            match=table==(0xD4BA24 if kind==0xFE2540 else 0xD2028C if kind==0xFC68F0 else 0)
            cpu.reg_write(UC_X86_REG_EAX,obj if match else 0)
        elif address==0x4712B0:cpu.reg_write(UC_X86_REG_EAX,int(self.valid.get(receiver,False)))
        elif address in (0x4712A0,0x577C90):self.valid[receiver]=False;self.events.append(['remove',receiver])
        elif address==0x4A8E70:cpu.reg_write(UC_X86_REG_EAX,int(self.controlled))
        elif address==0x4776F0:
            self.events.append(['tolerance',[m.read(sp+4+4*i) for i in range(6)]])
            m.write(self.change,0xD2028C);cpu.reg_write(UC_X86_REG_EAX,self.change)
        elif address==0x578F40:
            obj=self.change if m.read(receiver)==0xD2028C else receiver
            m.write(obj+4,m.read(sp+4));self.valid[obj]=True
            if obj not in self.apps:self.apps.append(obj);self.sync()
            self.events.append(['attach',obj,[m.read(sp+4+4*i) for i in range(7)]])
        elif address==0x402180:cpu.reg_write(UC_X86_REG_EAX,self.visual_duration if receiver==self.app+0xB4 else 0)
        elif address==0xBC3B90:cpu.reg_write(UC_X86_REG_EAX,self.now-self.visual_origin if receiver==self.app+0x8C else self.now)
        elif address==0xBC3C70:
            if receiver==self.app+0x8C:self.visual_origin=self.now
        elif address==0xBC3BF0:
            if receiver==self.app+0x8C:self.visual_duration=m.read(sp+4)
        elif address==0x520160:self.events.append(['emit',[m.read(sp+4+4*i) for i in range(5)]])

    def enter(self):
        """5E6A00完整遍历目标的IRDAppendage列表，跨主人第二次进入不构造另一实例。"""
        self.events=[];before=self.created;self.call(0x5E6A00,self.wrapper,self.target)
        return dict(created=self.created-before,events=list(self.events))

    def prepare(self,interval,controlled,paused=0):
        """实际5E6860使用x87半间隔，原public数值转换函数保持完整。"""
        self.apps=[];self.valid={};self.sync();self.controlled=controlled;self.now=0;self.visual_origin=0;self.visual_duration=300
        self.m.cpu.mem_write(self.app,bytes(0xC0));self.call(0x5E6860,self.app,25,interval)
        assert self.m.read(self.app+0x64)==int(interval*0.5)
        self.m.write(self.app+4,self.target);self.m.write(self.app+0x84,self.particle);self.paused=paused
        self.call(0x578DC0,self.app,1)
        assert bool(self.m.cpu.mem_read(self.app+0x60,1)[0])==(paused==0)
        self.apps=[self.app];self.valid[self.app]=True;self.sync();self.events=[]

    def advance(self,now):
        """5E6B50包含577CF0→578EA0，实际调用5E6C40后仍采样PTL并重设250ms时钟。"""
        self.now=now;self.events=[];self.call(0x5E6B50,self.app)
        return dict(now=now,period=self.m.read(self.app+0x64),first=bool(self.m.cpu.mem_read(self.app+0xBC,1)[0]),events=list(self.events))

    def cleanup(self):
        """5E6770只结束首个本类，5E6900再结束首个CNChangeElementTolerance并销毁粒子。"""
        self.events=[];self.call(0x5E6770,self.wrapper,self.target);self.call(0x5E6900,self.app)
        return list(self.events)

def evidence():
    """保留控制门、严格期限、去重和类型清理边界，不声称运行了原客户端联网。"""
    o=FireAuraOracle();enters=[o.enter(),o.enter()];assert [r['created'] for r in enters]==[1,0]
    rows=[]
    for controlled in (False,True):
        o.prepare(3000,controlled)
        samples=[o.advance(t) for t in (0,299,300,549,550,1500,1501,3001,4501,4502)]
        actions=[(s['now'],e) for s in samples for e in s['events'] if e[0]=='tolerance']
        assert len(actions)==int(controlled)
        if controlled:assert actions[0]==(1501,['tolerance',[0,0,0xFFFFFFCE,0,1,0xD37FF0]])
        assert not any(e[0]=='tolerance' for e in samples[5]['events'])
        assert any(e[0]=='emit' for e in samples[2]['events'])
        rows.append(dict(controlled=controlled,samples=samples,cleanup=o.cleanup()))
    pauses=[]
    for paused in (1,2):
        o.prepare(3000,True,paused);o.paused=0
        sample=o.advance(1501);assert not any(e[0]=='tolerance' for e in sample['events']);pauses.append(dict(paused_on_install=paused,sample=sample))
    return dict(exe_sha256=hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest(),
        scope='5E6860/5E6A00/5E6B50/577CF0/578EA0/5E6C40/5E6770/5E6900完整原入口；时钟、数值getter、RTTI、资源虚接口、4776F0构造和578F40安装为公开记录边界。未运行完整原属性存储、GPU或真实联网。',
        enter=enters,rows=rows,pauses=pauses)

if __name__=='__main__':print(json.dumps(evidence(),ensure_ascii=False,indent=2))
