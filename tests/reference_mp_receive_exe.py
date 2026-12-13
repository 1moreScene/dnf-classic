"""执行原 943D2A..943DAD 接收分支及完整 4BF320，只有报文读取和场景对象查询为外部边界。"""
from __future__ import annotations

import copy
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_ESI, UC_X86_REG_ESP
from reference_mp_exe import OriginalMp


class OriginalMpReceive(OriginalMp):
    """保留原读取宽度、对象查找门、实际写入和同步标记生命周期。"""

    def __init__(self):
        """接收器使用明确的场景和对象身份，不替换原 MP 实际写入。"""
        self.receive_callbacks={}
        super().__init__()
        self.network=0x6000000
        self.cpu.mem_map(self.network,0x200000)
        self.network_table=0x20b4000
        self.write_i(self.network,self.network_table)
        for index,(slot,kind,pop) in enumerate([(0x54,'word',4),(0x5c,'dword',4)]):
            address=self.code+0x6800+index*0x40
            self.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop))
            self.write_i(self.network_table+slot,address)
            self.receive_callbacks[address]=kind
            self.cpu.hook_add(UC_HOOK_CODE,self.external,begin=address,end=address)
        for address,kind,pop in [(0x51cc50,'find',8),(0xc5ba03,'cast',0)]:
            self.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop))
            self.receive_callbacks[address]=kind
            self.cpu.hook_add(UC_HOOK_CODE,self.external,begin=address,end=address)
        self.cpu.hook_add(UC_HOOK_CODE,self.assignment,begin=0x4bf320,end=0x4bf320)
        self.cpu.hook_add(UC_HOOK_CODE,self.stop_cleanup,begin=0x946ae0,end=0x946ae0)

    def assignment(self,cpu,address,size,data):
        """观察原接收分支实际到达 +418，不用返回整数猜测是否完成写入。"""
        self.handled=True

    def stop_cleanup(self,cpu,address,size,data):
        """对象不存在时在原统一清理入口停止，避免执行不属于本用例的分派函数尾部。"""
        cpu.emu_stop()

    def external(self,cpu,address,size,data):
        """读取原声明字段，校验原查找参数，其余 MP 保护接口沿用完整函数参考。"""
        if address not in self.receive_callbacks:
            return super().external(cpu,address,size,data)
        kind=self.receive_callbacks[address]
        stack=cpu.reg_read(UC_X86_REG_ESP)
        value=0
        if kind in ['word','dword']:
            width=2 if kind=='word' else 4
            target=self.read_i(stack+4)
            cpu.mem_write(target,self.body[self.position:self.position+width])
            self.position+=width
            value=1
        elif kind=='find':
            identity=[self.read_i(stack+4),self.read_i(stack+8)]
            if identity!=self.packet['identity']:
                raise ValueError('native MP object lookup identity differs')
            value=self.actor if identity==self.identity else 0
        elif kind=='cast':
            value=self.read_i(stack+4)
        cpu.reg_write(UC_X86_REG_EAX,value&0xffffffff)

    def receive(self,case):
        """从原 case 0D 起点读取有效正文，接收始终调用 assign(value,true)，不走请求门。"""
        self.reset()
        self.environment=copy.deepcopy(case['environment'])
        self.max_index=0;self.clock_index=0;self.calls=[];self.sent_bodies=[];self.handled=False
        self.packet=case['packet'];self.identity=case['identity'];self.position=0
        self.body=struct.pack('<HHi',*self.packet['identity'],self.packet['value'])
        self.write_i(self.network+0x10a060,0x20b6000)
        self.write_i(0x20b6090,0x20b7000)
        for field,key in [(0x1aec,'value'),(0x1e80,'synchronization_started_ms'),(0x21c8,'decrease_block_limit_ms')]:
            self.protect(self.actor+field,case['state'][key])
        frame=0x200e000
        self.cpu.mem_write(frame-0x200,bytes(0x400))
        for register,value in [(UC_X86_REG_EBP,frame),(UC_X86_REG_ESP,0x200d000),(UC_X86_REG_ESI,self.network),(UC_X86_REG_EBX,0)]:
            self.cpu.reg_write(register,value)
        self.cpu.emu_start(0x943d2a,0x943dae,count=100000)
        state={key:self.call(0x402180,[],receiver=self.actor+field) for field,key in [(0x1aec,'value'),(0x1e80,'synchronization_started_ms'),(0x21c8,'decrease_block_limit_ms')]}
        if self.position!=8:
            raise ValueError('native MP receiver did not consume eight bytes')
        return dict(state=state,calls=self.calls,handled=self.handled)
