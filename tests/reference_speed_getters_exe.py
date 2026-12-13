"""原速度最终 getter、倍率安装和属性刷新链；装备槽保持空，未替换最终速度计算。"""
from __future__ import annotations

import struct
from unicorn.x86_const import UC_X86_REG_EBP,UC_X86_REG_ESP,UC_X86_REG_ESI
from reference_skill_exe import OriginalSkills
from reference_movement_control_exe import OriginalMovementControl
from test_character_movement_control import source

OFFSETS={'[move speed]':0x228,'[attack speed]':0x238,'[cast speed]':0x248}


class OriginalSpeedGetters(OriginalSkills):
    """执行完整 4C8EB0、4BCFA0 无装备分支和三个最终 getter，只隔离保护浮点存储读取。"""

    def __init__(self):
        """原虚接口 +4C8 保持真实公共跳跃攻击速度入口。"""
        super().__init__()
        self.write_i(self.actor_table+0x4c8,0x4bcfa0)

    def value(self,case):
        """按实际属性基值和倍率提供原存储，所有求值、取整和下限分支由机器码执行。"""
        self.reset()
        offset=OFFSETS[case['tag']]
        self.protect(self.attributes+offset,case['base'])
        self.cpu.mem_write(self.attributes+offset+8,struct.pack('<f',case['multiplier']))
        return self.call(0x4c8eb0,[case['source']],receiver=self.actor)


class OriginalSpeedMovement(OriginalMovementControl):
    """真实原移动链直接调用 4C8EB0，不能用 Rust 输出填充倍率来源桩。"""

    def __init__(self):
        """保留原属性接口与原保护浮点，倍率查询虚槽指向原最终 getter 分派器。"""
        super().__init__()
        self.write_i(self.actor_table+0x5ac,0x4c8eb0)
        self.write_i(self.actor_table+0x4c8,0x4bcfa0)

    def install_attribute(self,tag,base,multiplier):
        """仅写入外部属性来源；保护浮点由原 438B60 实际解码。"""
        offset=OFFSETS[tag]
        self.protect(self.attributes+offset,base)
        self.protect(self.attributes+offset+8,struct.unpack('<I',struct.pack('<f',multiplier))[0])

    def speed_snapshot(self):
        """读取原倍率字段、原动画调用参数和原物理记录，不使用 Python 速度公式。"""
        return dict(movement_rate=self.call(0x402180,[],receiver=self.actor+0x1ecc),
                    animation_rate=self.call(0x402180,[],receiver=self.actor+0x1ed4),
                    animation_bits=self.animation_bits,
                    velocity_bits=[struct.unpack('<I',self.cpu.mem_read(self.current_vector+0x50+axis*4,4))[0] for axis in range(3)])

    def external(self,cpu,address,size,data):
        """动画设备仍为外部边界，记录原 4C9170 真正提交的 f32 位模式。"""
        if self.callbacks[address]=='speed':
            self.animation_bits=self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4)&0xffffffff
        return super().external(cpu,address,size,data)

    def sequence(self,case):
        """完整执行倍率安装及三次原刷新块，覆盖变化、重复值和重新回到下限的同一对象。"""
        state=source()
        state['movement']['directions']=['Right','Stopped']
        state['input_directions']=['Right','Stopped']
        self.configure_movement(state)
        self.install_attribute(case['tag'],-7,1.0)
        bits=struct.unpack('<I',struct.pack('<f',case['outer']))[0]
        self.call(0x4c8f20,[case['source'],case['source'],1000,1000,bits,bits],receiver=self.actor)
        result=[self.speed_snapshot()]
        for base in [2001,2001,-7]:
            self.install_attribute(case['tag'],base,0.75 if base==2001 else 1.0)
            frame=0x200e000
            self.cpu.reg_write(UC_X86_REG_EBP,frame)
            self.cpu.reg_write(UC_X86_REG_ESP,frame-0x400)
            self.cpu.reg_write(UC_X86_REG_ESI,self.actor)
            self.cpu.emu_start(0x4cc101,0x4cc19b,count=1000000)
            result.append(self.speed_snapshot())
        return result
