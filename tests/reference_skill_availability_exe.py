"""执行原 4DC850、4DAB60、77D0D0 和 782170，允许位仍由原 5619D0 写入。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ESP
from reference_skill_exe import OriginalSkills


class OriginalSkillAvailability(OriginalSkills):
    """保留完整状态分派和管理器有序记录；只提供外部效果查询结果和技能实例地址。"""
    def __init__(self):
        """每个技能独立保留原保护整数和真实指令向量，不替换启用消费者。"""
        super().__init__();self.instances=0x2100000;self.cpu.mem_map(self.instances,0x40000)
        self.collection=0x20b0000
        self.cpu.mem_write(0x4a8e70,b'\xa1'+struct.pack('<I',0x20b0100)+b'\xc3')
        self.cpu.mem_write(0x781ed0,b'\xa1'+struct.pack('<I',0x20b0104)+b'\xc3')
        self.cpu.mem_write(0x77d710,b'\xa1'+struct.pack('<I',0x20b0108)+b'\xc3')
        for slot,address,pop in ((0x6a0,self.code+0xa000,4),(0x760,self.code+0xa040,0),(0x644,self.code+0xa080,0)):
            self.cpu.mem_write(address,b'\xc3' if not pop else b'\xc2'+struct.pack('<H',pop))
            self.write_i(self.actor_table+slot,address);self.cpu.hook_add(UC_HOOK_CODE,self.query,begin=address,end=address)
        self.write_i(self.actor_table+0x670,0x4de8e0)

    def query(self,cpu,address,size,data):
        """查找器不改变技能状态，等级和静态数据仍由原完整消费者读取。"""
        if address==self.code+0xa000:
            index=self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4)
            cpu.reg_write(UC_X86_REG_EAX,self.instances+index*0x400 if 0<=index<222 else 0)
        elif address==self.code+0xa040:cpu.reg_write(UC_X86_REG_EAX,self.collection)
        else:cpu.reg_write(UC_X86_REG_EAX,self.weapon_kind)

    def protected_value(self,address):
        """从原机器码已经写入的第一份保护池读取结果，避免为快照额外执行控制器。"""
        at=self.pool[0]+self.read_i(address+4)*4
        value=(self.read_i(at)&0xffffffff)^at^self.key
        return value if value<0x80000000 else value-0x100000000

    def run_availability(self,case):
        """从函数入口完整执行；效果生命周期留作显式上下文，不伪装成此次验证范围。"""
        self.reset();self.cpu.mem_write(self.instances,bytes(0x40000));state=case['state'];job=case['job']
        self.weapon_kind=0 if job is None else job['weapon_kind']
        for at,value in ((0x20b0100,state['controlling']),(0x20b0104,False if job is None else job['skill_62_ready']),(0x20b0108,False if job is None else job['air_attack_override_active'])):self.write_i(at,int(value))
        self.write_i(self.actor_table+0x798,0x4dab60 if job is None else 0x77d0d0)
        for field,key in ((0x1e20,'state'),(0x1fd4,'damage_phase'),(0x203c,'jump_phase'),(0x2044,'jump_attack_count'),(0x204c,'jump_attack_limit'),(0x20a8,'jump_mode'),(0x2cf0,'casting_phase'),(0x2cfc,'casting_skill')):self.protect(self.actor+field,state[key])
        self.write_i(self.actor+0x2cf8,state['casting_style']);self.cpu.mem_write(self.actor+0x2c7f,bytes([state['skill_input_allowed']]))
        self.cpu.mem_write(self.actor+0x2cec,bytes([state['cancel_requested']]))
        if job is not None:
            for field,key in ((0x3804,'momentary_slash_phase'),(0x3494,'stand_alone_wave_phase'),(0x3604,'illusion_slash_phase'),(0x3bb8,'moonlight_slash_phase')):self.write_i(self.actor+field,job[key])
        for source in case['skills']:
            index=source['index'];at=self.instances+index*0x400
            self.write_i(self.actor+0x268c+index*4,at)
            for field,value in ((8,index),(0x328,int(source['enabled'])),(0x330,int(source['blocked'])),(0x31c,source['level'])):self.protect(at+field,value)
            self.write_vector(at+0x22c,source['static_data'],8,self.protect)
            command=self.allocate(44);self.cpu.mem_write(command,bytes(44));self.cpu.mem_write(command+40,bytes([source['command_enabled']]))
            self.cpu.mem_write(at+0x398,struct.pack('<4I',0,command,command+44,command+44))
        pointers=[0 if index is None else self.instances+index*0x400 for index in case['entries']]
        self.write_i(self.collection,len(pointers));start=self.allocate(max(4,len(pointers)*4))
        for index,pointer in enumerate(pointers):self.write_i(start+index*4,pointer)
        self.write_i(self.collection+8,start);self.write_i(self.collection+12,start+len(pointers)*4)
        offsets=[0x2304,0x2330,0x235c,0x2388,0x23e0,0x240c,0x23b4]
        for offset,value in zip(offsets,case['basic']):self.cpu.mem_write(self.actor+offset,bytes([value]))
        if case['cancel'] is None:self.call(0x4dc850 if job is None else 0x782170,[],receiver=self.actor)
        else:self.call(0x4dab60 if job is None else 0x77d0d0,[int(case['cancel'])],receiver=self.actor)
        result=[]
        for source in sorted(case['skills'],key=lambda item:item['index']):
            index=source['index'];at=self.instances+index*0x400;command=self.read_i(at+0x39c)
            result.append([index,bool(self.protected_value(at+0x328)),bool(self.cpu.mem_read(command+40,1)[0])])
        return dict(skills=result,basic=[bool(self.cpu.mem_read(self.actor+offset,1)[0]) for offset in offsets],cancel_requested=bool(self.cpu.mem_read(self.actor+0x2cec,1)[0]))
