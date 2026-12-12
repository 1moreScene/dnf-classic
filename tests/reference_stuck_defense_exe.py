"""完整运行原 4BD0E0、4E1FF0、4F9880 与 43E3D0，只提供对象属性和 RTTI 上下文。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ESP
from reference_damage_motion_exe import OriginalDamageMotion


class OriginalStuckDefense(OriginalDamageMotion):
    """不在夹具计算属性乘法、STUCK、背击或 PvP 加成。"""
    def __init__(self):
        """保留真实保护字段、方向、原基础角色类型接口和公共公式。"""
        super().__init__();self.cpu.mem_write(0xc5ba03,b'\xc3');self.cpu.hook_add(UC_HOOK_CODE,self.character_cast,begin=0xc5ba03,end=0xc5ba03)
        self.write_i(self.actor_table+0x1c4,0x43e3d0)
        self.cpu.mem_write(self.code+0xc100,b'\xb8'+struct.pack('<I',0x20b7400)+b'\xc3');self.write_i(self.actor_table+0x5d8,self.code+0xc100)

    def character_cast(self,cpu,address,size,data):
        """只为目标 IRDCharacter 的实际转型提供结果，不替代随后原加成读取。"""
        stack=cpu.reg_read(UC_X86_REG_ESP)
        if self.read_i(stack+4)!=self.target:raise ValueError('unexpected original target RTTI source')
        cpu.reg_write(UC_X86_REG_EAX,self.target if self.source['character'] else 0)

    def query_direction(self,cpu,address,size,data):
        """目标类型与攻击方类型独立；原 +1C4 继续真实查询攻击方 0x11 类型。"""
        from unicorn.x86_const import UC_X86_REG_ECX
        if self.direction_callbacks[address]=='flags' and cpu.reg_read(UC_X86_REG_ECX)==self.target:
            mask=self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4);cpu.reg_write(UC_X86_REG_EAX,int(self.source['target_flags']&mask==mask));return
        super().query_direction(cpu,address,size,data)

    def run_defense(self,case):
        """以原返回的 f64 位模式作为期待值，最后的怪物整数加成不能预先截成 f32。"""
        self.configure(case);self.source=case;self.write_i(self.target,self.actor_table)
        self.protect(self.target+0x30f4,struct.unpack('<I',struct.pack('<f',case['state']['weighted_time_ms'][0]))[0])
        self.protect(self.attributes+0x150,case['points'])
        for field,key in [(0x1d8,'multiplier'),(0x348,'back_bonus')]:self.protect(self.attributes+field,struct.unpack('<I',struct.pack('<f',case[key]))[0])
        self.protect(self.attack,case['damage_bits']);self.protect(self.attack+8,case['absolute']);self.protect(self.attack+0x1c,int(case['weapon']))
        self.write_i(self.attack+0x18,case['attack_type']);self.write_i(self.actor+0x3c4,case['direction']['hit_direction'])
        for at,value in enumerate(case['monster_bonuses']):self.write_i(0x20b7400+0x134+at*4,value)
        context=case['context'];self.protect(0x10927b8,context['mode_override']);self.write_i(0x108bdd8,0 if context['mode'] is None else 0x20b7300)
        if context['mode'] is not None:self.protect(0x20b7318,context['mode'])
        result=self.call(0x4bd0e0,[self.actor],receiver=self.target,floating=True)
        return struct.unpack('<Q',struct.pack('<d',result))[0]
