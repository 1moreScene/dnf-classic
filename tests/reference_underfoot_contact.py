"""同版原入口回放，隔离世界对象、公共动画和 15h 创建出口。"""
from itertools import product
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EAX, UC_X86_REG_ESP, UC_X86_REG_EIP
from reference_game_windows_exe import OriginalGameWindows


def contact_trace():
    """保留真实 +268、+274、朝向选择、状态参数和头骨剩余数。"""
    m = OriginalGameWindows()
    table, obj, other, ptl = (m.manager + n for n in (0, 0x1000, 0x6000, 0xa000))
    m.write(obj, table)
    m.write(other, table)
    calls = {0x4a8e70: ('control', 0), 0x4496a0: ('init', 0), 0x521ae0: ('x', 1),
             0x4ac520: ('object_base', 3), 0x507fa0: ('monster_base', 3),
             0x407070: ('append', 1), 0x557bf0: ('free', 0)}
    for slot, name, argc in ((0x1cc,'team',1),(0x4c,'motion',0),(0x108,'remove',1),(0x170,'end',1),
                             (0x2cc,'create',13),(0x2d4,'particle',1),(0x2c,'character',1),(0xa0,'z',0),
                             (0x30c,'can_grab',2),(0x23c,'state',0),(0x40,'network',0),(0x44,'uid',0),
                             (0x2a0,'request',5)):
        pc = m.stop+0x1000+slot*4
        m.write(table+slot, pc)
        calls[pc] = name, argc
    values = dict(network=0x111, uid=37, particle=ptl)
    events = []

    def callback(cpu, pc, size, data):
        """虚接口只提供外界输入或记录实参，原类字段由原指令维护。"""
        name, argc = calls[pc]
        me = cpu.reg_read(UC_X86_REG_ECX)
        sp = cpu.reg_read(UC_X86_REG_ESP)
        args = [m.read(sp+i*4) for i in range(1, argc+1)]
        if name == 'motion':
            value = me
        elif name == 'x':
            value = values['source'] if me == other else 300
        else:
            value = values.get(name, 1)
        if name == 'create':
            assert args[0:2] == [30095, 0] and args[3:7] == [0,4,0,40]
            events.append(['create', args[7]])
        if name in ('remove','end'):
            events.append([name])
        if name == 'character':
            assert args == [0x111]
        if name == 'append':
            events.append([name,m.read(args[0])])
        if name == 'request':
            events.append([name,args[0]])
        cpu.reg_write(UC_X86_REG_EAX, value)

    for pc, (_, argc) in calls.items():
        m.cpu.mem_write(pc, bytes([0xc2, argc*4, 0]))
        m.cpu.hook_add(UC_HOOK_CODE, callback, begin=pc, end=pc)

    def run(pc, *args):
        """入口必须正常返回，保留堆栈异常以便定位错误的虚接口签名。"""
        m.call(pc,obj,*args)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop

    piles, spiders = [], []
    for control, source in product(range(2), (250,300,350)):
        values.update(control=control,source=source)
        run(0x62f350)
        for n in range(1,7):
            events.clear()
            run(0x62f4c0,other,0,n%2)
            piles.append([control,source,n,m.read(obj+0x948),events[:]])
    for control, character, z, grab, state, current, stuck in product(
            range(2),range(2),(0,1),range(2),(0,9),(0,17),range(2)):
        events.clear()
        values.update(control=control,character=character,z=z,can_grab=grab,state=state)
        m.write(obj+0x484,current)
        run(0x7f11c0,other,0,stuck)
        spiders.append([control,character,z,grab,state,current,stuck,events[:]])
    return piles, spiders


def skull_trace():
    """保留原反弹条件、x87、09 打包及计次，隔离世界和发包后的本机网络回送。"""
    m=OriginalGameWindows()
    table,obj,particle,doc,wire=(m.manager+n for n in (0,0x1000,0x3000,0x4000,0x5000))
    for item in (obj,particle,wire):
        m.write(item,table)
    m.write(obj+0x78,particle)
    m.write(0x108c6e8,wire)
    calls={0x4a8e70:('control',0),0x4496a0:('init',0),0x6ba750:('break',0),
           0x4fba80:('blocked',1),0xc5ba03:('cast',0)}
    for slot,name,argc in ((0x68,'live',0),(0xa0,'z',0),(0x4c,'motion',0),(0x10,'doc',0),
                           (0x18,'x',0),(0x1c,'y',0),(8,'start',2),(0x24,'word',1),
                           (0x20,'mode',1),(0x34,'bytes',2),(0x2c,'elapsed',1),(0x40,'net',0),(0x44,'id',0)):
        pc=m.stop+0x1000+slot*4
        m.write(table+slot,pc)
        calls[pc]=(name,argc)
    values=dict(motion=obj,doc=doc,x=318,y=204,z=0,live=1,control=1)
    out=[]

    def callback(cpu,pc,size,data):
        """截取 103 字节记录，核对原动态转换类型描述符与消息类别。"""
        name,argc=calls[pc]
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if name=='cast':
            assert m.read(sp+16)==0xfe5a30 and bytes(cpu.mem_read(0xfe5a38,20))==b'.?AVCNSkeletonPile@@'
        if name=='start':
            assert [m.read(sp+4),m.read(sp+8)]==[9,2]
        if name=='bytes':
            p=m.read(sp+4)
            assert m.read(sp+8)==103
            vals=[m.read(p+i) for i in (0,4,8,18,22,34,38,72)]
            out.append(vals)
            cpu.mem_write(doc,bytes(cpu.mem_read(p,103)))
        if name=='break':
            out.append('break')
        cpu.reg_write(UC_X86_REG_EAX,values.get(name,1))

    for pc,(_,argc) in calls.items():
        m.cpu.mem_write(pc,bytes([0xc2,argc*4,0]))
        m.cpu.hook_add(UC_HOOK_CODE,callback,begin=pc,end=pc)
    # 40FA20 提交完成后跳过本机同步的消息构造，继续由原入口读写 +87C。
    m.cpu.mem_write(0x6ba9ec,b'\xe9'+(0x6baa88-0x6ba9f1).to_bytes(4,'little'))
    for blocked,cast in product(range(2),range(2)):
        values.update(blocked=blocked,cast=cast)
        result=m.call(0x6ba280,obj,particle)
        assert result&255==int(blocked and not cast)
    m.write(doc+18,300,300)
    m.write(doc+34,200,200)
    m.write(doc+72,600)
    for control,live,z in ((0,1,0),(1,0,0),(1,1,1),*((1,1,0),)*4):
        values.update(control=control,live=live,z=z)
        m.call(0x6ba8a0,obj)
        assert m.cpu.reg_read(UC_X86_REG_EIP)==m.stop
    assert m.read(obj+0x87c)==4
    return out
