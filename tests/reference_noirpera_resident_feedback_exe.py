"""常驻怪物命中玩家的原受击视觉门与目标尾回调；不替换原分支和职业复位。"""
import hashlib
import json
import struct
from pathlib import Path
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_EBP,UC_X86_REG_ECX,UC_X86_REG_EIP,UC_X86_REG_ESI,UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows

ROOT=Path(__file__).resolve().parents[1]


class FeedbackOracle:
    """只执行 4C1660 已缓存资源的共同尾段及两个真正的职业 +278 入口。"""

    def __init__(self):
        """资源发射、当前坐标、时钟和公开显示 getter 使用一次安装的固定 stub。"""
        self.m=m=OriginalGameWindows()
        self.actor,self.table,self.light,self.particle,self.ptable,self.world=(m.manager+n for n in (0x1000,0,0x8000,0x9000,0xA000,0xB000))
        m.write(self.actor,self.table);m.write(self.actor+0x2208,self.light);m.write(self.actor+0x220C,self.particle)
        m.write(self.particle,self.ptable)
        self.display=False;self.running=False;self.calls=[];self.virtual={}
        for i,(table,slot,count) in enumerate(((self.table,0xF0,0),(self.table,0xA0,0),(self.table,0x98,0),
                (self.table,0x9C,0),(self.table,0x60,0),(self.ptable,0xC,1),(self.ptable,0x28,3),(self.ptable,0x5C,1))):
            at=m.stop+0x100+i*0x20;m.write(table+slot,at)
            m.cpu.mem_write(at,b'\xc2'+struct.pack('<H',count*4));self.virtual[at]=(slot,count)
        for address,code in ((0x4BAF30,'c3'),(0xBC3B60,'c3'),(0xBC3CB0,'c20400'),(0xBC3C70,'c3'),
                (0xBC3BF0,'c20800'),(0xAD9BC0,'c20400'),(0x520160,'c21400'),(0x4F9580,'c20c00')):
            m.cpu.mem_write(address,bytes.fromhex(code))
        m.cpu.hook_add(UC_HOOK_CODE,self.record)

    def record(self,cpu,address,size,user):
        """动态输入只写返回寄存器，不在循环内改执行地址，真实 emit/时钟调用必须非空。"""
        m=self.m;sp=cpu.reg_read(UC_X86_REG_ESP)
        if address in self.virtual:
            slot,count=self.virtual[address];args=[m.read(sp+4+4*i) for i in range(count)]
            self.calls.append([hex(slot),args])
            if slot in (0xF0,0xA0,0x98,0x9C,0x60):
                cpu.reg_write(UC_X86_REG_EAX,{0xF0:100,0xA0:0,0x98:300,0x9C:200,0x60:self.world}[slot])
        elif address==0x4BAF30:cpu.reg_write(UC_X86_REG_EAX,int(self.display))
        elif address==0xBC3B60:cpu.reg_write(UC_X86_REG_EAX,int(self.running))
        elif address in (0xBC3CB0,0xBC3C70,0xBC3BF0,0xAD9BC0,0x520160,0x4F9580):
            n={0xBC3CB0:1,0xBC3C70:0,0xBC3BF0:2,0xAD9BC0:1,0x520160:5,0x4F9580:3}[address]
            self.calls.append([hex(address),[m.read(sp+4+4*i) for i in range(n)]])

    def visual(self,display,running,stuck):
        """原 4C238B..4C2528 位于 STUCK/正常路径汇合后，完整保留资源重启和发射实参。"""
        self.display=display;self.running=running;self.calls.clear();m=self.m
        for reg,v in ((UC_X86_REG_ESI,self.actor),(UC_X86_REG_EBP,m.stack+0x400),(UC_X86_REG_ESP,m.stack)):
            m.cpu.reg_write(reg,v)
        m.write(m.stack+0x414,int(stuck));m.write(self.actor+0x21D0,0)
        m.cpu.emu_start(0x4C238B,0x4C2528,count=5000)
        assert m.cpu.reg_read(UC_X86_REG_EIP)==0x4C2528
        emits=[a for name,a in self.calls if name=='0x520160']
        assert bool(emits)==(display and not running)
        if emits:
            assert ['0xbc3bf0',[600,0]] in self.calls
            assert ['0x28',[300,200,50]] in self.calls
            assert bytes(m.cpu.mem_read(self.actor+0x21D1,1))==b'\x05'
        return dict(display=display,running=running,stuck=stuck,emitted=bool(emits),calls=list(self.calls))

    def tail(self,entry,stuck):
        """完整职业尾回调清一次性防御后必须进入共享4F9580，STUCK只作为原参传递。"""
        m=self.m;self.calls.clear();m.cpu.mem_write(self.actor+0x2DE0,b'\x01')
        m.call(entry,self.actor,self.world,self.particle,int(stuck))
        assert m.cpu.reg_read(UC_X86_REG_EIP)==m.stop
        assert bytes(m.cpu.mem_read(self.actor+0x2DE0,1))==b'\x00'
        assert ['0x4f9580',[self.world,self.particle,int(stuck)]] in self.calls
        return dict(entry=hex(entry),stuck=stuck,cleared=True,calls=list(self.calls))


def evidence():
    """分支与真正入口分别记录，不把八组尾段执行称为完整原受击/伤害函数对照。"""
    o=FeedbackOracle()
    return dict(exe_sha256=hashlib.sha256((ROOT/'raw-exe/DNF.exe').read_bytes()).hexdigest(),
        scope='4C1660内部4C238B..4C2528已缓存资源分支；显示/时钟/资源接口为边界。77D030/6D8B00完整入口，4F9580为外部记录边界；未执行完整4C1660伤害及联网。',
        visual=[o.visual(d,r,s) for d in (False,True) for r in (False,True) for s in (False,True)],
        tail=[o.tail(e,s) for e in (0x77D030,0x6D8B00) for s in (False,True)])


if __name__=='__main__':
    print(json.dumps(evidence(),ensure_ascii=False,indent=2))
