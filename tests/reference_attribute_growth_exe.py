"""在隔离 x86 中执行原成长合成块、全基础属性装载及面板攻击力入口。"""
from __future__ import annotations
import struct
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ESP, UC_X86_REG_FPCW
from reference_attributes_exe import OriginalAttributes, FIELDS


class OriginalAttributeGrowth(OriginalAttributes):
    """仅隔离对象构造与日志；成长算术、短整数回绕和字段转换仍执行原指令。"""
    def record(self, values):
        """按原声明读取器的单精度及原 8FE040 组装真实紧凑记录，不复写成长算法。"""
        output=bytearray(0x57);output[0x52]=100
        for tag,offset,width,_ in FIELDS:
            source=struct.unpack('<f',struct.pack('<f',values.get(tag,0)))[0]
            scaled=struct.unpack('<f',struct.pack('<f',source*10))[0]
            rounded=self.call(0x8fe040,[struct.unpack('<I',struct.pack('<f',scaled))[0]])
            output[offset:offset+width]=(rounded&((1<<(width*8))-1)).to_bytes(width,'little')
        return bytes(output)

    def growth(self, document, level, grow_type, job=0):
        """完整执行 4D429E..4D4456，随后执行原 4DD440→4DE3C0；账号额外属性明确为零。"""
        self.reset();script=0x20b0000;info=0x20b4000;frame=0x200e000
        self.cpu.mem_write(script,bytes(0x300));self.cpu.mem_write(info,bytes(0x300))
        self.cpu.mem_write(script+0x20,self.record(document['initial']['values']))
        for key,growth in document['growtypes'].items():
            self.cpu.mem_write(script+0x77+(int(key)-1)*0x57,self.record(growth['attributes']['values']))
        self.write_i(self.actor+0x3114,info)
        self.write_i(frame-0x10,grow_type);self.write_i(frame-0x14,script);self.write_i(frame-0x20,level)
        self.cpu.mem_write(0xb8e410,b'\xc2\x10\x00')
        self.cpu.reg_write(UC_X86_REG_EAX,script);self.cpu.reg_write(UC_X86_REG_EBX,self.actor)
        self.cpu.reg_write(UC_X86_REG_EBP,frame);self.cpu.reg_write(UC_X86_REG_ESP,frame-0x200)
        self.cpu.reg_write(UC_X86_REG_FPCW,0x27f)
        self.cpu.emu_start(0x4d429e,0x4d445c,count=10000)
        record=bytes(self.cpu.mem_read(frame-0x84,0x57))
        return self.initial({},job,raw=record)

    def attack_power(self, case):
        """执行完整原 4BCCC0 与原属性 getter；模式缩放是显式独立输入。"""
        self.reset();kind=case['attack_type'];base=self.attributes
        for field,value in [(0x28,case['primary_stat']),(0x48,case['primary_stat']),
                            (0x2a8,case['base_attack']),(0x2c8,case['base_attack']),
                            (0x360,case['bonus']),(0x370,case['bonus'])]:self.protect(base+field,value)
        for field in [0x30,0x50,0x2b0,0x2d0]:self.cpu.mem_write(base+field,struct.pack('<f',1))
        for address,key in [(0x114f074,'stat_divisor'),(0x114f024,'stat_divisor'),(0x108c9a8,'bonus_divisor')]:
            self.cpu.mem_write(address,struct.pack('<f',case[key]))
        self.write_i(0x108bdd8,0x20b6000);self.protect(0x20b6018,case['mode'])
        self.cpu.mem_write(0x20b6100,struct.pack('<d',case['stat_scaling']))
        self.cpu.mem_write(0x20b6108,struct.pack('<d',case['base_scaling']))
        # 只替换模式规则提供者；函数参数仍决定返回哪一种缩放，不能用生产输出驱动原版。
        code=bytes.fromhex('837c240800 7407 dd0500610b02 c3 dd0508610b02 c3')
        self.cpu.mem_write(0x44abc0,code)
        return self.call(0x4bccc0,[kind,3],receiver=self.actor)
