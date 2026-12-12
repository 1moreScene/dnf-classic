"""直接运行原完整受击时间更新与两个读取入口，含保护值、CRT 和 53 位 x87 运算。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX
from reference_hit_direction_exe import OriginalHitDirection
from reference_damage_rules_exe import OriginalDamageRules


class OriginalDamageMotion(OriginalHitDirection):
    """当前动作指针和时钟是显式输入，累计、门限和公式全部执行原指令。"""
    def __init__(self):
        """准备原公共动作指针表，保留实际整数与浮点保护值读取器。"""
        super().__init__();self.motion_table=0x20b7000;self.clock_calls=0
        self.cpu.mem_write(self.code+0xc000,b'\xc3');self.cpu.hook_add(UC_HOOK_CODE,self.motion_clock,begin=self.code+0xc000,end=self.code+0xc000)
        self.cpu.mem_write(0xbc3b90,b'\xe9'+struct.pack('<i',self.code+0xc000-0xbc3b95))
        self.cpu.mem_write(self.code+0xc020,b'\xa1'+struct.pack('<I',0x20b7100)+b'\xc3');self.write_i(self.actor_table+0x100,self.code+0xc020)
        self.cpu.mem_write(self.code+0xc040,b'\xb8'+struct.pack('<I',self.motion_table)+b'\xc3');self.write_i(self.actor_table+0x388,self.code+0xc040)
        # 诊断输出不改变游戏累计与公式；仅屏蔽字符串格式化和 UI 输出设备。
        self.cpu.mem_write(0xb305f0,b'\x31\xc0\xc3');self.cpu.mem_write(0xa5bd20,b'\xc2\x14\x00')
        self.write_i(0x108c6f0,0x20b7200)

    def motion_clock(self,cpu,address,size,data):
        """每次读取都独立取值，检测把三次本体时钟错误合并的实现。"""
        value=self.clocks[self.clock_calls];self.clock_calls+=1;cpu.reg_write(UC_X86_REG_EAX,value&0xffffffff)

    def floating(self,address):
        """用原整数 getter 取保护浮点的位模式，不从输入回填状态。"""
        return self.call(0x402180,[],receiver=address)&0xffffffff

    def configure(self,case):
        """布局依据 4E5380/4E1A00：一个前态快照和两组累计/闲置值。"""
        self.reset();state=case['state']
        self.protect(self.actor+0x30e4,state['previous_category']);self.protect(self.actor+0x30ec,struct.unpack('<I',struct.pack('<f',state['previous_time_ms']))[0])
        for index,key in enumerate(('stuck','hit_recovery')):
            self.protect(self.actor+0x30f4+index*8,struct.unpack('<I',struct.pack('<f',state['weighted_time_ms'][index]))[0])
            self.protect(self.actor+0x3104+index*8,struct.unpack('<I',struct.pack('<f',state['idle_time_ms'][index]))[0])
            rule=case['rules'][key]
            for at,value in enumerate(rule['weights']+[rule['magnitude'],rule['time_unit_ms'],rule['reset_after_ms']]):self.protect(0x1092700+index*0x30+at*8,struct.unpack('<I',struct.pack('<f',value))[0])
        for at in range(4):self.write_i(self.motion_table+12+at*4,100+at)

    def run_motion(self,case):
        """每次完整运行后查询实际保护状态与两个原读取器，诊断分支也执行原条件。"""
        self.configure(case);output=[]
        for operation in case['operations']:
            context=operation['context'];self.protect(0x10927b8,context['mode_override']);self.write_i(0x108bdd8,0 if context['mode'] is None else 0x20b7300)
            if context['mode'] is not None:self.protect(0x20b7318,context['mode'])
            self.write_i(0x20b7100,{None:0,'Other':999,'Damage':100,'Down':102,'Overturn':103}[operation['current_motion']]);self.clocks=operation['clocks'];self.clock_calls=0
            self.call(0x4e1a00,[],receiver=self.actor)
            stuck=self.call(0x4e1ff0,[],receiver=self.actor,floating=True)
            recovery=self.call(0x4e1ed0,[],receiver=self.actor)
            output.append(dict(previous_category=self.call(0x402180,[],receiver=self.actor+0x30e4),previous_time_bits=self.floating(self.actor+0x30ec),weighted_bits=[self.floating(self.actor+0x30f4+at*8) for at in range(2)],idle_bits=[self.floating(self.actor+0x3104+at*8) for at in range(2)],stuck_bits=struct.unpack('<Q',struct.pack('<d',stuck))[0],hit_recovery=recovery,clock_calls=self.clock_calls))
        return output


class OriginalDamageMotionRules(OriginalDamageRules):
    """直接运行两段 ETC 安装和原静态构造器，含空声明和重复覆盖。"""
    def __init__(self):
        """仅为静态构造提供保护值存储分配，初始浮点仍由原构造器选择。"""
        super().__init__();self.cpu.mem_write(0x44feb0,b'\xc2\x04\x00');self.cpu.hook_add(UC_HOOK_CODE,self.construct_float,begin=0x44feb0,end=0x44feb0)

    def construct_float(self,cpu,address,size,data):
        """读取原构造器实际传入的浮点位模式，建立双副本包装。"""
        from unicorn.x86_const import UC_X86_REG_ESP
        receiver=cpu.reg_read(UC_X86_REG_ECX);pointer=self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4);self.protect(receiver,self.read_i(pointer));cpu.reg_write(UC_X86_REG_EAX,receiver)

    def motion_parameters(self,declarations):
        """原全局构造建立默认值，再按文件原顺序执行六次读取和写入。"""
        self.reset()
        for address in (0x1092700,0x1092730):
            for at in range(6):self.protect(address+at*8,0)
        self.cpu.mem_write(0xc5b6c8,b'\xc3')
        self.call(0xcf7d10,[]);self.call(0xcf7de0,[])
        for key,values in declarations:self.block(0x44d202 if key=='stuck' else 0x44d2bc,0x44d579,values)
        output={}
        for index,key in enumerate(('stuck','hit_recovery')):
            values=[struct.unpack('<f',struct.pack('<I',self.call(0x402180,[],receiver=0x1092700+index*0x30+at*8)&0xffffffff))[0] for at in range(6)]
            output[key]=dict(weights=values[:3],magnitude=values[3],time_unit_ms=values[4],reset_after_ms=values[5])
        return output
