"""运行原 4CA0D0 死亡入口，保留原物理及主体保留/暂停调用。"""
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ESP
from reference_action_entry_exe import OriginalActionEntry
from reference_attack_info_exe import OriginalAttackInfo


class OriginalDeathEntry(OriginalActionEntry):
    """当前初始场景无来源对象、无附加效果；这两个边界不冒充已实现的结算。"""
    def __init__(self):
        """只替换场景来源解析和碰撞开关接口，死亡入口及公共移动保持原指令。"""
        super().__init__();self.cpu.mem_write(0x4bb120,b'\x31\xc0\xc3')
        for slot,kind in [(0x2ec,'hit_enabled'),(0x2f4,'attack_enabled')]:
            at=self.code+0x9800+slot;self.cpu.mem_write(at,b'\xc2\x04\x00');self.write_i(self.actor_table+slot,at);self.entry_callbacks[at]=kind
            self.cpu.hook_add(UC_HOOK_CODE,self.entry_external,begin=at,end=at)

    def configure_additional(self,case):
        """对象内宽字符串的数据位于 +1FF8；当前附加效果容器明确为空。"""
        OriginalAttackInfo.write_string(self,self.actor+0x1ff4,'SM_DIE')
        self.write_i(self.actor+0x1b90,0x20b9000);self.write_vector(0x20b9000,[],4,self.write_i)

    def entry_external(self,cpu,address,size,data):
        """观察原虚接口实际关闭受击和攻击，声音及暂停沿用基础夹具。"""
        kind=self.entry_callbacks[address]
        if kind in ['hit_enabled','attack_enabled']:
            self.calls.append([kind,bool(self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4))]);cpu.reg_write(UC_X86_REG_EAX,0)
        else:super().entry_external(cpu,address,size,data)
