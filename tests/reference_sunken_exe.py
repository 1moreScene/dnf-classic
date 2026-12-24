"""隔离执行 CNSunkenRock 的原初始化、更新、前景重绘；动态转换结果由已核对的 RTTI 域提供。"""
from reference_game_windows_exe import OriginalGameWindows
from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_EAX
from unicorn import UC_HOOK_CODE


def machine():
    """只替换外部虚接口、音频和网络边界；原分支、偏移循环、标志与常量不改写。"""
    m=OriginalGameWindows()
    table,obj,ani,parent=(m.manager+n for n in (0,0x1000,0x5000,0x6000))
    m.write(obj,table)
    m.write(obj+0xD8,ani)
    m.write(m.manager+0x7000,parent)
    for offset,stub,code in (
        (0x98,0x100,b'\xb8'+(321).to_bytes(4,'little')+b'\xc3'),
        (0x9C,0x200,b'\xb8'+(230).to_bytes(4,'little')+b'\xc3'),
        (0xA0,0x300,bytes.fromhex('33c0c3')),
        (0xCC,0x400,bytes.fromhex('b801000000c3')),
        (0x100,0x500,b'\xb8'+ani.to_bytes(4,'little')+b'\xc3'),
        (0x198,0x600,b'\xa1'+(m.manager+0x7000).to_bytes(4,'little')+b'\xc3'),
        (0x118,0x700,bytes.fromhex('c21000')),
        (0x1A4,0x800,bytes.fromhex('c20400')),
        (0x170,0x900,bytes.fromhex('c681bc0100000133c0c20400')),
    ):
        m.write(table+offset,m.stop+stub)
        m.cpu.mem_write(m.stop+stub,code)
    m.cpu.mem_write(0x4AAE90,b'\xc3')
    m.cpu.mem_write(0x4FA3A0,b'\xc3')
    m.cpu.mem_write(0xC5BA03,b'\xc3')
    m.cpu.mem_write(0x537A00,bytes.fromhex('8b4424040500100000c20400'))
    m.cpu.mem_write(0x4A8E70,b'\xa1'+(m.manager+0x7004).to_bytes(4,'little')+b'\xc3')
    return m,table,obj,ani,parent


def frames():
    """比较四类父对象、三种角色、控制权、帧和结束位，并保留第二次更新的真实结果。"""
    m,table,obj,ani,parent=machine()
    events=[]

    def record(cpu,address,size,user):
        """在原接口记录选择的攻击、音频、网络创建实参；类型转换接口只消费本轮类输入。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0xC5BA03:
            target=m.read(sp+16)
            selected=m.read(m.manager+0x7008)
            cpu.reg_write(UC_X86_REG_EAX,parent if target==selected else 0)
        elif address==m.stop+0x700:
            pointer=m.read(sp+4)
            tag=bytes(cpu.mem_read(pointer,80)).decode('utf-16le').split('\0')[0]
            events.append(dict(sound=tag))
        elif address==m.stop+0x800:
            events.append(dict(attack=m.read(sp+4)-0x1000))
        elif address==0x4FA3A0:
            events.append(dict(creation=[m.read(sp+4+i*4) for i in range(12)]))

    m.cpu.hook_add(UC_HOOK_CODE,record)
    rows=[]
    for name,descriptor in ((None,0),('CNSteelMaster',0xFE68F4),('CNClayMaster',0xFE68D8),('CNMasterDogri',0xFE2100)):
        m.write(m.manager+0x7008,descriptor)
        for role in (0,3,8):
            m.write(parent+0x2268,role)
            for controls in (False,True):
                m.write(m.manager+0x7004,int(controls))
                for frame in (0,6,7):
                    for finished in (False,True):
                        m.write(obj+0x1BC,0)
                        m.cpu.mem_write(obj+0x87C,b'\0\0')
                        m.write(ani+0xF8,frame)
                        m.write(ani+0x168,0x20 if finished else 0)
                        events.clear()
                        m.call(0x6BE570,obj)
                        first=list(events)
                        dead=bool(m.read(obj+0x1BC))
                        events.clear()
                        m.call(0x6BE570,obj)
                        rows.append(dict(parent=name,role=role,controls=controls,frame=frame,finished=finished,
                                         first=first,second=list(events),dead=dead))
    assert sum(sum('creation' in e for e in r['first']) for r in rows)==24
    return rows


def initialization():
    """执行 6BE760 的 BC7400 和安全浮点写入，记录原层号及 +7C8 的创建声音字面量。"""
    m,table,obj,_,_=machine()
    values,manager,pool_a,pool_b=(m.manager+n for n in (0x8000,0x9000,0xA000,0xB000))
    m.write(obj+0x208,values)
    m.write(obj+0x20C,values+12)
    m.write(obj+0x5DC,0)
    m.write(obj+0xF4,values+0x100)
    m.write(values+0x100,0x123456)
    m.write(0x1298BC8,manager)
    m.write(0x1298BCC,0x13579246)
    m.write(manager+0x44,pool_a,pool_b)
    m.write(table+0x1D8,0x43E640)
    m.write(table+0x104,m.stop+0xA00)
    m.cpu.mem_write(m.stop+0xA00,bytes.fromhex('c22800'))
    m.cpu.mem_write(0x403410,bytes.fromhex('c20800'))
    inputs=[]

    def record(cpu,address,size,user):
        """附层和字符串赋值只记录参数，不替代原插值、存储或旗标初始化。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0xA00:
            inputs.append(dict(layer=[m.read(sp+4+i*4) for i in range(10)]))
        elif address==0x403410:
            pointer=m.read(sp+4)
            inputs.append(dict(sound=bytes(cpu.mem_read(pointer,80)).decode('utf-16le').split('\0')[0]))

    m.cpu.hook_add(UC_HOOK_CODE,record)
    rows=[]
    for data in ((40,0,0),(40,100,200)):
        m.write(values,*data)
        for level in (1,20,40,58):
            inputs.clear()
            m.call(0x6BE760,obj,level)
            bits=m.read(pool_a)^pool_a^0x13579246
            import struct
            rows.append(dict(data=data,level=level,damage=struct.unpack('<f',bits.to_bytes(4,'little'))[0],events=list(inputs)))
    return rows


def overlays():
    """执行 6BE4F0；仅前景且 dynamic_cast 为 Dogri 时调用原 AD8760 的十项绘制参数。"""
    m,_,obj,_,parent=machine()
    m.cpu.mem_write(0xAD8760,bytes.fromhex('c22800'))
    rendered=[]

    def record(cpu,address,size,user):
        """记录原颜色、效果和翻转参数，渲染接口不反向影响类型或前后景门。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0xC5BA03:
            cpu.reg_write(UC_X86_REG_EAX,parent if m.read(m.manager+0x7008) else 0)
        elif address==0xAD8760:
            rendered.append([m.read(sp+4+i*4) for i in range(10)])

    m.cpu.hook_add(UC_HOOK_CODE,record)
    rows=[]
    for dogri in (False,True):
        m.write(m.manager+0x7008,int(dogri))
        for front in (False,True):
            for mirror in (False,True):
                rendered.clear()
                m.call(0x6BE4F0,obj,int(front),101,202,int(mirror))
                rows.append(dict(dogri=dogri,front=front,mirror=mirror,rendered=list(rendered)))
    assert sum(bool(r['rendered']) for r in rows)==2
    return rows
