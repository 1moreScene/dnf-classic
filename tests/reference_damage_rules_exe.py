"""执行原参数分派内的完整安装块，只提供词元和原保护值池。"""
from __future__ import annotations
import struct
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_EBP,UC_X86_REG_EDI,UC_X86_REG_ESP,UC_X86_REG_FPCW
from reference_attack_info_exe import OriginalAttackInfo

FORMULA_ADDRESSES=[0x114f074,0x114efec,0x114f02c,0x114f014,0x114f04c,0x114f00c,
                   0x114f024,0x114f01c,0x114f06c,0x114f054,0x114f05c,0x114f084,0x114f094,
                   0x114eff4,0x114f044,0x114f07c,0x114f03c,0x114f064,0x114f08c]


class OriginalDamageRules(OriginalAttackInfo):
    """原 404540 写入器及所有浮点/整数转换照常执行，不在 Python 分配目的字段。"""
    def read_token(self,cpu,address,size,data):
        """数值表遇到标签边界时原成功标记清零，保留未消费标签。"""
        if address not in (0x899580,0x899610):return super().read_token(cpu,address,size,data)
        pointer=self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4)
        available=bool(self.tokens)
        if pointer:self.cpu.mem_write(pointer,bytes([available]))
        value=self.tokens.pop(0) if available else 0
        if address==0x899580:
            # 浮点词元输入先写回 f32，再向零截断，沿用原读取器已单独验证的契约。
            value=int(struct.unpack('<f',struct.pack('<f',value))[0]) if isinstance(value,float) else value
            cpu.reg_write(UC_X86_REG_EAX,value&0xffffffff)
        else:self.cpu.mem_write(0x20b2000,struct.pack('<f',value))

    def block(self,start,end,values):
        """从原分支首条有效指令运行到其下一分派边界，保留原安装循环和原调用。"""
        self.tokens=list(values);stack=0x200e000
        self.cpu.reg_write(UC_X86_REG_EBP,stack);self.cpu.reg_write(UC_X86_REG_ESP,stack-0x400)
        self.cpu.reg_write(UC_X86_REG_EDI,0);self.cpu.reg_write(UC_X86_REG_FPCW,0x27f)
        self.cpu.emu_start(start,end,count=1000000)
        if self.tokens:raise ValueError('original parameter block did not consume all tokens')

    def parameters(self,formula,pvp):
        """原默认保护槽清零后，按声明顺序安装，最后通过原 getter 读取实际槽位。"""
        self.reset()
        addresses=FORMULA_ADDRESSES+[0x108c988,0x108c990,0x108c998]+[0x1092760+i*8 for i in range(10)]
        for address in addresses:self.protect(address,0)
        for values in formula:self.block(0x44c03f,0x44d579,values)
        for values in pvp:self.block(0x44d0ef,0x44d579,values)
        def floating(address):
            """读取实际保护浮点位模式，而非使用标签输入回填期待值。"""
            bits=self.call(0x402180,[],receiver=address)&0xffffffff
            return struct.unpack('<f',struct.pack('<I',bits))[0]
        return dict(formula=[floating(address) for address in FORMULA_ADDRESSES],
                    pvp_aerial_reduction=floating(0x108c988),
                    pvp_hp_thresholds=[floating(0x1092760+i*16) for i in range(5)],
                    pvp_hp_reductions=[floating(0x1092768+i*16) for i in range(5)])
