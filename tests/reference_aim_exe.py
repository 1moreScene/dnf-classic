"""隔离执行原 4DCC00/4E43F0，包括原 BD2F20 生成的三角函数表。"""
from itertools import product
from reference_game_windows_exe import OriginalGameWindows
from unicorn.x86_const import UC_X86_REG_EAX
from unicorn import UC_HOOK_CODE


def machine():
    """只替换分配器及外部对象虚接口，不替换原扇区、最近目标、角度或整数截断。"""
    m=OriginalGameWindows()
    m.cpu.mem_write(0xC487F8,b'\xc3')

    def allocate(cpu,address,size,user):
        """三角函数表需要完整 360 项空间，与窗口小节点分配分开。"""
        cpu.reg_write(UC_X86_REG_EAX,m.cursor)
        m.cursor+=0x600

    m.cpu.hook_add(UC_HOOK_CODE,allocate,begin=0xC487F8,end=0xC487F8)
    m.call(0xBD2F20,0)
    table,source,world,array=(m.manager+n for n in (0,0x1000,0x2000,0x3000))
    m.write(source,table)
    m.write(world+0x90,array)
    for offset,stub,code in (
        (0x98,0x100,'8b8100050000c3'),(0x9C,0x200,'8b8104050000c3'),
        (0xA0,0x300,'8b8108050000c3'),(0xCC,0x400,'8b810c050000c3'),
        (0x1A0,0x500,'8d8100060000c3'),(0xF0,0x600,'8b8124050000c3'),
        (0x2C,0x700,'8b8114050000c20400'),(0x400,0x800,'8b8120050000c3'),
    ):
        m.write(table+offset,m.stop+stub)
        m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.write(table+0x60,m.stop+0x900)
    m.cpu.mem_write(m.stop+0x900,b'\xb8'+world.to_bytes(4,'little')+b'\xc3')
    m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0x4FB700,bytes.fromhex('8b4424048b8018050000c20400'))
    return m,table,source,world,array


def scenarios():
    """覆盖普通水平辅助和三叉戟俯仰三十度，附带同距顺序、死亡、敌我及范围边缘。"""
    rows=[]
    for right,pitch,yaw,(x,y,z) in product((False,True),(0,30),(0,20),(
        (0,0,0),(1,0,0),(10,0,-60),(25,0,-60),(50,0,-60),(100,0,-60),
        (100,29,0),(100,-29,0),(100,30,0),(100,-30,0),
        (100,0,59),(100,0,60),(100,0,61),(400,0,0),(401,0,0),(600,0,0),
    )):
        rows.append(dict(right=right,base=[yaw,pitch],limits=[15,0],range=400,
                         size=[150,120,90] if pitch else [30,30,30],origin=[0,0,60 if pitch else 0],
                         targets=[dict(position=[x if right else -x,y,z],footprint=[10,5],height=60,active=True,enemy=True,dead=False)]))
    for right in (False,True):
        sign=1 if right else -1
        for positions in ([],[[100*sign,10,0],[200*sign,-10,0]],[[100*sign,-10,0],[100*sign,10,0]],[[100*sign,10,0],[100*sign,-10,0]]):
            for rejected in (None,'active','enemy','dead'):
                targets=[dict(position=p,footprint=[10,5],height=60,active=True,enemy=True,dead=False) for p in positions]
                if targets and rejected:targets[0][rejected]=rejected=='dead'
                rows.append(dict(right=right,base=[0,0],limits=[15,0],range=400,size=[30,30,30],origin=[0,0,0],targets=targets))
    return rows


def collect():
    """每个场景执行真实选择器，同时返回原窄阶段各目标是否落在辅助扇区内。"""
    m,table,source,world,array=machine()
    out=m.manager+0x4000
    rows=[]
    for row in scenarios():
        targets=[]
        m.write(source+0x50C,int(row['right']))
        for i,t in enumerate(row['targets']):
            target=m.manager+0x5000+i*0x1000
            m.write(target,table)
            m.write(target+0x500,*t['position'])
            m.write(target+0x514,int(t['active']),int(t['enemy']),0,int(t['dead']),t['height'])
            m.write(target+0x608,t['footprint'][0])
            m.write(target+0x610,t['footprint'][1])
            targets.append(target)
        m.write(array,*targets)
        m.write(world+0x94,array+4*len(targets))
        args=[*row['origin'],*row['base'],*row['limits'],row['range'],*row['size']]
        accepted=[bool(m.call(0x4DCC00,0,source,t,*args)&255) for t in targets]
        selected=m.call(0x4E43F0,0,out,out+4,source,*row['origin'],*row['base'],*row['limits'],-1,row['range'],*row['size'])
        signed=lambda v:v-0x100000000 if v&0x80000000 else v
        rows.append(dict(row,accepted=accepted,selected=targets.index(selected) if selected else None,
                         delta=[signed(m.read(out)),signed(m.read(out+4))]))
    assert any(r['delta']!=[0,0] for r in rows)
    return rows
