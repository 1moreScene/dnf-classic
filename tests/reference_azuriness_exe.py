"""执行原 CNAzuriness 的攻击帧门，记录 +2CC 完整实参及两端声音。"""
from reference_game_windows_exe import OriginalGameWindows
from unicorn.x86_const import UC_X86_REG_ESP
from unicorn import UC_HOOK_CODE


def frames():
    """第三帧是大于等于；偏移的 X/Y/Z 不根据反编译嵌套实参的显示顺序推测。"""
    m=OriginalGameWindows()
    table,obj,ani,data=(m.manager+n for n in (0,0x1000,0x5000,0x6000))
    m.write(obj,table)
    m.write(obj+0xD8,ani)
    m.write(obj+0x208,data)
    m.write(obj+0x20C,data+12)
    m.write(data,30516,3,50)
    m.write(obj+0x1E20,8)
    m.write(obj+0x20DC,0)
    m.write(table+0x1D8,0x43E640)
    for offset,stub,code in ((0x2CC,0x100,'c23400'),(0x118,0x200,'c21000')):
        m.write(table+offset,m.stop+stub)
        m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0x50D200,b'\xc3')
    m.cpu.mem_write(0x4A8E70,b'\xa1'+(m.manager+0x7000).to_bytes(4,'little')+b'\xc3')
    created,sounds=[],[]

    def record(cpu,address,size,user):
        """外部创建和音频只记录；保留原标志消费与两个席位的不同执行分支。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x100:
            created.append([m.read(sp+4+4*i) for i in range(13)])
        elif address==m.stop+0x200:
            pointer=m.read(sp+4)
            sounds.append(bytes(cpu.mem_read(pointer,80)).decode('utf-16le').split('\0')[0])

    m.cpu.hook_add(UC_HOOK_CODE,record,begin=m.stop+0x100,end=m.stop+0x200)
    rows=[]
    for controls in (False,True):
        m.write(m.manager+0x7000,int(controls))
        for frame in (-1,0,2,3,4,10):
            for armed in (False,True):
                m.write(obj+0x3008,int(armed))
                m.write(ani+0xF8,frame)
                created.clear();sounds.clear()
                m.call(0x872DB0,obj)
                first,first_sounds=list(created),list(sounds)
                m.call(0x872DB0,obj)
                assert created==first and sounds==first_sounds
                rows.append(dict(controls=controls,frame=frame,armed=armed,created=first,sounds=first_sounds))
    assert any(r['created']==[[30516,0,0,0,60,0,50,4,0,0,0,0,0]] for r in rows)
    return rows
