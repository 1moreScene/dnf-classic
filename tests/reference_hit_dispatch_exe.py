"""完整运行原 4FAF50、方向/背击、恢复时钟及系统时钟随机；仅对象外部值与输出是接口。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ECX,UC_X86_REG_EBP,UC_X86_REG_ESP
from reference_hit_direction_exe import OriginalHitDirection


class OriginalHitDispatch(OriginalHitDirection):
    """所有判断、STUCK 插值、随机抽取与报文字段选择保持原机器码。"""
    def __init__(self):
        """普通/附属本体共用虚表；系统时间和目标 +3EC 是明确外部值。"""
        super().__init__();self.addresses={1:self.actor,2:self.target,3:0x20bc000,4:0x20bc800};self.identities={v:k for k,v in self.addresses.items()};self.contact=0x20bd000
        self.dispatch_callbacks={}
        for index,(slot,kind,pop) in enumerate([(0x1d4,'owner',0),(0x308,'allowed',4),(0x2b8,'character_owner',0),(0x1c8,'passive',0),(0x2c0,'prototype',0),(0x25c,'attacker_before',12),(0x260,'target_before',12),(0x40,'network_id',0),(0x44,'object_id',0)]):
            at=self.code+0xb000+index*0x20;self.cpu.mem_write(at,b'\xc3' if not pop else b'\xc2'+struct.pack('<H',pop));self.write_i(self.actor_table+slot,at)
            self.dispatch_callbacks[at]=kind;self.cpu.hook_add(UC_HOOK_CODE,self.dispatch_external,begin=at,end=at)
        self.write_i(self.actor_table+0x1b8,0x43e3c0);self.write_i(self.actor_table+0x318,0x43e500);self.write_i(self.actor_table+0x31c,0x43e530)
        at=self.code+0xb200;self.cpu.mem_write(at,b'\xdd\x05'+struct.pack('<I',0x20bb100)+b'\xc2\x04\x00');self.write_i(self.actor_table+0x3ec,at)
        self.cpu.mem_write(0x532820,b'\xd9\x05'+struct.pack('<I',0x20bb110)+b'\xc3')
        for address,kind,pop in [(0x441a70,'mode_a',4),(0x43fbb0,'mode_b',0)]:
            self.cpu.mem_write(address,b'\xc3' if not pop else b'\xc2'+struct.pack('<H',pop));self.dispatch_callbacks[address]=kind
            self.cpu.hook_add(UC_HOOK_CODE,self.dispatch_external,begin=address,end=address)
        self.cpu.mem_write(self.code+0xb240,b'\xc3');self.write_i(0xd015f8,self.code+0xb240);self.dispatch_callbacks[self.code+0xb240]='clock'
        self.cpu.hook_add(UC_HOOK_CODE,self.dispatch_external,begin=self.code+0xb240,end=self.code+0xb240)
        self.cpu.hook_add(UC_HOOK_CODE,self.record_stuck,begin=0x4ff260,end=0x4ff260);self.cpu.hook_add(UC_HOOK_CODE,self.capture_rate,begin=0x4fb16a,end=0x4fb16a)
        # 保留原消息对象的实际游标偏移和 4559C0/4559E0/455A40，不能由夹具假定字段宽度。
        writer=0x2200000;self.writer=writer;self.packet_buffer=0x2310000;self.cpu.mem_map(writer,0x120000)
        writer_table=0x20be100;dispatcher=0x20be200;dispatcher_table=0x20be300
        self.write_i(0x108c6e8,writer);self.write_i(writer,writer_table);self.write_i(0x114f928,dispatcher);self.write_i(dispatcher,dispatcher_table)
        for index,(table,slot,kind,pop) in enumerate([(writer_table,8,'begin',8),(dispatcher_table,0x44,'send',16)]):
            at=self.code+0xb300+index*0x20;self.cpu.mem_write(at,b'\xc2'+struct.pack('<H',pop));self.write_i(table+slot,at);self.dispatch_callbacks[at]=kind
            self.cpu.hook_add(UC_HOOK_CODE,self.dispatch_external,begin=at,end=at)
        for slot,address in [(0x20,0x4559c0),(0x24,0x4559e0),(0x34,0x455a40)]:self.write_i(writer_table+slot,address)

    def query_direction(self,cpu,address,size,data):
        """目标与攻击方的类型标记分开；背击内部仍执行原完整方向接口。"""
        if self.direction_callbacks[address]=='flags' and cpu.reg_read(UC_X86_REG_ECX)==self.target:
            mask=self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4);cpu.reg_write(UC_X86_REG_EAX,int(self.source['target_flags']&mask==mask));return
        super().query_direction(cpu,address,size,data)

    def record_stuck(self,cpu,address,size,data):
        """只记录原调用，时钟读取及保护值写入仍执行 4FF260。"""
        self.calls.append(['record_stuck',self.identities[cpu.reg_read(UC_X86_REG_ECX)]])

    def capture_rate(self,cpu,address,size,data):
        """读取原最终 FSTP 后的实际单精度概率。"""
        self.rate_bits=self.read_i(cpu.reg_read(UC_X86_REG_EBP)+8)&0xffffffff

    def dispatch_external(self,cpu,address,size,data):
        """只提供对象关系/模式/存储和显式前置回调，绝不在 Python 计算 STUCK 或随机结果。"""
        kind=self.dispatch_callbacks[address];stack=cpu.reg_read(UC_X86_REG_ESP);receiver=cpu.reg_read(UC_X86_REG_ECX);value=0;case=self.source
        argument=lambda index:self.read_i(stack+4+index*4)
        if kind=='owner':
            identity=self.identities[receiver];self.calls.append(['owner',identity]);value=self.actor if identity in (1,3) else self.target
        elif kind=='allowed':self.calls.append(['can_receive',2,1]);value=case['allowed']
        elif kind=='character_owner':value=self.actor if case['owner'] else 0
        elif kind=='passive':value=case['passive']
        elif kind=='prototype':value=0x20bb000 if case['prototype'] else 0
        elif kind in ('mode_a','mode_b'):value=case[kind]
        elif kind=='clock':value=case['ticks'][self.clock_calls];self.clock_calls+=1
        elif kind in ('attacker_before','target_before'):
            self.calls.append([kind,self.identities[receiver],self.identities[argument(0)],bool(argument(2)&255)])
            for at,delta in enumerate(case['deltas'][0 if kind=='attacker_before' else 1]):
                pointer=argument(1)+at*8;pool=self.pool[0]+self.read_i(pointer+4)*4;bits=(self.read_i(pool)^pool^self.key)&0xffffffff
                current=struct.unpack('<f',struct.pack('<I',bits))[0];new=struct.unpack('<I',struct.pack('<f',current+delta))[0];self.protect(pointer,new)
        elif kind in ('network_id','object_id'):value=case['identifiers'][self.identities[receiver]-1][0 if kind=='network_id' else 1]
        elif kind=='begin':
            if [argument(0),argument(1)]!=[19,2]:raise ValueError('native hit notification prefix')
            self.write_i(self.writer+0x100058,self.packet_buffer)
        elif kind=='send':
            if [argument(at) for at in range(4)]!=[1,-1,0,3]:raise ValueError('native hit dispatch routing')
            self.body=bytes(self.cpu.mem_read(self.packet_buffer,self.read_i(self.writer+0x100058)-self.packet_buffer))
            self.calls.append(['packet',list(self.body)])
        else:raise ValueError('unknown native hit interface '+kind)
        cpu.reg_write(UC_X86_REG_EAX,int(value)&0xffffffff)

    def run_dispatch(self,case):
        """从全函数入口执行，以原实际概率、STUCK 时钟、随机最终状态与正文作为期待值。"""
        self.reset();self.source=case;self.calls=[];self.clock_calls=0;self.rate_bits=None
        for address in self.addresses.values():self.write_i(address,self.actor_table)
        self.write_i(self.actor+0x3c4,case['direction']['hit_direction']);self.write_i(self.actor+0x408,case['count'])
        for field,value in ((0,case['damage_bits']),(8,case['absolute']),(0x1c,int(case['weapon'])),(0x108,struct.unpack('<I',struct.pack('<f',case['rate']))[0]),(0x110,int(case['increase']))):self.protect(self.attack+field,value)
        modifier=struct.unpack('<I',struct.pack('<f',case['attacker_modifier']))[0];self.protect(self.attributes+0x338,modifier);self.cpu.mem_write(0x20bb110,struct.pack('<I',modifier));self.cpu.mem_write(0x20bb100,struct.pack('<d',case['target_modifier']))
        self.write_i(self.target+0x438,case['hit_started']);self.write_i(self.target+0x43c,(self.actor if case['owner'] else 0) if case['same_previous'] else 0x123456)
        self.protect(self.target+0x1f24,case['stuck']['last_stuck_ms']);self.write_i(0x20c7020,case['actor_now']);self.write_i(0x10285e8,case['global_seed'])
        values=case['request']['contact']['origin']+case['request']['contact']['size']
        for at,value in enumerate(values):self.protect(self.contact+at*8,struct.unpack('<I',struct.pack('<f',value))[0])
        request=case['request'];self.call(0x4faf50,[0 if request['attacker'] is None else self.addresses[request['attacker']],0 if request['target'] is None else self.addresses[request['target']],self.contact,int(request['require_target_control']),int(request['check_stuck'])])
        sent=bool(self.calls and self.calls[-1][0]=='packet');stuck=bool(self.body[-3]) if sent else False
        return dict(sent=sent,stuck=stuck,rate_bits=self.rate_bits,stuck_state=dict(last_stuck_ms=self.call(0x402180,[],receiver=self.target+0x1f24)),global_seed=struct.unpack('<I',self.cpu.mem_read(0x10285e8,4))[0],clock_calls=self.clock_calls,calls=self.calls)
