"""原控制端 MP 请求与实际写入全函数比较，只提供设备对象、时钟和通知接口。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ECX,UC_X86_REG_ESP,UC_X86_REG_ESI
from reference_skill_exe import OriginalSkills


class OriginalMp(OriginalSkills):
    """保留原 MP 保护值写入、钳制、同步标记和所有短路；不执行网络或系统时钟。"""
    def __init__(self):
        """原 +418 与 +41C 指向实际方法，其它 getter 提供明确对象上下文。"""
        super().__init__();self.writer=0x20b0000;self.writer_table=0x20b1000;self.dispatcher=0x20b2000;self.dispatcher_table=0x20b3000
        self.cpu.mem_write(self.code+0x6000,bytes.fromhex('8bc1 c3'));self.write_i(self.actor_table+0x16c,self.code+0x6000)
        self.write_i(self.actor_table+0x414,0x4bec30);self.write_i(self.actor_table+0x418,0x4bf320);self.write_i(self.actor_table+0x41c,0x7a6da0)
        self.callbacks={}
        for index,(slot,kind,pop) in enumerate([(0x400,'dead',0),(0x420,'maximum',0),(0x40,'network_id',0),(0x44,'object_id',0)]):
            address=self.code+0x6040+index*0x40;self.cpu.mem_write(address,b'\xc3');self.write_i(self.actor_table+slot,address)
            self.callbacks[address]=kind;self.cpu.hook_add(UC_HOOK_CODE,self.external,begin=address,end=address)
        for address,kind in [(0xbc3b60,'timer_active'),(0xbc3b90,'clock')]:
            self.cpu.mem_write(address,b'\xc3');self.callbacks[address]=kind;self.cpu.hook_add(UC_HOOK_CODE,self.external,begin=address,end=address)
        self.cpu.hook_add(UC_HOOK_CODE,self.controlled,begin=0x4a8e70,end=0x4a8e70)
        self.write_i(0x108c6e8,self.writer);self.write_i(self.writer,self.writer_table)
        self.write_i(0x114f928,self.dispatcher);self.write_i(self.dispatcher,self.dispatcher_table)
        for index,(table,slot,kind,pop) in enumerate([(self.writer_table,8,'begin',8),(self.writer_table,0x24,'identifier',4),(self.writer_table,0x2c,'mp_value',4),(self.dispatcher_table,0x44,'send',16)]):
            address=self.code+0x6200+index*0x40;self.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop));self.write_i(table+slot,address)
            self.callbacks[address]=kind;self.cpu.hook_add(UC_HOOK_CODE,self.external,begin=address,end=address)

    def controlled(self,cpu,address,size,data):
        """控制权由原 getter 与全局对象比较，回调只记录真实调用位置。"""
        self.calls.append(['controlled'])

    def external(self,cpu,address,size,data):
        """提供当前环境，每个查询与通知保留原先后；通知后的状态变化用于验证再次读取。"""
        kind=self.callbacks[address];stack=cpu.reg_read(UC_X86_REG_ESP);receiver=cpu.reg_read(UC_X86_REG_ECX);environment=self.environment;value=0
        if kind=='dead':self.calls.append(['dead']);value=environment['dead']
        elif kind=='maximum':
            self.calls.append(['maximum']);values=environment['maximum_mp'];value=values[min(self.max_index,len(values)-1)];self.max_index+=1
        elif kind=='network_id':value=environment.get('identity',[123,456])[0]
        elif kind=='object_id':value=environment.get('identity',[123,456])[1]
        elif kind=='timer_active':
            if receiver!=self.actor+0x21a0:raise ValueError('unexpected native MP timer')
            self.calls.append(['timer_active']);value=environment['timer_active']
        elif kind=='clock':
            if receiver==self.actor+0x20:self.calls.append(['actor_elapsed']);value=environment['actor_elapsed_ms']
            elif receiver==self.actor+0x21a0:
                self.calls.append(['timer_elapsed']);values=environment['timer_elapsed_ms'];value=values[min(self.clock_index,len(values)-1)];self.clock_index+=1
            else:raise ValueError('unexpected native MP clock')
        elif kind=='begin':
            if [self.read_i(stack+at) for at in (4,8)]!=[13,1]:raise ValueError('native MP notification prefix differs')
            self.packet_identifiers=[]
            self.packet_body=bytearray()
        elif kind=='identifier':
            self.packet_identifiers.append(self.read_i(stack+4))
            self.packet_body.extend(struct.pack('<H',self.read_i(stack+4)&0xffff))
        elif kind=='mp_value':
            self.packet_mp=self.read_i(stack+4)
            self.packet_body.extend(struct.pack('<I',self.packet_mp&0xffffffff))
        elif kind=='send':
            if self.packet_identifiers!=environment.get('identity',[123,456]):raise ValueError('native MP sender identifiers differ')
            if [self.read_i(stack+at) for at in (4,8,12,16)]!=[0,-1,self.actor,3]:raise ValueError('native MP dispatch arguments differ')
            self.calls.append(['send',self.packet_mp])
            self.sent_bodies.append(list(self.packet_body))
            if environment['timer_active_after_send'] is not None:environment['timer_active']=environment['timer_active_after_send']
        else:raise ValueError('unknown native MP consumer')
        cpu.reg_write(UC_X86_REG_EAX,int(value)&0xffffffff)

    def run(self,case):
        """按序执行两原入口，不依据 Rust 返回值决定存储或通知。"""
        import copy
        self.reset();self.environment=copy.deepcopy(case['environment']);self.max_index=0;self.clock_index=0;self.sent_bodies=[]
        self.write_i(0x10dc134,self.actor if self.environment['controlled'] else 0)
        for field,key in [(0x1aec,'value'),(0x1e80,'synchronization_started_ms'),(0x21c8,'decrease_block_limit_ms')]:self.protect(self.actor+field,case['state'][key])
        trace=[]
        for operation in case['operations']:
            self.calls=[]
            if operation['kind']=='request':self.call(0x4bec30,[operation['value'],int(operation['immediate'])],receiver=self.actor)
            elif operation['kind']=='assign':self.call(0x4bf320,[operation['value'],int(operation['reset_synchronization'])],receiver=self.actor)
            else:
                self.environment['actor_elapsed_ms']=operation['now_ms']
                self.cpu.reg_write(UC_X86_REG_ESP,0x200f000)
                self.cpu.reg_write(UC_X86_REG_ESI,self.actor)
                self.cpu.emu_start(0x4cc05c,0x4cc0a0,count=100000)
            state={key:self.call(0x402180,[],receiver=self.actor+field) for field,key in [(0x1aec,'value'),(0x1e80,'synchronization_started_ms'),(0x21c8,'decrease_block_limit_ms')]}
            trace.append(dict(state=state,calls=self.calls))
        return trace
