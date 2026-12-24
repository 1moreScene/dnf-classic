"""隔离执行4ADA00末动作登记边界，保留原虚接口和51F090实参顺序。"""
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EBP,UC_X86_REG_EDI,UC_X86_REG_ESI,UC_X86_REG_ESP,UC_X86_REG_ECX
from reference_game_windows_exe import OriginalGameWindows


def pooled_registration():
    """无论父网络域为21还是222，4ADB00实际登记新对象为21并复用父UID。"""
    m=OriginalGameWindows();parent,child,world=m.manager,m.manager+0x1000,m.manager+0x3000
    m.write(parent,0xD4CB04);m.write(parent+0xBC,42);m.write(parent+0xD4,world)
    m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0x51F090,bytes.fromhex('c21c00'))
    calls=[]

    def record(cpu,address,size,user):
        """仅隔离场景登记本体，七实参及其getter仍由原移除代码准备。"""
        if address==0x51F090:
            sp=cpu.reg_read(UC_X86_REG_ESP)
            calls.append(dict(world=cpu.reg_read(UC_X86_REG_ECX),arguments=[m.read(sp+4+i*4) for i in range(7)]))

    m.cpu.hook_add(UC_HOOK_CODE,record)
    rows=[]
    for network in (0x21,0x222):
        calls.clear();m.write(parent+0xB8,network)
        for register,value in ((UC_X86_REG_ESI,parent),(UC_X86_REG_EDI,child),(UC_X86_REG_EBP,m.stack+512),(UC_X86_REG_ESP,m.stack)):
            m.cpu.reg_write(register,value)
        m.cpu.emu_start(0x4ADB00,0x4ADB23,count=1000)
        rows.append(dict(parent_network=network,parent_uid=42,calls=list(calls)))
    return rows
