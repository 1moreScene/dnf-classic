"""执行原 4BE060 和基础写入器；只提供控制权、时钟、身份与发送器外部接口。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP
from reference_hp_exe import OriginalHp


class OriginalHpRequest(OriginalHp):
    """请求门、差值、浮点比较、同步字段和赋值均保留原机器码。"""
    def __init__(self):
        """注册原两层对象通知的真正调用边界，不替换 HP 请求函数。"""
        super().__init__()
        self.writer=0x20b7000;self.writer_table=0x20b7100
        self.dispatcher=0x20b7200;self.dispatcher_table=0x20b7300
        self.write_i(0x108c6e8,self.writer);self.write_i(self.writer,self.writer_table)
        self.write_i(0x114f928,self.dispatcher);self.write_i(self.dispatcher,self.dispatcher_table)
        self.request_callbacks={}
        for index,(table,slot,kind,pop) in enumerate([
            (self.writer_table,8,'begin',8),(self.writer_table,0x24,'word',4),
            (self.writer_table,0x2c,'dword',4),(self.dispatcher_table,0x44,'send',16)]):
            address=self.code+0x7400+index*0x20
            self.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop));self.write_i(table+slot,address)
            self.request_callbacks[address]=kind;self.cpu.hook_add(UC_HOOK_CODE,self.send,begin=address,end=address)
        self.write_i(self.actor_table+0x40,self.code+0x7500)
        self.cpu.mem_write(self.code+0x7500,b'\xb8'+struct.pack('<I',37)+b'\xc3')
        self.write_i(self.actor_table+0x44,self.code+0x7520)
        self.cpu.mem_write(self.code+0x7520,b'\xb8'+struct.pack('<I',501)+b'\xc3')
        self.write_i(self.actor_table+0x410,0x4c3a30)
        self.cpu.mem_write(0x4a8e70,b'\xc3')
        self.cpu.hook_add(UC_HOOK_CODE,self.controlled,begin=0x4a8e70,end=0x4a8e70)
        self.cpu.hook_add(UC_HOOK_CODE,self.overkill,begin=0x4c4a00,end=0x4c4a00)

    def controlled(self,cpu,address,size,data):
        """控制权是显式外部 getter，跨次用例不重写已有执行缓存的代码。"""
        cpu.reg_write(UC_X86_REG_EAX,int(self.environment['controlling']))

    def overkill(self,cpu,address,size,data):
        """原函数继续写入独立保护字段，夹具只观察是否被调用。"""
        self.calls.append(['fatal_overkill'])

    def send(self,cpu,address,size,data):
        """读取真正传给原写入器和场景派发器的参数，检查通知先于赋值。"""
        stack=cpu.reg_read(UC_X86_REG_ESP);kind=self.request_callbacks[address]
        if kind=='begin':
            assert [self.read_i(stack+i) for i in [4,8]]==[0xc,1];self.fields=[]
        elif kind in ['word','dword']:self.fields.append(self.read_i(stack+4))
        else:
            assert [self.read_i(stack+i) for i in [4,8,12,16]]==[1,-1,self.actor,3]
            self.calls.append(['synchronize',*self.fields])
        cpu.reg_write(UC_X86_REG_EAX,0)

    def request(self,case):
        """连续调用原请求，不把 Rust 结果作为原对象的下一步输入。"""
        self.reset();self.environment=case['environment'];self.max_index=0
        self.write_i(self.actor+0x1db0,self.equipment)
        self.write_i(0x108bdd8,0x20b6000);self.protect(0x20b6018,0)
        self.cpu.mem_write(self.actor+0x2124,bytes([self.environment['overkill_eligible']]))
        self.protect(self.actor+0x2114,0);self.write_i(0x20c7020,self.environment['now_ms'])
        for field,key in [(0x1ae4,'value'),(0x1e18,'dead'),(0x1e78,'synchronization_started_ms')]:self.protect(self.actor+field,int(case['state'][key]))
        self.call_dead=case['state']['dead'];trace=[]
        for operation in case['operations']:
            self.calls=[];accepted=self.environment['controlling'] and not self.call_dead
            self.call(0x4be060,[operation['value'],int(operation['immediate']),0],receiver=self.actor)
            state={key:self.call(0x402180,[],receiver=self.actor+field) for field,key in [(0x1ae4,'value'),(0x1e18,'dead'),(0x1e78,'synchronization_started_ms')]}
            state['dead']=bool(state['dead']);trace.append(dict(accepted=accepted,state=state,calls=self.calls))
        return trace
