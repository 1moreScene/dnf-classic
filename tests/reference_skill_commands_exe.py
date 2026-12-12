"""执行原技能命令安装块、5619D0 和 561800；查询仍调用原 B472E0。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_EBP,UC_X86_REG_ESI,UC_X86_REG_ESP
from reference_attack_info_exe import OriginalAttackInfo

TRIGGERS=['DOWN','DOWN_ONCE','UP','UP_ONCE']


class OriginalSkillCommands(OriginalAttackInfo):
    """保留真实 KeyCommand/vector 布局、保护字段和原反转/复制/启用/匹配指令。"""
    def __init__(self):
        """公共检查器仅用其原指令查询接口，无窗口或操作系统输入。"""
        super().__init__();self.checker=0x20b3000;self.checker_table=0x20b4000
        self.write_i(self.checker,self.checker_table);self.write_i(self.checker_table+0x48,0xb472e0)
        self.cpu.mem_write(self.code+0x9000,b'\xc2\x0c\x00');self.write_i(0xd01168,self.code+0x9000)
        self.cpu.hook_add(UC_HOOK_CODE,self.heap_allocate,begin=self.code+0x9000,end=self.code+0x9000)

    def heap_allocate(self,cpu,address,size,data):
        """只替换原 CRT 调用的 HeapAlloc 存储，不运行操作系统堆，向量复制与插入仍执行原代码。"""
        count=self.read_i(cpu.reg_read(UC_X86_REG_ESP)+12)
        if not 0<count<=65536:raise ValueError('native skill-command allocation size')
        cpu.reg_write(UC_X86_REG_EAX,self.allocate(count))

    def write_command(self,address,command):
        """原二十四字节按键组和四十四字节完整指令的实际布局。"""
        def unit(at,source):
            """复制组的整数键、持续时间和间隔，不改变方向。"""
            self.write_vector(at,source['keys'],4,self.write_i);self.write_i(at+16,source['hold_ms']);self.write_i(at+20,source['interval_ms'])
        self.write_vector(address,command['units'],24,unit);self.write_vector(address+16,command['required_held_keys'],4,self.write_i)
        self.write_i(address+32,TRIGGERS.index(command['trigger']));self.write_i(address+36,command['state']);self.cpu.mem_write(address+40,bytes([command['enabled']]))

    def snapshot_command(self,address):
        """读取原实际组、前置键和状态，不按输入反向构造输出。"""
        def integers(vector):
            """读取实际整数向量。"""
            return [self.read_i(at) for at in range(self.read_i(vector+4),self.read_i(vector+8),4)]
        return dict(units=[dict(keys=integers(at),hold_ms=self.read_i(at+16),interval_ms=self.read_i(at+20))
                           for at in range(self.read_i(address+4),self.read_i(address+8),24)],
                    required_held_keys=integers(address+16),trigger=TRIGGERS[self.read_i(address+32)],state=self.read_i(address+36),enabled=bool(self.cpu.mem_read(address+40,1)[0]))

    def installed_commands(self,command):
        """执行原首次安装的整个分支，包含反转、原声明在表首插入和方向标记。"""
        self.reset();frame=0x200e000;self.cpu.mem_write(frame-0x400,bytes(0x400));self.write_i(frame-0x10,self.skill);self.cpu.mem_write(frame-0x11,b'\x01')
        self.write_command(frame-0x168,command)
        self.cpu.reg_write(UC_X86_REG_EBP,frame);self.cpu.reg_write(UC_X86_REG_ESP,frame-0x400);self.cpu.reg_write(UC_X86_REG_ESI,self.skill)
        self.cpu.emu_start(0x5650d4,0x565310,count=1000000)
        start=self.read_i(self.skill+0x39c);end=self.read_i(self.skill+0x3a0)
        return [self.snapshot_command(at) for at in range(start,end,44)]

    def run_skill_commands(self,case):
        """同一实例交错改变允许状态与查询；重复设置保留原先未刷新的指令标记。"""
        self.reset();self.protect(self.skill+0x328,int(case['enabled']));self.protect(self.skill+0x330,int(case['blocked']));self.protect(self.skill+0x3c8,int(case['advantage']))
        self.write_vector(self.skill+0x398,case['commands'],44,self.write_command);trace=[]
        sentinel=0x20b5000;self.write_i(self.checker+0x74,sentinel);previous=sentinel
        for at in range(self.read_i(self.skill+0x39c),self.read_i(self.skill+0x3a0),44):
            node=self.allocate(12);self.write_i(previous,node);self.write_i(node+4,previous);self.write_i(node+8,at);previous=node
        self.write_i(previous,sentinel);self.write_i(sentinel+4,previous)
        for operation in case['operations']:
            matched=None
            if operation['kind']=='enable':self.call(0x5619d0,[int(operation['value'])])
            elif operation['kind']=='block':self.call(0x561de0,[int(operation['value']),0])
            else:
                result=self.call(0x561800,[self.checker]);matched={-1:None,0:'Left',1:'Right',4:'Stopped'}[result]
            start=self.read_i(self.skill+0x39c);end=self.read_i(self.skill+0x3a0)
            trace.append(dict(matched=matched,enabled=bool(self.call(0x402180,[],receiver=self.skill+0x328)),blocked=bool(self.call(0x402180,[],receiver=self.skill+0x330)),advantage=bool(self.call(0x402180,[],receiver=self.skill+0x3c8)),
                              commands=[self.snapshot_command(at) for at in range(start,end,44)]))
        return trace
