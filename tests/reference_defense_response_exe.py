"""执行原 4BCF50→579990→4DAB10→77D060；仅附加效果的虚回调是输入边界。"""
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ECX,UC_X86_REG_ESP
from reference_skill_exe import OriginalSkills


class OriginalDefenseResponse(OriginalSkills):
    """保留原保护字段、容器遍历、活动门、响应最大值和职业覆盖。"""
    def __init__(self):
        """连接实际附加效果虚表，不替换公共链的任何函数。"""
        super().__init__();self.table=0x20b7000
        for slot,kind,pop in [(0x68,'active',0),(0x2c,'defense',8)]:
            at=self.code+0x9000+slot;self.cpu.mem_write(at,b'\xc2'+struct.pack('<H',pop));self.write_i(self.table+slot,at)
            self.cpu.hook_add(UC_HOOK_CODE,self.callback,begin=at,end=at)

    def callback(self,cpu,address,size,data):
        """回调只施加用例声明的增量；原循环传递同一个百分比地址。"""
        index=self.instances[cpu.reg_read(UC_X86_REG_ECX)];effect=self.case['effects'][index]
        if address==self.code+0x9068:
            self.calls.append(['active',index]);value=effect['active']
        else:
            stack=cpu.reg_read(UC_X86_REG_ESP);percent=self.read_i(stack+4);attacker=self.read_i(stack+8)
            value=self.read_i(percent);self.calls.append(['defense',index,attacker,value]);self.write_i(percent,value+effect['addition']);value=effect['kind']
        cpu.reg_write(UC_X86_REG_EAX,int(value)&0xffffffff)

    def run(self,case):
        """同一原对象按真实入口查询，不用 Python 预算响应结果。"""
        self.reset();self.case=case;self.calls=[];self.instances={};self.protect(self.actor+0x211c,int(case['protected']))
        self.cpu.mem_write(self.actor+0x2de0,bytes([case['armor']]))
        guard=case['swordman']['guard_damage_percent'];self.cpu.mem_write(self.actor+0x3770,bytes([guard is not None]));self.write_i(self.actor+0x376c,guard or 0)
        for at,value in zip((0x37ac,0x3854),case['swordman']['super_armor']):self.cpu.mem_write(self.actor+at,bytes([value]))
        self.write_i(self.actor+0x484,case['state']);container=0x20b7100;self.write_i(self.actor+0x1b90,container)
        values=[]
        for index,effect in enumerate(case['effects']):
            at=0x20b8000+index*16 if effect else 0
            if at:self.write_i(at,self.table);self.instances[at]=index
            values.append(at)
        self.write_vector(container,values,4,self.write_i);percent=0x20b7200;self.write_i(percent,-999)
        kind=self.call(0x77d060,[percent,123],receiver=self.actor)
        return dict(response=dict(kind=kind,damage_percent=self.read_i(percent)),calls=self.calls)
