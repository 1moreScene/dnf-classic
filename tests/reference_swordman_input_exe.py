"""直接执行原上挑指令块及 4FC5B0，技能管理器和使用入口作为已独立验证的明确边界。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_EBP,UC_X86_REG_ECX,UC_X86_REG_EDI,UC_X86_REG_ESI,UC_X86_REG_ESP
from reference_action_control_exe import OriginalActionControl


class OriginalSwordmanInput(OriginalActionControl):
    """原 +333C 职业子状态与 +22B4 公共技能记录独立，后者不能代替上挑的重复输入门。"""
    def __init__(self):
        """仅替换外部技能接口；原向量参数、请求优先级和状态编号由机器码决定。"""
        super().__init__()
        getter=self.code+0x1a00;usage=self.code+0x1a40
        self.cpu.mem_write(getter,b'\xb8'+struct.pack('<I',self.skill)+b'\xc3');self.write_i(self.actor_table+0x760,getter)
        self.cpu.mem_write(usage,b'\xc2\x10\x00');self.write_i(self.actor_table+0x78c,usage)
        self.cpu.mem_write(0x56b360,b'\xc2\x08\x00');self.callbacks_input={0x56b360:'match',usage:'use'}
        for address in self.callbacks_input:self.cpu.hook_add(UC_HOOK_CODE,self.external_input,begin=address,end=address)

    def external_input(self,cpu,address,size,data):
        """检查原栈上的实参数量，尤其 +760 无参数和 +78C 三个选项，不依赖反编译猜测。"""
        stack=cpu.reg_read(UC_X86_REG_ESP);kind=self.callbacks_input[address]
        args=[self.read_i(stack+4+index*4) for index in range(2 if kind=='match' else 4)]
        if kind=='match':
            if args!=[46,0] or cpu.reg_read(UC_X86_REG_ECX)!=self.skill:raise ValueError('native UpperSlash match boundary')
            self.trace.append(['match',args[0]]);direction=self.case['direction']
            value=-1 if direction is None else ['Left','Right','Up','Down','Stopped'].index(direction)
        else:
            self.trace.append(['use',args[0],bool(args[1]),bool(args[2]),bool(args[3])]);value=int(self.case['allowed'])
        cpu.reg_write(UC_X86_REG_EAX,value&0xffffffff)

    def process_upper(self,case):
        """执行已确认的控制/暂停前置门后进入实际块，保持既有待发送请求及死亡保护。"""
        self.reset();self.case=case;self.trace=[];control=case['control'];queue=case['queue'];self.object_flags=queue['object_flags']
        self.protect(self.actor+0x1e20,control['state']);self.protect(self.actor+0x333c,case['attack_state'])
        self.write_i(self.actor+0x22b4,46 if case['attack_state']!=46 else -1)
        self.write_i(0x20c7060,int(control['controlling']));pending=queue['pending']
        self.cpu.mem_write(self.actor+0x480,bytes([queue['enabled'],bool(pending and pending['sent'])]))
        self.write_i(self.actor+0x484,-1 if pending is None else pending['state']);self.write_i(self.actor+0x498,0 if pending is None else pending['priority'])
        storage=self.allocate(64);arguments=[] if pending is None else pending['arguments']
        self.cpu.mem_write(self.actor+0x488,struct.pack('<4I',0,storage,storage+len(arguments)*4,storage+64))
        for index,value in enumerate(arguments):self.write_i(storage+index*4,value)
        frame=0x200e000;self.cpu.reg_write(UC_X86_REG_ESP,frame-0x800);self.cpu.reg_write(UC_X86_REG_EBP,frame)
        self.cpu.reg_write(UC_X86_REG_ESI,self.actor);self.cpu.reg_write(UC_X86_REG_EDI,0)
        if control['controlling'] and control['pause_kind']!=2:self.cpu.emu_start(0x78ff63,0x790063,count=100000)
        state=self.read_i(self.actor+0x484);pending=None
        if state!=-1:
            start=self.read_i(self.actor+0x48c);end=self.read_i(self.actor+0x490)
            pending=dict(state=state,arguments=[self.read_i(at) for at in range(start,end,4)],priority=self.read_i(self.actor+0x498),sent=bool(self.cpu.mem_read(self.actor+0x481,1)[0]))
        return dict(queue=dict(enabled=queue['enabled'],object_flags=self.object_flags,pending=pending),calls=self.trace)
