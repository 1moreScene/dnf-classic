"""执行原 ATK 重置及标签安装；词元提供器替换文件读取，保留原标签分派和保护字段写入。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP
from reference_skill_exe import OriginalSkills

PROTECTED_FIELDS = [0,8,0x10,0x1c,0x24,0x2c,0x34,
                    *range(0x54,0xb4,8),0xe4,*range(0xf0,0x158,8),0x180,0x188,*range(0x194,0x1c4,8)]


class OriginalAttackInfo(OriginalSkills):
    """本夹具覆盖重置及标量/文本安装；尚不把它称为原完整文件词法读取器。"""
    def __init__(self, *, typed=False):
        """提供词元和无系统堆的临时字符串，原 ATK 对象与双保护池仍由机器码访问。"""
        super().__init__()
        self.attack=0x20b0000
        self.sentinel=0x20b1000
        self.cpu.mem_write(0xc5b6da,b'\xc3')
        self.cpu.mem_write(0xc487d4,b'\xc3')
        self.cpu.hook_add(UC_HOOK_CODE,self.allocate_node,begin=0xc487d4,end=0xc487d4)
        self.cpu.mem_write(0x404180,b'\xc3')
        self.cpu.hook_add(UC_HOOK_CODE,self.construct_protected,begin=0x404180,end=0x404180)
        self.cpu.mem_write(0x402320,b'\xc2\x04\x00')
        self.cpu.hook_add(UC_HOOK_CODE,self.construct_protected,begin=0x402320,end=0x402320)
        self.cpu.mem_write(0x404350,b'\xc2\x04\x00')
        self.cpu.hook_add(UC_HOOK_CODE,self.construct_protected,begin=0x404350,end=0x404350)
        self.cpu.mem_write(0x4020f0,b'\xc3')
        self.typed = typed
        if typed:
            # 保留四个原读取器，替换词元供应、编码转换、日志及其位置查询。
            self.write_i(0x107f5ac, 0x20b2400)
            for address in (0x899540, 0x899f70, 0xbc78a0, 0xbc78e0, 0x9301a0, 0x930220,
                            0x930260, 0x9302a0, 0x9302e0, 0x930320, 0xb71070, 0x20b2400,
                            0x9305e0, 0x930490, 0x9304b0):
                code = {0x9302a0: b'\xd9\x05'+struct.pack('<I',0x20b2000)+b'\xc3',
                        0x9305e0: b'\xc2\x04\x00'}.get(address, b'\xc3')
                self.cpu.mem_write(address, code)
                self.cpu.hook_add(UC_HOOK_CODE, self.provide_token, begin=address, end=address)
            return
        for address in (0x899540,0x89adb0,0x899f70,0x899580,0x899610,0x89ace0):
            code=b'\xd9\x05'+struct.pack('<I',0x20b2000)+b'\xc3' if address==0x899610 else b'\xc3'
            self.cpu.mem_write(address,code)
            self.cpu.hook_add(UC_HOOK_CODE,self.read_token,begin=address,end=address)

    def provide_token(self, cpu, address, size, data):
        """提供 9301A0 的种类及负载，类型错误时由原读取器决定是否写入和继续。"""
        if address == 0x899540:
            cpu.reg_write(UC_X86_REG_EAX, 1)
        elif address == 0x9301a0:
            kind, self.token = self.tokens.pop(0) if self.tokens else (0, None)
            cpu.reg_write(UC_X86_REG_EAX, kind)
        elif address in (0x930220, 0x930260):
            cpu.reg_write(UC_X86_REG_EAX, self.token & 0xffffffff)
        elif address == 0x9302a0:
            cpu.mem_write(0x20b2000, struct.pack('<f', self.token))
        elif address in (0x9302e0, 0x930320, 0x930490):
            text = self.token if address != 0x930490 else ''
            buf = (text + '\0').encode('utf-16le')
            pointer = self.allocate(len(buf))
            cpu.mem_write(pointer, buf)
            cpu.reg_write(UC_X86_REG_EAX, pointer)
        elif address == 0xb71070:
            cpu.reg_write(UC_X86_REG_EAX, self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4))

    def allocate_node(self,cpu,address,size,data):
        """替换 operator new 的存储分配；原红黑树插入、去重、排序和向量扩容仍执行。"""
        count=self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4)
        if count<0 or count>65536:raise ValueError('unexpected native allocation')
        cpu.reg_write(UC_X86_REG_EAX,self.allocate(max(1,count)))

    def construct_protected(self,cpu,address,size,data):
        """为动态参数提供原双副本保护值存储；不执行系统锁或更改状态参数值。"""
        receiver=cpu.reg_read(UC_X86_REG_ECX)
        value=self.read_i(self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4)) if address==0x402320 else 0
        if address==0x404350:
            source=self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4)
            at=self.pool[0]+self.read_i(source+4)*4
            value=self.read_i(at)^at^self.key
        self.protect(receiver,value)
        cpu.reg_write(UC_X86_REG_EAX,receiver)

    def write_string(self,destination,text):
        """建立原二十八字节宽字符串布局；分配不替换标签比较与安装指令。"""
        encoded=text.encode('utf-16le')+b'\0\0'
        self.cpu.mem_write(destination,bytes(28))
        if len(text)<=7:
            self.cpu.mem_write(destination+4,encoded)
            capacity=7
        else:
            pointer=self.allocate(len(encoded))
            self.cpu.mem_write(pointer,encoded)
            self.write_i(destination+4,pointer)
            capacity=len(text)
        self.write_i(destination+20,len(text))
        self.write_i(destination+24,capacity)

    def read_token(self,cpu,address,size,data):
        """仅提供已经解析的词元，不根据标签在 Python 决定目的字段或默认值。"""
        stack=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x899540:
            cpu.reg_write(UC_X86_REG_EAX,1)
        elif address==0x899f70:
            return
        elif address==0x89adb0:
            if not self.tokens:
                cpu.reg_write(UC_X86_REG_EAX,0)
            else:
                value=self.tokens.pop(0)
                if not isinstance(value,str) or not value.startswith('['):raise ValueError('expected tag token')
                self.write_string(self.read_i(stack+4),value)
                cpu.reg_write(UC_X86_REG_EAX,1)
        else:
            value=self.tokens.pop(0)
            if address==0x89ace0:
                self.write_string(self.read_i(stack+4),value)
            elif address==0x899580:
                cpu.reg_write(UC_X86_REG_EAX,int(value)&0xffffffff)
            elif address==0x899610:
                self.cpu.mem_write(0x20b2000,struct.pack('<f',value))

    def install(self,tokens):
        """原重置建立所有默认值，再按调用者词元顺序执行原 ATK 标签分派。"""
        self.reset()
        self.tokens=list(tokens)
        self.cpu.mem_write(self.attack,bytes(0x200))
        for field in PROTECTED_FIELDS:self.protect(self.attack+field,0)
        self.write_i(self.attack+0x40,self.sentinel)
        self.cpu.mem_write(self.sentinel,struct.pack('<4I',self.sentinel,self.sentinel,self.sentinel,0)+b'\0\1\0\0')
        self.write_string(self.attack+0x158,'')
        self.call(0x8a19d0,[self.attack,0])
        if self.tokens and not self.typed:raise ValueError('tokens not consumed')
        return {hex(field):self.call(0x402180,[],receiver=self.attack+field)&0xffffffff for field in PROTECTED_FIELDS}

    def armor_rates(self, categories):
        """执行 4FD290 中的原类别查询、4FB5B0 和三个标志写入。"""
        from unicorn.x86_const import UC_X86_REG_EDI, UC_X86_REG_EBP, UC_X86_REG_EIP
        self.reset()
        frame, items = 0x200e000, 0x20b4000
        for i, category in enumerate(categories):
            self.write_i(items + 4*i, category)
        self.write_i(self.actor + 0x1f8, items if categories else 0)
        self.write_i(self.actor + 0x1fc, items + 4*len(categories) if categories else 0)
        self.cpu.reg_write(UC_X86_REG_EDI, self.actor)
        self.cpu.reg_write(UC_X86_REG_EBP, frame)
        self.cpu.reg_write(UC_X86_REG_ESP, frame - 0x200)
        self.cpu.emu_start(0x4fde4d, 0x4fdeb1, count=10000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x4fdeb1
        return list(map(bool, self.cpu.mem_read(frame - 0x121, 3)))

    def snapshot(self):
        """读取原实际安装结果、红黑树和动态参数；期待值不由标签反向拼装。"""
        def integer(field):
            """通过原保护整数 getter 解码并检查双副本。"""
            return self.call(0x402180,[],receiver=self.attack+field)
        def floating(field):
            """保护包装保留浮点位模式，转换只为结构输出。"""
            return struct.unpack('<f',struct.pack('<I',integer(field)&0xffffffff))[0]
        integer_fields={'absolute_damage':8,'damage_bonus':0x10,'push_aside':0xf0,'lift_up':0xf8,
                        'knuck_back':0x118,'bounce':0x130,'hit_integer':0x180,'ignore_super_armor':0x194,'ignore_weight':0x19c}
        float_fields={'damage':0,'critical_hit':0x100,'stuck':0x108,'human_active_status_rate':0xe4,
                      'human_damage_rate':0x140,'fort_damage_rate':0x148,'monster_damage_rate':0x150,'hit_scale':0x188,
                      'additional_back_critical_hit':0x1b4,'damage_rate_percent':0x1bc}
        boolean_fields={'weapon_damage_apply':0x1c,'attack_myself':0x24,'attack_friend':0x2c,'attack_enemy':0x34,
                        'stuck_prob_increase':0x110,'ignore_defense':0x138,'hp_drain':0x1a4,'mp_drain':0x1ac}
        result={name:integer(field) for name,field in integer_fields.items()}
        result.update({name:floating(field) for name,field in float_fields.items()})
        result.update({name:bool(integer(field)) for name,field in boolean_fields.items()})
        result.update({name:self.read_i(self.attack+field) for name,field in
                       [('attack_type',0x18),('damage_reaction',0xec),('attack_direction',0x174),('hit_attack_type',0x178),('hit_direction',0x190)]})
        result['weakness']=[floating(0x120),floating(0x128)]
        result['blood']=bool(self.cpu.mem_read(self.attack+0x17c,1)[0])
        result['is_hit_number_increasing']=bool(self.cpu.mem_read(self.attack+0x1c4,1)[0])
        length=self.read_i(self.attack+0x16c)
        pointer=self.attack+0x15c if self.read_i(self.attack+0x170)<8 else self.read_i(self.attack+0x15c)
        result['hit_wav']=bytes(self.cpu.mem_read(pointer,length*2)).decode('utf-16le')
        result['active_status']=[]
        for index in range(3):
            first=self.read_i(self.attack+0xb8+index*16);last=self.read_i(self.attack+0xbc+index*16)
            parameters=[self.call(0x402180,[],receiver=at) for at in range(first,last,8)]
            result['active_status'].append(dict(status=self.read_i(self.attack+0x48+index*4),probability=floating(0x54+index*8),
                                               level=integer(0x6c+index*8),duration=integer(0x9c+index*8),parameters=parameters))
        elements=[]
        def visit(node):
            """按原树的实际左/右节点顺序读取已去重的属性编号。"""
            if self.cpu.mem_read(node+0x11,1)[0]:return
            visit(self.read_i(node));elements.append(self.read_i(node+0xc));visit(self.read_i(node+8))
        visit(self.read_i(self.sentinel+4))
        result['elemental_properties']=elements
        return result
