"""执行原 SKL 次数、主动/被动及自动标志的完整安装分支，词元提供器不分配目的字段。"""
from __future__ import annotations
import struct
from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI, UC_X86_REG_ESP
from reference_damage_rules_exe import OriginalDamageRules

BRANCHES = {'[limit count]':0x91e1b2, '[auto limit count reduce]':0x91e22d,
            '[auto cooltime apply]':0x91e361, '[league ban]':0x91e2a8, '[type]':0x91dc8c}


class OriginalSkillDeclarations(OriginalDamageRules):
    """原 vector 清空、保护整数写入、枚举比较和重复覆盖均执行原指令。"""
    def declarations(self, declarations):
        """按原分派顺序运行至下一标签边界，保留真实原始安装结果。"""
        self.reset(); declaration = 0x20b5000
        self.cpu.mem_write(declaration, bytes(0x400))
        for offset, value in [(0x1d8,1), (0x200,1), (0x318,0), (0x70,0)]: self.protect(declaration + offset, value)
        for tag, values in declarations:
            self.tokens = list(values); stack = 0x200e000
            self.cpu.mem_write(stack - 0x400, bytes(0x400))
            self.cpu.reg_write(UC_X86_REG_EBP, stack); self.cpu.reg_write(UC_X86_REG_ESP, stack - 0x400)
            self.cpu.reg_write(UC_X86_REG_EDI, declaration); self.cpu.reg_write(UC_X86_REG_EBX, 0)
            self.cpu.emu_start(BRANCHES[tag], 0x91ed1b, count=1000000)
            if self.tokens: raise ValueError('native skill declaration tokens remain')
        start = self.read_i(declaration + 0x1cc); end = self.read_i(declaration + 0x1d0)
        return dict(limit_count=[self.call(0x402180, [], receiver=at) for at in range(start, end, 8)],
                    auto_limit_count_reduce=self.call(0x402180, [], receiver=declaration + 0x1d8),
                    auto_cooltime_apply=self.call(0x402180, [], receiver=declaration + 0x200),
                    league_ban=self.call(0x402180, [], receiver=declaration + 0x318),
                    skill_type=['Active','Passive'][self.call(0x402180, [], receiver=declaration + 0x70)])
