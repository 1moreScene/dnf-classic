"""执行原 944608..94483A 接收分支，外部边界仅为对象查询、回调和保护浮点存储。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_EBX,UC_X86_REG_EBP,UC_X86_REG_ESI,UC_X86_REG_ECX,UC_X86_REG_ESP,UC_X86_REG_FPCW
from reference_skill_exe import OriginalSkills


class OriginalHitReceive(OriginalSkills):
    """种子算术、全部调用点、短路及完成顺序都由原指令决定。"""
    def __init__(self):
        """建立显式对象表和可观测的原接口，不把原函数替换成 Python 顺序列表。"""
        super().__init__();self.network=0x6000000;self.cpu.mem_map(self.network,0x200000)
        self.objects={i:0x20b0000+i*0x800 for i in range(1,6)};self.identities={v:k for k,v in self.objects.items()};self.callbacks={}
        for identity,actor in self.objects.items():
            table=actor+0x400;self.write_i(actor,table)
            for slot in [0x1d4,0x264,0x270,0x268,0x274,0x26c,0x278,0x2c,0x3e8,0x2b8,0x4d0]:
                address=self.code+0x8000+identity*0x400+slot
                pop=12 if slot in [0x264,0x270,0x268,0x274,0x26c,0x278] else 4 if slot==0x2c else 16 if slot==0x4d0 else 0
                self.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop));self.write_i(table+slot,address)
                self.callbacks[address]=(slot,identity);self.cpu.hook_add(UC_HOOK_CODE,self.external,begin=address,end=address)
        for address,pop in [(0x51cc50,8),(0xc5ba03,0),(0x946cf0,12),(0x946c70,16),(0x470110,4),(0x470160,4),(0x470200,4),(0x4701b0,4)]:
            self.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop));self.callbacks[address]=(address,None);self.cpu.hook_add(UC_HOOK_CODE,self.external,begin=address,end=address)

    def external(self,cpu,address,size,data):
        """仅实现测试声明的边界，所有输出顺序取自实际原调用。"""
        kind,identity=self.callbacks[address];stack=cpu.reg_read(UC_X86_REG_ESP);receiver=cpu.reg_read(UC_X86_REG_ECX);value=0
        argument=lambda i:self.read_i(stack+4+4*i)
        if kind==0x51cc50:
            at=self.lookup_index;self.lookup_index+=1;self.calls.append(['find',self.packet['attacker' if at==0 else 'target']]);value=self.objects[at+1] if self.case['present'][at] else 0
        elif kind==0xc5ba03:value=argument(0)
        elif kind==0x1d4:self.calls.append(['owner',identity]);value=self.objects[self.case['owners'][identity-1]]
        elif kind in [0x264,0x270,0x268,0x274,0x26c,0x278]:
            other=self.identities[argument(0)];contact=argument(1);stuck=bool(argument(2)&0xff);bits=self.read_i(contact)&0xffffffff
            self.calls.append(['callback',kind,identity,other,bits,stuck])
            index=[0x264,0x270,0x268,0x274,0x26c,0x278].index(kind);x=struct.unpack('<f',self.cpu.mem_read(contact,4))[0]+self.case['deltas'][index];self.cpu.mem_write(contact,struct.pack('<f',x))
        elif kind==0x2c:self.calls.append(['active',identity]);value=self.case['target_active']
        elif kind==0x3e8:value=receiver
        elif kind==0x946cf0:self.calls.append(['target_effects',self.identities[receiver],self.identities[argument(0)],bool(argument(2)&0xff)])
        elif kind==0x2b8:self.calls.append(['character',identity]);value=self.objects[self.case['character']] if self.case['character'] else 0
        elif kind==0x946c70:self.calls.append(['character_effects',self.identities[receiver],self.identities[argument(0)],self.identities[argument(1)],bool(argument(3)&0xff)])
        elif kind==0x4d0:self.calls.append(['finished',identity,self.identities[argument(0)],self.identities[argument(1)],bool(argument(3)&0xff)])
        elif kind==0x4701b0:self.calls.append(['clear',self.identities[receiver]])
        cpu.reg_write(UC_X86_REG_EAX,int(value)&0xffffffff)

    def run(self,case):
        """从解码结束边界执行到原清理开始，六参数和标识布局均用原栈位置。"""
        self.case=case;self.packet=case['packet'];self.calls=[];self.lookup_index=0;p=self.packet;frame=0x200e000
        self.cpu.mem_write(frame-0x200,bytes(0x400))
        for offset,value in [(-0x18,p['attacker'][0]),(-0x34,p['attacker'][1]),(-0x20,p['target'][0]),(0x10,p['target'][1]),(-0x24,p['random_seed'])]:self.write_i(frame+offset,value)
        self.cpu.mem_write(frame+0xb,bytes([int(p['stuck'])]));self.write_i(frame-0xa0,p['contact_x_bits'])
        for i,value in enumerate(p['contact_remaining']):self.cpu.mem_write(frame-0x98+i*8,struct.pack('<f',value))
        self.write_i(self.network+0x10a060,0x20bf000);self.write_i(0x20bf090,0x20bf100)
        for register,value in [(UC_X86_REG_EBP,frame),(UC_X86_REG_ESP,0x200d000),(UC_X86_REG_ESI,self.network),(UC_X86_REG_EBX,0),(UC_X86_REG_FPCW,0x27f)]:self.cpu.reg_write(register,value)
        self.cpu.emu_start(0x944608,0x94483a,count=100000)
        return dict(received=all(case['present']),seed=self.read_i(self.network+0x10a498),calls=self.calls)
