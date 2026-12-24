"""固定 EXE 的 CNVapor 帧回调、法阵实参和世界数量门；只替换外部对象接口。"""
from reference_game_windows_exe import OriginalGameWindows
from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_ECX, UC_X86_REG_EAX
from unicorn import UC_HOOK_CODE


def frames():
    """保留 870CF0 的标志与帧分支，完整捕获 86F0B0 给 4FAB70 的十六项实参。"""
    m=OriginalGameWindows()
    table,obj,ani,data,world,play,dungeon=(m.manager+n for n in (0,0x1000,0x5000,0x6000,0x7000,0x8000,0x9000))
    ptl=m.manager+0xA000
    m.write(obj,table);m.write(obj+0xD8,ani);m.write(obj+0xD4,world)
    m.write(world+0x114,play);m.write(play+0x94,dungeon);m.write(dungeon+0xB8,58)
    m.write(obj+0x208,data);m.write(obj+0x20C,data+48)
    m.write(data,-10,1,4,300,30513,30514,30515,30000,15000,1061,25,50)
    m.write(obj+0x500,321,230,1)
    m.write(obj+0x1E20,8)
    m.write(table+0x1D8,0x43E640)
    for slot,stub,code in (
        (0x98,0x100,'8b8100050000c3'),(0x9C,0x200,'8b8104050000c3'),
        (0xCC,0x300,'8b8108050000c3'),(0x2CC,0x400,'c23400'),
        (0x2D4,0x500,'b8'+ptl.to_bytes(4,'little').hex()+'c20400'),
        (0x1D0,0x600,'b864000000c3'),(0x2DC,0x700,'c24000')):
        m.write(table+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0x4A8E70,b'\xa1'+(m.manager+0xB000).to_bytes(4,'little')+b'\xc3')
    for entry in (0x8703B0,0x870290,0x8704D0,0x870650,0x50D200,0xBC3C70):
        m.cpu.mem_write(entry,b'\xc3')
    m.cpu.mem_write(0xBC3BF0,bytes.fromhex('c20800'))
    m.cpu.mem_write(0x4A6830,bytes.fromhex('b801000000c3'))
    created,timers,positions=[],[],[]

    def record(cpu,address,size,user):
        """可通行点查询只写外部结果，原调用的前方 75、尝试数和等级读取仍实际执行。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address in (m.stop+0x400,m.stop+0x700):
            n=13 if address==m.stop+0x400 else 16
            args=[m.read(sp+4+4*i) for i in range(n)]
            if n==13 and args[2]==ptl:args[2]='bubble.ptl'
            created.append(dict(slot='2CC' if n==13 else '2DC',args=args))
        elif address==0x4A6830:
            args=[m.read(sp+4+4*i) for i in range(6)]
            positions.append(args[3:])
            m.write(args[1],args[3]);m.write(args[2],args[4])
        elif address==0xBC3BF0:
            timers.append([cpu.reg_read(UC_X86_REG_ECX)-obj,m.read(sp+4),m.read(sp+8)])

    m.cpu.hook_add(UC_HOOK_CODE,record)
    rows=[]
    for state in (0,8):
        m.write(obj+0x1E20,state)
        for slot in range(6):
            m.write(obj+0x20DC,slot)
            for controls in (False,True):
                m.write(m.manager+0xB000,int(controls))
                for right in (False,True):
                    m.write(obj+0x508,int(right))
                    for frame in (-1,0,1,2,4,5,8):
                        for armed in (False,True):
                            m.write(ani+0xF8,frame);m.write(obj+0x3008,int(armed))
                            created.clear();timers.clear();positions.clear()
                            m.call(0x870CF0,obj)
                            first=(list(created),list(timers),list(positions))
                            m.call(0x870CF0,obj)
                            assert first==(created,timers,positions)
                            rows.append(dict(state=state,attack=slot,controls=controls,right=right,frame=frame,armed=armed,
                                             created=first[0],timers=first[1],positions=first[2]))
    assert any(r['created']==[dict(slot='2DC',args=[1061,100,58,396,230,0,1,2,0,0,65535,0,0,0,0,0])] for r in rows)
    return rows


def gates():
    """执行四个数量/距离/独立计时门，保留未按来源或队伍过滤的原场景扫描。"""
    m=OriginalGameWindows()
    table,obj,data,world,items,kinds,manager,pool_a,pool_b=(m.manager+n for n in
        (0,0x1000,0x5000,0x6000,0x7000,0x8000,0x9000,0xA000,0xB000))
    m.write(obj,table);m.write(obj+0xD4,world);m.write(obj+0x208,data);m.write(obj+0x20C,data+48)
    m.write(data,-10,1,4,300,30513,30514,30515,30000,15000,1061,25,50)
    m.write(obj+0x2610,kinds);m.write(table+0x1D8,0x43E640)
    m.write(0x1298BC8,manager);m.write(0x1298BCC,0x13579246);m.write(manager+0x44,pool_a,pool_b)
    m.write(table+8,m.stop+0x100);m.cpu.mem_write(m.stop+0x100,bytes.fromhex('8b4424048b8000050000c20800'))
    m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0xBC3B90,b'\xa1'+(m.manager+0xC000).to_bytes(4,'little')+b'\xc3')
    rows=[]
    for entry,slot,index,threshold in ((0x870290,2,30514,4),(0x8703B0,3,30513,1),
                                     (0x8704D0,4,30515,30000),(0x870650,5,1061,15000)):
        m.write(obj+0x3010+0x28,30000);m.write(obj+0x3040+0x28,15000)
        for count in (0,1,2,3,4,5):
            m.write(world+0x90,items,items+count*4)
            for n in range(count):
                item=m.manager+0x10000+n*0x1000;m.write(items+4*n,item);m.write(item+0x1D8,index)
            for elapsed in (0,threshold-1,threshold,threshold+1):
                m.write(m.manager+0xC000,elapsed)
                for distance in (299,300,301):
                    for n in range(count):m.write(m.manager+0x10000+n*0x1000+0x500,distance)
                    for i in range(6):
                        m.write(kinds+i*0x60+4,i)
                        for pool in (pool_a,pool_b):
                            at=pool+i*4;m.write(at,at^0x13579246^1)
                    m.call(entry,obj)
                    enabled=bool(m.read(pool_a+4*slot)^(pool_a+4*slot)^0x13579246)
                    rows.append(dict(slot=slot,index=index,count=count,elapsed=elapsed,distance=distance,enabled=enabled))
    return rows
