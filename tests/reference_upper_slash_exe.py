"""原上挑修改攻击资料和帧生命周期；只替换等级参数、缩放/附加输出等已命名边界。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_EBP,UC_X86_REG_EBX,UC_X86_REG_ECX,UC_X86_REG_EDI,UC_X86_REG_ESI,UC_X86_REG_ESP
from reference_skill_exe import OriginalSkills


class OriginalUpperSlash(OriginalSkills):
    """原保护整数写入与读取仍实际执行，避免把攻击倍率写到同值的其它角色字段。"""
    def __init__(self):
        """为虚接口建立固定存储；攻击资料计算、条件和调用次序不由 Python 代算。"""
        super().__init__();self.first=0x20b8000;self.second=0x20b8200;self.body=0x20b6000;self.upper_callbacks={}
        slots=[(0x1dc,'kind',0),(0x644,'weapon',0),(0x2fc,'armor',8),(0x104,'attach',40),(0x108,'remove',4)]
        for index,(slot,kind,pop) in enumerate(slots):
            address=self.code+0x2400+index*0x40;self.cpu.mem_write(address,b'\xc3' if not pop else b'\xc2'+struct.pack('<H',pop));self.write_i(self.actor_table+slot,address)
            self.upper_callbacks[address]=kind;self.cpu.hook_add(UC_HOOK_CODE,self.external_upper,begin=address,end=address)
        for address,kind,pop in [(0x562760,'extended_value',24),(0x562690,'value',32),(0xad7b20,'scale',8)]:
            self.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop));self.upper_callbacks[address]=kind
            self.cpu.hook_add(UC_HOOK_CODE,self.external_upper,begin=address,end=address)

    def external_upper(self,cpu,address,size,data):
        """读实际调用栈；等级列的完整公共读取器已经由 reference_skill_exe 单独全函数比较。"""
        kind=self.upper_callbacks[address];stack=cpu.reg_read(UC_X86_REG_ESP);arg=lambda index:self.read_i(stack+4+index*4)
        if kind=='kind':cpu.reg_write(UC_X86_REG_EAX,1)
        elif kind=='weapon':cpu.reg_write(UC_X86_REG_EAX,self.weapon&0xffffffff)
        elif kind in ('value','extended_value'):
            index=arg(0)
            if arg(1)!=1 or arg(2)!=self.actor:raise ValueError('native UpperSlash level arguments')
            self.calls.append(['read',index]);cpu.reg_write(UC_X86_REG_EAX,self.row[index]&0xffffffff)
        elif kind=='scale':
            animation='First' if cpu.reg_read(UC_X86_REG_ECX)==self.first else 'Second'
            self.calls.append(['scale',animation,arg(0)&0xffffffff,arg(1)&0xffffffff])
        elif kind=='armor':self.calls.append(['armor',bool(arg(0)),bool(arg(1))])
        elif kind=='attach':
            if arg(1)!=self.first:raise ValueError('native UpperSlash cached animation')
            self.calls.append(['attach',arg(0)]+[arg(index) for index in range(2,10)])
        elif kind=='remove':self.calls.append(['remove','First' if arg(0)==self.first else 'Second'])

    def execute_block(self,start,end):
        """每个块从相同对象继续，重建函数局部栈但不清理攻击资料或缓存状态。"""
        frame=0x200e000;self.cpu.reg_write(UC_X86_REG_EBP,frame);self.cpu.reg_write(UC_X86_REG_ESP,frame-0x800)
        self.cpu.reg_write(UC_X86_REG_ESI,self.actor);self.cpu.reg_write(UC_X86_REG_EBX,self.skill);self.cpu.reg_write(UC_X86_REG_EDI,0)
        self.write_i(frame+8,1);self.cpu.emu_start(start,end,count=100000)

    def snapshot_upper(self):
        """直接读取原字段，damage 与 damage_bonus 各自位于 +234/+244。"""
        result=dict(effect_started=bool(self.cpu.mem_read(self.actor+0x3c48,1)[0]),armor_released=bool(self.cpu.mem_read(self.actor+0x3350,1)[0]),calls=self.calls)
        for key,offset in [('damage_bits',0x234),('damage_bonus',0x244),('lift_up',0x32c),('push_aside',0x324)]:
            value=self.call(0x402180,[],receiver=self.actor+offset);result[key]=value&0xffffffff if key=='damage_bits' else value
        return result

    def run_upper(self,case):
        """从原数值入口开始，再按用例推进/中断；不以最新帧反推应该何时进入阶段。"""
        self.reset();self.row=case['row'];self.weapon=case['weapon_kind'];self.calls=[]
        for offset in (0x234,0x244,0x324,0x32c):self.protect(self.actor+offset,0)
        self.write_i(self.actor+0x3c40,self.first);self.write_i(self.actor+0x3c44,self.second);self.write_i(self.actor+0xd8,self.body)
        self.execute_block(0x79d14a,0x79d2ae);trace=[self.snapshot_upper()]
        for operation in case['operations']:
            self.calls=[]
            if operation['kind']=='update':
                self.weapon=operation['weapon_kind'];self.write_i(self.body+0xf8,operation['frame']);self.cpu.mem_write(self.first+0x168,bytes([0x20 if operation['finished'] else 0]))
                self.execute_block(0x7878b2,0x78c221)
            elif operation['kind']=='leave':self.execute_block(0x792d98,0x792e74)
            else:raise ValueError('unsupported native upper operation')
            trace.append(self.snapshot_upper())
        return trace
