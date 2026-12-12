"""执行原完整 56B360 与原 561800、B472E0、56B2E0，不由测试公式决定命中结果。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ECX,UC_X86_REG_ESP
from reference_skill_commands_exe import OriginalSkillCommands
DIRECTIONS={'Left':0,'Right':1,'Up':2,'Down':3,'Stopped':4}


class OriginalSkillInput(OriginalSkillCommands):
    """只有设备设置、所有者方向及输出容器存储使用显式接口。"""
    def __init__(self):
        """公共检查器仍查询真实注册链表，输出绑定保留原十六字节结构。"""
        super().__init__();self.collection=0x20b6000;self.output=0x20b7000;self.keys=0x20b8000
        for slot,address,pop in ((0x668,self.code+0xa100,4),(0xcc,self.code+0xa140,0),(0x34,self.code+0xa180,0)):
            self.cpu.mem_write(address,b'\xc3' if not pop else b'\xc2'+struct.pack('<H',pop));self.write_i(self.actor_table+slot,address)
            self.cpu.hook_add(UC_HOOK_CODE,self.owner_query,begin=address,end=address)
        self.cpu.mem_write(self.code+0xa1c0,b'\xc2\x04\x00');self.write_i(self.checker_table+0xc,self.code+0xa1c0)
        self.cpu.hook_add(UC_HOOK_CODE,self.binding_query,begin=self.code+0xa1c0,end=self.code+0xa1c0)
        self.cpu.mem_write(0x5d3cc0,b'\xc2\x04\x00');self.cpu.hook_add(UC_HOOK_CODE,self.append_binding,begin=0x5d3cc0,end=0x5d3cc0)

    def owner_query(self,cpu,address,size,data):
        """返回方向/AI 上下文，不改变管理器的匹配、优惠或待触发状态。"""
        value=self.environment['input'] if address==self.code+0xa100 else self.environment['facing']
        cpu.reg_write(UC_X86_REG_EAX,int(self.environment['ai']) if address==self.code+0xa180 else DIRECTIONS[value])

    def binding_query(self,cpu,address,size,data):
        """原检查器 +C 按逻辑键取得当前设备绑定。"""
        index=self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4);cpu.reg_write(UC_X86_REG_EAX,self.keys+index*16)

    def append_binding(self,cpu,address,size,data):
        """仅为绑定输出向量提供存储；原函数决定何时清空、追加以及选取哪条绑定。"""
        target=cpu.reg_read(UC_X86_REG_ECX);pointer=self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4)
        start=self.read_i(target+4);end=self.read_i(target+8)
        if not start:start=self.allocate(512);end=start;self.write_i(target+4,start);self.write_i(target+12,start+512)
        self.cpu.mem_write(end,bytes(self.cpu.mem_read(pointer,16)));self.write_i(target+8,end+16)

    def write_binding(self,address,binding):
        """原设备绑定为三个整数及松键抑制字节。"""
        self.cpu.mem_write(address,struct.pack('<3iB3x',binding['kind'],binding['group'],binding['key'],binding['suppressed_until_release']))

    def read_bindings(self):
        """直接读取原消费者写入的实际绑定，保留重复项和顺序。"""
        values=[]
        for at in range(self.read_i(self.output+4),self.read_i(self.output+8),16):
            kind,group,key,suppressed=struct.unpack('<3iB3x',self.cpu.mem_read(at,16));values.append(dict(kind=kind,group=group,key=key,suppressed_until_release=bool(suppressed)))
        return values

    def run_input(self,case):
        """多次查询同一实例，待触发请求在真正的原函数中消费。"""
        self.reset();self.environment=case['environment'];self.cpu.mem_write(self.collection,bytes(64))
        for field,value in ((8,46),(0x328,int(case['enabled'])),(0x330,int(case['blocked'])),(0x3c8,int(case['advantage'])),(0x304,case['cool_reduction']),(0x30c,case['mp_reduction'])):self.protect(self.skill+field,value)
        self.protect(self.skill+0x508,99)
        self.write_vector(self.skill+0x398,case['commands'],44,self.write_command)
        sentinel=0x20b5000;self.write_i(self.checker+0x74,sentinel);previous=sentinel
        for at in range(self.read_i(self.skill+0x39c),self.read_i(self.skill+0x3a0),44):
            node=self.allocate(12);self.write_i(previous,node);self.write_i(node+4,previous);self.write_i(node+8,at);previous=node
        self.write_i(previous,sentinel);self.write_i(sentinel+4,previous)
        entries=case['collection']['entries'];start=self.allocate(max(4,len(entries)*4));self.write_i(self.collection,len(entries));self.write_i(self.collection+8,start);self.write_i(self.collection+12,start+len(entries)*4)
        for index,value in enumerate(entries):self.write_i(start+index*4,0 if value is None else self.skill if value==46 else self.skill+0x500)
        self.write_i(self.collection+0x1c,self.checker);self.write_i(self.collection+0x18,self.actor if self.environment['owner'] else 0);self.write_i(0x10dc134,self.actor if self.environment['local'] else 0)
        self.cpu.mem_write(self.collection+0x27,bytes(case['collection']['shortcuts_pressed']));self.cpu.mem_write(self.collection+0x33,bytes(case['collection']['extended_shortcuts_pressed']))
        self.write_i(self.collection+0x3c,-1 if case['collection']['pending_skill'] is None else case['collection']['pending_skill'])
        for index,value in self.environment['bindings'].items():self.write_binding(self.keys+int(index)*16,value)
        for address,bank in zip((0xfb5a90,0xfb5b50,0xfb5af0),self.environment['shortcuts']):
            for index,value in enumerate(bank):self.write_binding(address+index*16,value)
        output=case['output'];self.write_vector(self.output,[] if output is None else output,16,self.write_binding);trace=[]
        for query in case['queries']:
            direction=self.call(0x56b360,[query,0 if output is None else self.output],receiver=self.collection)
            advantage=bool(self.call(0x402180,[],receiver=self.skill+0x3c8));pending=self.read_i(self.collection+0x3c)
            trace.append(dict(direction=None if direction==-1 else next(key for key,value in DIRECTIONS.items() if value==direction),advantage=advantage,pending=None if pending==-1 else pending,output=None if output is None else self.read_bindings()))
        return trace
