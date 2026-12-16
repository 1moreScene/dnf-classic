"""执行原 A07430 的三十项格式化，图形和宽字符 CRT 为记录边界，常用数值 getter 保持原指令。"""
import re
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ECX,UC_X86_REG_ESP,UC_X86_REG_EDI
from reference_attributes_exe import OriginalAttributes,FIELDS


class OriginalPersonalAttributes(OriginalAttributes):
    """原分支、格式选择、四维、恢复、速度、抗性和零装备求和不在 Python 重写。"""
    def __init__(self):
        """安装纯记录图形设备及 CStringManager 边界；不连接系统窗口。"""
        super().__init__()
        self.window=0x20b9000;self.root=0x20ba000;self.graphics=0x20bb000;self.graphics_table=0x20bb100
        self.output=[];self.last=0
        for address,pop in [(0x401cd0,0),(0x401020,0),(0xb2eb90,4),(0x4f9710,0)]:
            self.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop))
        for offset,pop in [(0x48,4),(0x54,16)]:
            address=self.code+0x8000+offset
            self.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop))
            self.write_i(self.graphics_table+offset,address)
        self.write_i(self.graphics,self.graphics_table);self.write_i(0x116a524,self.graphics)
        self.label=0x20bb200;self.cpu.mem_write(self.label,'label\0'.encode('utf-16le'))
        for slot,value in [(0x240,123),(0x244,180),(0x41c,100),(0x420,140),(0x3e8,0x20bb300)]:
            address=self.code+0x9000+slot*4
            self.cpu.mem_write(address,b'\xb8'+struct.pack('<I',value)+b'\xc3')
            self.write_i(self.actor_table+slot,address)
        # 物理/魔法攻击的公共入口保留，防御派生链另由原 936960/4BBFE0 独立比较。
        self.write_i(self.actor_table+0x3f0,0x4bccc0)
        defense=self.code+0x9500
        self.cpu.mem_write(defense,bytes.fromhex('8b442404 c70000000000 c21000'))
        self.write_i(self.actor_table+0x3f4,defense)
        self.cpu.mem_write(0x44abc0,b'\xd9\x05'+struct.pack('<I',0xd16e78)+b'\xc3')
        # 493720 逐槽取装备，+FC 返回实例能力，+36C 的抗魔求和仍由原指令执行。
        # A088EC 的非零抗魔图标查询与尺寸获取属于图形设备边界。
        self.write_i(0x108c65c, self.graphics)
        self.write_i(self.graphics_table+0x10, self.code+0x9720)
        self.cpu.mem_write(self.code+0x9720, bytes.fromhex('31c0 c20800'))
        self.cpu.mem_write(0xbac6e0, bytes.fromhex('31c0 c3'))
        self.anti_evil_item = 0x20bc000
        table = self.anti_evil_item + 0x800
        self.write_i(self.anti_evil_item, table)
        self.write_i(table + 0xfc, self.code + 0x9708)
        self.cpu.mem_write(self.code + 0x9708, bytes.fromhex('89c8 c3'))
        self.cpu.hook_add(UC_HOOK_CODE,self.boundary)

    def string(self,address):
        """有界读取原宽字符缓冲区，未终止正文视为验证错误。"""
        raw=bytearray()
        while len(raw)<4096:
            pair=bytes(self.cpu.mem_read(address+len(raw),2))
            if pair==b'\0\0':return raw.decode('utf-16le')
            raw.extend(pair)
        raise ValueError('unterminated native string')

    def boundary(self,cpu,address,size,user):
        """宽字符格式按真实可变参数栈读取，不根据 Rust 输出填写期待值。"""
        self.last=address
        stack=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x49372b:
            # 只替换当前调用点返回值，避免污染基础攻击等其他装备查询。
            value = self.anti_evil.get(cpu.reg_read(UC_X86_REG_EDI), 0)
            if value:
                self.protect(self.anti_evil_item+0x36c, value)
                cpu.reg_write(UC_X86_REG_EAX,self.anti_evil_item)
        elif address==0xb2eb90:cpu.reg_write(UC_X86_REG_EAX,self.label)
        elif address==0x4f9710:cpu.reg_write(UC_X86_REG_EAX,1)
        elif address==0x401020:
            target,_,source=struct.unpack('<3I',cpu.mem_read(stack+4,12))
            cpu.mem_write(target,(self.string(source)+'\0').encode('utf-16le'))
        elif address==0x401cd0:
            target,_,source=struct.unpack('<3I',cpu.mem_read(stack+4,12));template=self.string(source)
            at=stack+16;values=[]
            for match in re.finditer(r'%(?:\+)?[0-9]*(?:\.[0-9]+)?([df%])',template):
                kind=match[1]
                if kind=='%':continue
                values.append(struct.unpack('<d' if kind=='f' else '<i',cpu.mem_read(at,8 if kind=='f' else 4))[0]);at+=8 if kind=='f' else 4
            cpu.mem_write(target,((template%tuple(values))+'\0').encode('utf-16le'))
        elif address==self.code+0x8054:
            _,_,color,source=struct.unpack('<4I',cpu.mem_read(stack+4,16))
            text=self.string(source)
            if text!='label':self.output.append((text,color))

    def values(self,source,divisors):
        """显式输入同一角色数值与原 PVF 规则；不将 Rust 面板结果传入原版。"""
        self.reset();base=self.attributes
        self.anti_evil = source.get('anti_evil_items', {})
        for tag,_,_,offset in FIELDS:
            self.protect(base+offset,source['values'][tag]['base'])
            if tag in source.get('multipliers',{}):self.cpu.mem_write(base+offset+8,struct.pack('<f',source['multipliers'][tag]))
        for offset in [0x10,0x20,0x30,0x40,0x50,0x60,0x88,0x90,0x98,0xa0,0xc8,0xd0,0xd8,0xe0,0x210,0x220,0x230,0x240,0x250,0x260,0x270,0x2b0,0x2c0,0x2d0,0x2e0]:
            self.cpu.mem_write(base+offset,struct.pack('<f',1.0))
        for offset in range(0x170,0x1f8,8):self.cpu.mem_write(base+offset,struct.pack('<f',1.0))
        for tag,_,_,offset in FIELDS:
            if tag in source.get('multipliers',{}):self.cpu.mem_write(base+offset+8,struct.pack('<f',source['multipliers'][tag]))
        for offset in [0x268,0x2a8,0x2b8,0x2c8,0x2d8,0x2e8,0x2f0,0x2f8,0x300,0x308,0x360,0x370]:self.protect(base+offset,0)
        for index,offset in enumerate([0x2e8,0x300]):
            self.protect(base+offset,source.get('armor_ignore_attack',[0,0])[index])
        for index,offset in enumerate([0x318,0x320]):self.cpu.mem_write(base+offset,struct.pack('<f',source.get('critical_hit',[0,0])[index]))
        self.cpu.mem_write(base+0x340,struct.pack('<f',source.get('hit_rate',0)))
        for index,offset in enumerate([0xa8,0xb0,0xb8,0xc0]):
            self.protect(base+offset,source['elemental_damage'][index]['base'] if 'elemental_damage' in source else 0)
            self.cpu.mem_write(base+0xc8+index*8,struct.pack('<f',source['elemental_damage'][index]['multiplier'] if 'elemental_damage' in source else 1.))
        self.protect(base+0x268,source.get('hit_stun',{}).get('base',0))
        for offset,value in [(0x2a8,source.get('weapon_attack',[0,0])[0]),(0x2c8,source.get('weapon_attack',[0,0])[1])]:self.protect(base+offset,value)
        self.write_i(0x108bdd8,0x20b6000);self.protect(0x20b6018,3)
        for address,value in [(0x114f074,divisors[0]),(0x114f024,divisors[1]),(0x108c9a8,100)]:self.cpu.mem_write(address,struct.pack('<f',value))
        self.write_i(self.window+8,self.root);self.write_i(self.window+0xd8,self.actor)
        self.output.clear();output=[]
        for index in range(30):
            self.output.clear()
            try:self.call(0xa07430,[index,0],receiver=self.window)
            except Exception as error:raise RuntimeError(f'index {index}, native pc {self.last:x}') from error
            output.append(self.output[-1][0])
        return output

    def panel_defense(self,level,kind,rates,coefficient):
        """原 936960 结果作为虚接口边界输入，再完整执行原 4BBFE0 和 449F70。"""
        callback=self.code+0x9600
        data=0x20bb600
        self.cpu.mem_write(data,struct.pack('<2I',*rates))
        code=bytes.fromhex('8b442404 8b15')+struct.pack('<I',data)+bytes.fromhex('8910 8b442408 8b15')+struct.pack('<I',data+4)+bytes.fromhex('8910 c21400')
        self.cpu.mem_write(callback,code);self.write_i(self.actor_table+0x3f8,callback)
        for address in [0x114f02c,0x114f06c]:self.cpu.mem_write(address,struct.pack('<f',coefficient))
        self.cpu.mem_write(0x108d904,struct.pack('<f',0.5));self.write_i(0x108d90c,1)
        result=0x20bb500
        self.call(0x4bbfe0,[result,level,kind,3],receiver=self.actor)
        return self.read_i(result)
