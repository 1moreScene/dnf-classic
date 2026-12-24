"""6DC730 原职业允许位分支；共同前置与数值容器为明确外部边界。"""
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ECX,UC_X86_REG_EIP,UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows


def collect():
    """站立与跑动的控制权/技能输入门逐项执行，原全技能表不能被现有后端支持数反向裁剪。"""
    m=OriginalGameWindows();table,actor,skill=(m.manager+n for n in (0,0x1000,0x8000))
    m.write(actor,table);m.write(table+0x6A0,m.stop+0x100)
    for address,code in [(m.stop+0x100,'c20400'),(0x4A8E70,'c3'),(0x4DC850,'c3'),
            (0x402180,'8b01c3'),(0x5619D0,'c20400')]:m.cpu.mem_write(address,bytes.fromhex(code))
    controls=True;current=None;enabled=[]

    def boundary(cpu,address,size,user):
        """技能查找和允许位写回仅记录原列号，主 switch 与门判断保持原指令。"""
        nonlocal current
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x4A8E70:cpu.reg_write(UC_X86_REG_EAX,int(controls))
        elif address==m.stop+0x100:
            current=m.read(sp+4);cpu.reg_write(UC_X86_REG_EAX,skill)
        elif address==0x5619D0:enabled.append([current,m.read(sp+4)])

    m.cpu.hook_add(UC_HOOK_CODE,boundary)
    rows=[]
    for state in (0,11):
        for controls in (False,True):
            for allowed in (False,True):
                m.write(actor+0x1E20,state);m.cpu.mem_write(actor+0x2C7F,bytes([allowed]));enabled.clear()
                m.call(0x6DC730,actor);assert m.cpu.reg_read(UC_X86_REG_EIP)==m.stop
                if controls and allowed:
                    assert {9,12,20,37,40,58,80,83,86,90} <= {index for index,value in enabled if value==1}
                else:assert not enabled
                rows.append(dict(state=state,controls=controls,skill_input_allowed=allowed,enabled=list(enabled)))
    return rows


if __name__=='__main__':
    import json
    print(json.dumps(collect(),indent=2))
