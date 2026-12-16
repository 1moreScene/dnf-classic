"""在私有映像中执行命中、受击过滤、保存对象以及 ANI 最后一帧的返回路径。"""
import struct
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_passive_action import PassiveActionMachine


def event(machine,records,hit=True):
    """装配原版触发器表和空行为，执行命中或受击条件到 33 的序列化。"""
    m=machine
    m.write(0x10dc134,1)
    m.write(m.obj+0x158,1)
    table,code=m.obj+0x11000,m.obj+0x13000
    m.write(m.action+0x90,table,table+0x1c)
    m.write(m.action+0xa0,table+0x100,table+0x11c)
    m.write(table+4,code,code+len(records)*0x34)
    m.write(table+0x18,1)
    for tag,*args in records:
        m.write(code,tag)
        params=code+0x2000
        m.write(code+0x28,params,params+4*len(args))
        m.write(params,*args)
        code+=0x34
    m.call(0xae5820 if hit else 0xae5320,m.action,m.obj,0,0)
    assert m.cpu.reg_read(UC_X86_REG_EIP)==m.stop
    return m.packet


def hit_targets(selector):
    """同一次命中中分别记录保存调用和真正写出的 33，使用普通 CNRDPassiveObject 虚表。"""
    m=PassiveActionMachine()
    m.stub(0x4a86c0,2,2)
    packet=event(m,[(9,),(48,selector,10),(0,selector,0,0)])
    saved=[b for p,a,b in m.log if p==0x4a86c0 and a==m.obj]
    return saved==[[10,m.obj]],packet[9:]


def damage_gate(gate,kind,elements):
    """用原始攻击结构的类型及属性树检查受击门，记录是否发送到受体。"""
    m=PassiveActionMachine()
    head=m.obj+0x18000
    m.write(m.obj+0x234+0x18,kind)
    m.write(m.obj+0x234+0x40,head)
    m.write(head,head+0x20 if elements else head,head,head)
    for i,n in enumerate(elements):
        node=head+0x20*(i+1)
        # 本次只替代迭代器自增，保留节点内容及属性掩码的实际生成逻辑。
        m.write(node,node+0x20 if i+1<len(elements) else head,0,0,n)
    m.cpu.mem_write(0xa6ca90,bytes.fromhex('8b018b008901c3'))
    return bool(event(m,[(6,),(gate,),(0,0,0,0)],False))


def final_loop(tail):
    """从 ADC0E4 跑到成功返回，记录实际推进长度和有符号循环次数。"""
    machine=PassiveActionMachine()
    machine.stub(0x470250,0)
    cpu=machine.cpu
    frame=machine.stack
    data=machine.obj+0x17000
    machine.write(frame,0,machine.stop)
    machine.write(frame-0x14,0)
    machine.write(frame-0x18,0)
    machine.write(frame-0x30,1)
    cpu.mem_write(data,tail)
    for reg,value in ((UC_X86_REG_EBP,frame),(UC_X86_REG_ESP,frame-0x100),
                      (UC_X86_REG_ESI,machine.obj),(UC_X86_REG_EBX,data),(UC_X86_REG_EDI,1)):
        cpu.reg_write(reg,value)
    machine.run(0xadc0e4,0xadc15a)
    step=cpu.reg_read(UC_X86_REG_EBX)-data
    machine.run(0xadc15a,machine.stop)
    return (cpu.reg_read(UC_X86_REG_EAX)&255,step,
            struct.unpack('<i',cpu.mem_read(machine.obj+0x7c,4))[0])


def position_gate(right, offset, back):
    """在 AFED70 走 28 号检查，保留原 +E4 和候选删除，隔离类型转换和坐标存储。"""
    m = PassiveActionMachine()
    vtable, candidate, rule, group = [m.obj+o for o in (0x14000,0x15000,0x16000,0x17000)]
    m.write(candidate,vtable)
    m.write(vtable+0x98,m.stop+0x500)
    m.stub(m.stop+0x500,0,result=100+offset)
    m.stub(m.read(0xd4cb04+0x98),0,result=100)
    m.stub(m.read(0xd4cb04+0xcc),0,result=int(right))
    m.cpu.mem_write(0xc5ba03,bytes.fromhex('8b442404c3'))
    m.write(rule,28)
    m.write(rule+0x28,rule+0x80,rule+0x84)
    m.write(rule+0x80,int(back))
    m.write(group+4,group+0x100,group+0x104,group+0x104)
    m.write(group+0x100,candidate)
    m.call(0xafed70,m.action,rule,group)
    assert m.cpu.reg_read(UC_X86_REG_EIP)==m.stop
    return m.read(group+8)==group+0x104


def speed_gate(axis, op, speed):
    """在 AFED70 经 +4C、+8 和 58C700 比较速度，仅替换类型转换和分量存储。"""
    m = PassiveActionMachine()
    vector, rule, group = [m.obj+i for i in (0x14000, 0x16000, 0x17000)]
    m.write(m.obj+0xc8,vector)
    m.write(vector,0,0,vector+0x100)
    m.write(vector+0x108,m.stop+0x500)
    # fld dword ptr [ecx+eax*4+4]，读传入的分量下标。
    m.cpu.mem_write(m.stop+0x500,bytes.fromhex('8b442404 d9448104 c20400'))
    data = [0.,0.,0.]
    data[axis]=speed
    m.cpu.mem_write(vector+12,struct.pack('<3f',*data))
    m.cpu.mem_write(0xc5ba03,bytes.fromhex('8b442404c3'))
    m.write(rule,axis+2)
    m.write(rule+0x28,rule+0x80,rule+0x88)
    m.write(rule+0x80,op,0)
    m.write(group+4,group+0x100,group+0x104,group+0x104)
    m.write(group+0x100,m.obj)
    m.call(0xafed70,m.action,rule,group)
    assert m.cpu.reg_read(UC_X86_REG_EIP)==m.stop
    return m.read(group+8)==group+0x104
