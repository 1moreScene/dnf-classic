"""隔离执行原基础角色 HP 写入与最大 HP getter；不执行系统、窗口或网络接口。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP
from reference_skill_exe import OriginalSkills


class OriginalHp(OriginalSkills):
    """执行完整 4C3A30 的基础角色路径，模式规则和无追加效果作为明确上下文。"""
    def __init__(self):
        """当前 HP、死亡和保护值读写保留原函数；最大值及一个装备回调为可变外部接口。"""
        super().__init__()
        self.callbacks={}
        for index,(slot,kind,pop) in enumerate([(0x244,'maximum',0),(0x2c,'character',4),(0x564,'decreased',8),(0x434,'status',4)]):
            address=self.code+0x7000+index*0x40
            self.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop));self.write_i(self.actor_table+slot,address)
            self.callbacks[address]=kind;self.cpu.hook_add(UC_HOOK_CODE,self.external,begin=address,end=address)
        for slot,address in [(0x240,0x7a6d50),(0x384,0x7a68b0),(0x400,0x7a6d30),(0x3fc,0x4bcc30)]:self.write_i(self.actor_table+slot,address)
        self.cpu.hook_add(UC_HOOK_CODE,self.death,begin=0x4bcc30,end=0x4bcc30)
        self.equipment=0x20b4000;self.equipment_table=0x20b5000
        address=self.code+0x7200;self.cpu.mem_write(address,b'\xc2\x0c\x00');self.callbacks[address]='changed'
        self.cpu.hook_add(UC_HOOK_CODE,self.external,begin=address,end=address)
        self.write_i(self.equipment,self.equipment_table);self.write_i(self.equipment_table+0x1e8,address)

    def death(self,cpu,address,size,data):
        """原死亡 setter 本身决定重复调用是否改变标记。"""
        if self.call_dead==False:self.calls.append(['dead'])
        self.call_dead=True

    def external(self,cpu,address,size,data):
        """不替换 HP 算术，记录原函数实际发出的查询和装备通知。"""
        kind=self.callbacks[address];stack=cpu.reg_read(UC_X86_REG_ESP);value=0
        if kind=='maximum':
            self.calls.append(['maximum']);values=self.environment['maximum'];value=values[min(self.max_index,len(values)-1)];self.max_index+=1
        elif kind=='character':value=1
        elif kind=='decreased':self.calls.append(['decreased',self.read_i(stack+8)])
        elif kind=='changed':self.calls.append(['changed',*[self.read_i(stack+i) for i in (4,8,12)]])
        elif kind!='status':raise ValueError('unknown HP callback')
        cpu.reg_write(UC_X86_REG_EAX,value&0xffffffff)

    def run(self,case):
        """真实原写入器跨次保留 HP、死亡与同步字段，不依据 Rust 结果构造期待值。"""
        self.reset();self.environment=case['environment'];self.max_index=0
        self.write_i(self.actor+0x1db0,self.equipment)
        self.write_i(0x108bdd8,0x20b6000);self.protect(0x20b6018,0)
        for field,key in [(0x1ae4,'value'),(0x1e18,'dead'),(0x1e78,'synchronization_started_ms')]:self.protect(self.actor+field,int(case['state'][key]))
        self.call_dead=case['state']['dead'];trace=[]
        for operation in case['operations']:
            self.calls=[]
            self.call(0x4c3a30,[operation['value'],0,int(operation['reset_synchronization'])],receiver=self.actor)
            state={key:self.call(0x402180,[],receiver=self.actor+field) for field,key in [(0x1ae4,'value'),(0x1e18,'dead'),(0x1e78,'synchronization_started_ms')]}
            state['dead']=bool(state['dead']);trace.append(dict(state=state,calls=self.calls))
        return trace

    def getter(self,base,multiplier):
        """完整执行 7A6D60，属性容器查询返回显式输入，原乘法和 CRT 全部保留。"""
        self.reset();self.protect(self.attributes+8,base);self.cpu.mem_write(self.attributes+0x10,struct.pack('<f',multiplier))
        return self.call(0x7a6d60,[],receiver=self.actor)

    def storage(self,value):
        """直接执行原 8FE040，输入为 CHR 已完成的单精度乘十结果。"""
        scaled=struct.unpack('<f',struct.pack('<f',struct.unpack('<f',struct.pack('<f',value))[0]*10))[0]
        bits=struct.unpack('<I',struct.pack('<f',scaled))[0]
        return self.call(0x8fe040,[bits])
