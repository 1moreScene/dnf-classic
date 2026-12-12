"""完整执行原 4F8B90、4F9880 和方向反转 449870，只提供对象坐标/朝向/运动接口。"""
from __future__ import annotations
import struct
from pathlib import Path
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ECX,UC_X86_REG_ESP
from reference_attack_info_exe import OriginalAttackInfo
from exe_disasm import load_pe
DIRECTIONS=['Left','Right','Up','Down','Stopped']


class OriginalHitDirection(OriginalAttackInfo):
    """攻击资料由真实保护值保存，背击先读资料，再调用原方向消费者。"""
    def __init__(self):
        """两个对象共用虚表但各自提供坐标和朝向，不以 Python 决定最终命中方向。"""
        super().__init__();self.target=0x20b5000;self.direction_callbacks={}
        # 恢复真正的保护浮点 getter，不能把原整数编码头当作普通 f32。
        raw,_,_,offset=load_pe(Path('raw-exe/DNF.exe'));self.cpu.mem_write(0x438b60,raw[offset(0x438b60):offset(0x438ba0)])
        for index,(slot,kind,pop) in enumerate([(0xcc,'facing',0),(0x98,'position',0),(0x2c,'flags',4),(0x354,'motion',0),(0x1a8,'attack',0)]):
            address=self.code+0xa500+index*0x20;self.cpu.mem_write(address,b'\xc3' if not pop else b'\xc2'+struct.pack('<H',pop));self.write_i(self.actor_table+slot,address)
            self.direction_callbacks[address]=kind;self.cpu.hook_add(UC_HOOK_CODE,self.query_direction,begin=address,end=address)
        self.write_i(self.actor_table+0x338,0x4f8b90)

    def query_direction(self,cpu,address,size,data):
        """只读取本用例实际对象字段，原函数自行处理全部分支和短路。"""
        kind=self.direction_callbacks[address];target=cpu.reg_read(UC_X86_REG_ECX)==self.target;context=self.source['direction']
        if kind=='facing':value=DIRECTIONS.index(self.source['target_facing'] if target else context['attacker_facing'])
        elif kind=='position':value=context['target_x' if target else 'attacker_x']
        elif kind=='motion':value=context['attacker_horizontal_motion']
        elif kind=='attack':value=self.attack
        else:
            mask=self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4);value=context['attacker_flags']&mask==mask
        cpu.reg_write(UC_X86_REG_EAX,int(value)&0xffffffff)

    def run_direction(self,case):
        """原背击与方向分别调用，攻击浮点保留原 NaN/无穷位模式。"""
        self.reset();self.source=case;self.write_i(self.target,self.actor_table);self.write_i(self.actor+0x3c4,case['direction']['hit_direction'])
        self.protect(self.attack,case['damage_bits']);self.protect(self.attack+8,case['absolute']);self.protect(self.attack+0x10,case['bonus']);self.protect(self.attack+0x1c,int(case['weapon']))
        direction=self.call(0x4f8b90,[self.target],receiver=self.actor)
        back=self.call(0x4f9880,[self.target,self.actor])&255
        return dict(direction=DIRECTIONS[direction],back=bool(back))
