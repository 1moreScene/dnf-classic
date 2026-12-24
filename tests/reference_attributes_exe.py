"""执行原 4DD440→4DE3C0 的基础属性初始化，保护整数及原字段转换全部保留。"""
from __future__ import annotations
import struct
from reference_skill_exe import OriginalSkills

# 对应原 CHR 紧凑记录字段、基础属性对象字段；只用于独立原版验证。
FIELDS=[('[hp max]',0,4,8),('[mp max]',4,4,0x18),
    ('[physical attack]',8,2,0x28),('[physical defense]',10,2,0x38),('[magical attack]',12,2,0x48),('[magical defense]',14,2,0x58),
    ('[fire resistance]',16,2,0x68),('[water resistance]',18,2,0x70),('[dark resistance]',20,2,0x78),('[light resistance]',22,2,0x80),
    ('[inventory limit]',0x3a,4,0x1f8),('[hp regen speed]',0x3e,2,0x208),('[mp regen speed]',0x40,2,0x218),
    ('[move speed]',0x42,4,0x228),('[attack speed]',0x46,2,0x238),('[cast speed]',0x48,2,0x248),
    ('[hit recovery]',0x4a,2,0x258),('[jump power]',0x4c,2,0x278),('[weight]',0x4e,4,0x298)]
RESISTANCES=['slow','freeze','poison','stun','curse','blind','lightning','stone','sleep','burn','weapon break','bleeding','piercing','stuck','confuse','hold','armor break']
FIELDS += [(f'[{name} resistance]',0x18+i*2,2,0xe8+i*8) for i,name in enumerate(RESISTANCES)]


class OriginalAttributes(OriginalSkills):
    """只提供模式、完整声明记录与属性重算外部边界，不用 Rust 值驱动原计算。"""
    def __init__(self):
        """保护浮点的构造/销毁替换为明文存储接口，后续原 x87 指令照常执行。"""
        super().__init__()
        for address,pop in [(0x43fbb0,0),(0x441a70,4),(0x442220,0)]:self.cpu.mem_write(address,b'\x31\xc0\xc2'+struct.pack('<H',pop))
        self.cpu.mem_write(0x44feb0,bytes.fromhex('8b442404 8b00 8901 c20400'))
        self.cpu.mem_write(0xbd4970,b'\xc2\x04\x00');self.cpu.mem_write(0xbd4fc0,b'\xc3')
        self.cpu.mem_write(self.code+0x7400,b'\xc2\x04\x00');self.write_i(self.actor_table+0x36c,self.code+0x7400)

    def initial(self,values,job=0,raw=None,stamina=100):
        """原两入口完整执行；六职业、无装备/异常、模式三、体力取传入值，默认满值。"""
        self.reset()
        for at in range(self.actor+0x524,self.actor+0x524+0x570,8):self.protect(at,0)
        for at in range(self.actor+0x2a74,self.actor+0x2b94+8,8):self.protect(at,0)
        self.protect(self.actor+0x2b94,stamina);self.write_i(self.actor+0x2410,job)
        self.write_i(0x108bdd8,0x20b6000);self.protect(0x20b6018,3)
        record=bytearray(0x57);record[0x52]=stamina
        for tag,offset,width,_ in FIELDS:
            value=values.get(tag,0);source=struct.unpack('<f',struct.pack('<f',value))[0]
            scaled=struct.unpack('<f',struct.pack('<f',source*10))[0]
            rounded=self.call(0x8fe040,[struct.unpack('<I',struct.pack('<f',scaled))[0]])
            record[offset:offset+width]=(rounded&((1<<(8*width))-1)).to_bytes(width,'little')
        self.cpu.mem_write(0x20b8000,bytes(record) if raw is None else raw)
        self.call(0x4dd440,[0x20b8000],receiver=self.actor)
        self.call(0x4de3c0,[0],receiver=self.actor)
        return {tag:self.call(0x402180,[],receiver=self.actor+0x524+offset) for tag,_,_,offset in FIELDS}

    def equipment_rates(self, base, additions, slot=0, hit_pause_base=0.):
        """隔离执行 CNRDEquipment 的回蓝、移动、攻击、施放倍率段，保留原浮点运算和双副本。"""
        from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_EDI, UC_X86_REG_EBP, UC_X86_REG_EIP, UC_X86_REG_FPCW
        self.reset()
        dest = [self.attributes + n for n in (0x220, 0x230, 0x240, 0x250)]
        for address, multiplier in zip(dest, base, strict=True):
            self.protect(address, struct.unpack('<I', struct.pack('<f', multiplier))[0])
        self.protect(self.attributes + 0x358, struct.unpack('<I',struct.pack('<f',hit_pause_base))[0])
        self.write_i(0x200f000 - 12, self.actor)
        self.write_i(self.actor+0x124,slot)
        for row in additions:
            for offset, value in zip((0x1b0, 0x1b8, 0x1d0, 0x1d8), row, strict=True):
                self.protect(self.skill + offset, value)
            self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
            self.cpu.reg_write(UC_X86_REG_EBP, 0x200f000)
            self.cpu.reg_write(UC_X86_REG_ESI, self.skill)
            self.cpu.reg_write(UC_X86_REG_EDI, self.attributes)
            self.cpu.emu_start(0x45bd25, 0x45c1b7, count=800)
            assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x45c1b7
        return [self.call(0x402180, [], receiver=address) for address in dest]

    def town_current(self, hp, mp, stamina=100):
        """执行原城镇模式判断和 +5EC，输入重算后的两项上限，在实际写入接口截取参数。"""
        self.initial({}, stamina=stamina)
        mode = 0x20b6000
        self.protect(mode + 0x18, 1)
        initialize = not (self.call(0x440420, [], receiver=mode) & 255)
        # 普通城镇无特殊对象。复用 +368 的可控最终属性和原 +244/+420 上限读取器。
        self.cpu.mem_write(0x580990, bytes.fromhex('31c0 c3'))
        for slot, getter, offset, value in [(0x244, 0x7a6d60, 8, hp), (0x420, 0x7a6db0, 0x18, mp)]:
            self.write_i(self.actor_table + slot, getter)
            self.protect(self.attributes + offset, value)
            self.cpu.mem_write(self.attributes + offset + 8, struct.pack('<f', 1.0))
        output = self.allocate(8)
        for index, (slot, size) in enumerate([(0x410, 12), (0x418, 8)]):
            # 截取 thiscall 第一参数，原 HP/MP 存储与同步另有独立对照。
            address = self.code + 0x7500 + 0x20 * index
            self.write_i(self.actor_table + slot, address)
            self.cpu.mem_write(address, bytes.fromhex('8b442404 a3') + struct.pack('<IBH', output+4*index, 0xc2, size))
        self.call(0x4de3c0, [initialize], receiver=self.actor)
        return struct.unpack('<ii', self.cpu.mem_read(output, 8))

    def reset_values(self):
        """执行完整原 7A3330，核对所有已实现基础字段的原重置值。"""
        self.reset()
        for at in range(self.actor+0x524,self.actor+0x524+0x570,8):self.protect(at,123)
        self.call(0x7a3330,[],receiver=self.actor+0x524)
        return {tag:self.call(0x402180,[],receiver=self.actor+0x524+offset) for tag,_,_,offset in FIELDS}
