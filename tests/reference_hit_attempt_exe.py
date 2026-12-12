"""执行原完整 4FED50 及原历史、计时、结果构造/复制，外部关系/几何/通知为显式接口。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ECX,UC_X86_REG_ESP
from reference_hit_history_exe import OriginalHitHistory


class OriginalHitAttempt(OriginalHitHistory):
    """保留所有资格分支与实际副作用，不将 Rust 的通过/拒绝结果作为原接口输入。"""
    def __init__(self):
        """只替换外部对象接口及关系、通知消费；控制权仍执行原 4A8E70。"""
        super().__init__();self.output_contact=0x20b3000
        self.cpu.mem_write(self.code+0x41c0,bytes.fromhex('8b8184040000 c3'))
        self.write_i(self.actor_table+0x16c,self.code+0x41c0)
        for index,(slot,kind,pop) in enumerate([(0x24c,'geometry',8),(0x32c,'defense',8),(0x2b4,'owner',0)]):
            address=self.code+0x4200+index*0x40;self.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop));self.write_i(self.actor_table+slot,address)
            self.callbacks=getattr(self,'callbacks',{});self.callbacks[address]=kind
            self.cpu.hook_add(UC_HOOK_CODE,self.external,begin=address,end=address)
        for address,kind in [(0x4fb700,'enemy'),(0x4faf50,'dispatch')]:
            self.cpu.mem_write(address,b'\xc2\x04\x00' if kind=='enemy' else b'\xc3');self.callbacks[address]=kind
            self.cpu.hook_add(UC_HOOK_CODE,self.external,begin=address,end=address)
        self.cpu.hook_add(UC_HOOK_CODE,self.controlled,begin=0x4a8e70,end=0x4a8e70)
        self.cpu.hook_add(UC_HOOK_CODE,self.copied,begin=0x4c4290,end=0x4c4290)

    def controlled(self,cpu,address,size,data):
        """只记录原控制权函数收到的实际对象；原 getter 和比较仍执行。"""
        self.calls.append(['controlled',self.identities[cpu.reg_read(UC_X86_REG_ECX)]])

    def copied(self,cpu,address,size,data):
        """几何输出是否被写入由原分支决定，复制本身仍走原保护值指令。"""
        self.contact_copied=True

    def read_contact(self,address):
        """在回调内读取原双副本池，避免重入模拟 CPU；只转换已有实际字段位模式。"""
        values=[]
        for field in range(0,48,8):
            index=self.read_i(address+field+4);at=self.pool[0]+index*4
            bits=(self.read_i(at)^at^self.key)&0xffffffff
            values.append(struct.unpack('<f',struct.pack('<I',bits))[0])
        return dict(origin=values[:3],size=values[3:])

    def external(self,cpu,address,size,data):
        """提供已声明对象资料，记录原真正调用的顺序与通知参数；不替换资格或历史逻辑。"""
        stack=cpu.reg_read(UC_X86_REG_ESP);receiver=cpu.reg_read(UC_X86_REG_ECX);kind=self.callbacks[address]
        if kind=='owner':
            identity=self.identities[receiver];self.calls.append(['owner',identity]);value=self.environment['attack_owners'][str(identity)]
        elif kind=='enemy':
            attacker=self.identities[receiver];target=self.identities[self.read_i(stack+4)];self.calls.append(['enemy',attacker,target])
            values=self.environment['enemy_results'];value=values[min(self.enemy_index,len(values)-1)];self.enemy_index+=1
        elif kind=='geometry':
            attacker=self.identities[receiver];target=self.identities[self.read_i(stack+4)];self.calls.append(['geometry',attacker,target])
            contact=self.environment['contact'];value=int(contact is not None)
            if contact is not None:
                destination=self.read_i(stack+8)
                for field,number in enumerate(contact['origin']+contact['size']):self.protect(destination+field*8,struct.unpack('<I',struct.pack('<f',number))[0])
        elif kind=='defense':
            target=self.identities[receiver];percent=self.read_i(self.read_i(stack+4));attacker=self.identities[self.read_i(stack+8)]
            self.calls.append(['defense',target,attacker,percent]);value=self.environment['defense_type']
        elif kind=='dispatch':
            attacker=self.identities[self.read_i(stack+4)];target=self.identities[self.read_i(stack+8)]
            self.calls.append(['dispatch',attacker,target,self.read_contact(self.read_i(stack+12)),bool(self.read_i(stack+16)),bool(self.read_i(stack+20))]);return
        else:raise ValueError('unexpected native external consumer')
        cpu.reg_write(UC_X86_REG_EAX,int(value)&0xffffffff)

    def run(self,case):
        """同一历史跨多个原全函数尝试；输出同时包含返回、几何、接口和原容器实际值。"""
        self.initialize(case);self.environment=case['environment'];self.enemy_index=0
        self.write_i(0x10dc134,0x20b7000)
        for identity,address in self.addresses.items():
            self.write_i(address+0x484,0x20b7000 if identity in self.environment['controlled'] else 0)
            self.cpu.mem_write(address+0x424,bytes([identity in self.environment['bypass_friend_filter']]))
            for field,key in [(0x258,'attack_myself'),(0x260,'attack_friend'),(0x268,'attack_enemy')]:self.protect(address+field,int(case['permissions'][key]))
        trace=[]
        for request in case['requests']:
            self.calls=[];self.contact_copied=False;attacker=self.addresses[request['attacker']];target=self.addresses[request['target']]
            self.write_i(attacker+0x3ac,request['collision_mode']);self.write_i(0x20c7020,request['now_ms'])
            self.call(0x46ff00,[],receiver=self.output_contact)
            value=self.call(0x4fed50,[target,int(request['execute']),self.output_contact if request['copy_contact'] else 0],receiver=attacker)
            trace.append(dict(outcome=dict(hit=bool(value&255),contact=self.read_contact(self.output_contact) if self.contact_copied else None),objects=self.snapshot(),calls=self.calls))
        return trace
