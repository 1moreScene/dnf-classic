"""执行原公共后跳块、7A8050 状态允许和 4FC5B0；不以 Rust 分支生成期待值。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP
from reference_action_control_exe import OriginalActionControl
from test_character_action_control import fixture


class OriginalBackStep(OriginalActionControl):
    """只替代已独立验证的技能管理器、消耗与静态数据接口。"""
    def __init__(self):
        """保留原允许状态查询、向量构造及优先级请求，明确虚接口清栈约定。"""
        super().__init__()
        getter=self.code+0x1a00; use=self.code+0x1a40; data_getter=self.code+0x1a80
        self.cpu.mem_write(getter,b'\xb8'+struct.pack('<I',self.skill)+b'\xc3')
        self.cpu.mem_write(data_getter,b'\xb8'+struct.pack('<I',self.skill)+b'\xc2\x04\x00')
        self.cpu.mem_write(use,b'\xc2\x10\x00')
        self.write_i(self.actor_table+0x79c,0x7a8050)
        self.write_i(self.actor_table+0x760,getter)
        self.write_i(self.actor_table+0x78c,use)
        self.write_i(self.actor_table+0x6a0,data_getter)
        for address, name in [(0x56b360,'match'),(use,'use'),(0x562570,'static')]:
            if name!='use':self.cpu.mem_write(address,b'\xc2\x08\x00')
            self.cpu.hook_add(UC_HOOK_CODE,self.external,name,begin=address,end=address)

    def external(self,cpu,address,size,kind):
        """记录机器码实际调用及参数；接口返回值为显式测试条件。"""
        stack=cpu.reg_read(UC_X86_REG_ESP)
        if kind=='match':
            self.assert_arguments(stack,[169,0]); self.trace.append(['match',169])
            value=-1 if self.case['direction'] is None else ['Left','Right','Up','Down','Stopped'].index(self.case['direction'])
        elif kind=='use':
            self.assert_arguments(stack,[169,1,1,1]);self.trace.append(['use',169,True,True,True]);value=int(self.case['allowed'])
        else:
            self.assert_arguments(stack,[0,self.actor]);self.trace.append(['static',169,0]);value=self.case['power']
        cpu.reg_write(UC_X86_REG_EAX,value&0xffffffff)

    def assert_arguments(self,stack,expected):
        """原参数不符时停止，避免把反编译器猜测静默变为模拟契约。"""
        actual=[self.read_i(stack+4+index*4) for index in range(len(expected))]
        if actual!=expected:raise ValueError((actual,expected))

    def process_back_step(self,case):
        """公共控制/暂停前置门后，执行原后跳整块到 4EE1CB。"""
        setup=fixture();setup['control']['state']=255;setup['queue']=case['queue'];super().process(setup)
        self.case=case;self.trace=[];control=case['control'];self.protect(self.actor+0x1e20,control['state'])
        frame=0x200e000
        for register,value in [(UC_X86_REG_ESP,frame-0x800),(UC_X86_REG_EBP,frame),(UC_X86_REG_ESI,self.actor),(UC_X86_REG_EDI,0)]:self.cpu.reg_write(register,value)
        if control['controlling'] and control['pause_kind']!=2:self.cpu.emu_start(0x4ee09b,0x4ee1cb,count=100000)
        state=self.read_i(self.actor+0x484);pending=None
        if state!=-1:
            begin,end=self.read_i(self.actor+0x48c),self.read_i(self.actor+0x490)
            pending=dict(state=state,arguments=[self.read_i(at) for at in range(begin,end,4)],priority=self.read_i(self.actor+0x498),sent=bool(self.cpu.mem_read(self.actor+0x481,1)[0]))
        return dict(queue=dict(enabled=case['queue']['enabled'],object_flags=self.object_flags,pending=pending),calls=self.trace)
