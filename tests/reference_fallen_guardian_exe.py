"""诺伊佩拉1006构造、原伤害门及Magic4完成生产者；查询和公共伤害器明确作为边界。"""
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ECX,UC_X86_REG_ESP
from reference_skill_exe import OriginalSkills


def constructor_and_damage():
    """完整7D7F80与7D7FC0证明普通工厂阶段100，致死拦截仅在其他阶段存在。"""
    m=OriginalSkills();obj,table=m.actor+0x1000,m.actor_table+0x1000
    for slot,stub,code in ((0x240,0x3C00,'8b8100400000c3'),(0x244,0x3C40,'8b8104400000c3'),(0x410,0x3C80,'c20c00')):
        m.write_i(table+slot,m.code+stub);m.cpu.mem_write(m.code+stub,bytes.fromhex(code))
    m.cpu.mem_write(0x5074E0,bytes.fromhex('c21800'));writes=[]

    def boundary(cpu,address,size,user):
        """基类算出的伤害作为受控输入，派生阶段、HP比较和恢复十分之一执行原函数。"""
        if address==0x5074E0:cpu.reg_write(UC_X86_REG_EAX,amount)
        elif address==m.code+0x3C80:
            sp=cpu.reg_read(UC_X86_REG_ESP);writes.append([m.read_i(sp+i*4) for i in range(1,4)])

    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for stage in (None,0,50,100):
        for amount in (99,100,101):
            m.reset();writes.clear();m.write_i(obj,table);m.write_i(obj+0x4000,100);m.write_i(obj+0x4004,1000)
            m.call(0x7D7F80,[],receiver=obj)
            initial=m.read_i(obj+0x3084)
            if stage is not None:m.write_i(obj+0x3084,stage)
            result=m.call(0x7D7FC0,[0,0,0,0,0,0],receiver=obj)
            rows.append(dict(stage=stage,initial=initial,damage=amount,result=result,hp_writes=list(writes)))
    return rows


def sleep_producer():
    """完整7D9750保留睡眠检查和原12项C调用实参；4FC970矩形查询复用既有完整公共证据。"""
    m=OriginalSkills();obj,table,targets=m.actor+0x1000,m.actor_table+0x1000,m.actor+0x6000
    for slot,stub,code in ((0x98,0x3D00,'8b8100400000c3'),(0x9C,0x3D40,'8b8104400000c3'),
            (0xCC,0x3D80,'8b8108400000c3'),(0x434,0x3DC0,'8b810c400000c20400')):
        m.write_i(table+slot,m.code+stub);m.cpu.mem_write(m.code+stub,bytes.fromhex(code))
    m.cpu.mem_write(0x4FC970,bytes.fromhex('c20c00'));m.cpu.mem_write(0x4FA3A0,bytes.fromhex('c3'))
    m.cpu.mem_write(0xC5ABE3,bytes.fromhex('c3'));outputs=[];queries=[]

    def boundary(cpu,address,size,user):
        """查询只返回按公共原函数选出的有序活动表，创建实参逐WORD实际捕获。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x4FC970:
            queries.append([m.read_i(sp+4),m.read_i(sp+8)])
            vec=m.read_i(sp+12);m.write_i(vec+4,targets);m.write_i(vec+8,targets+len(cases)*4);m.write_i(vec+12,targets+len(cases)*4)
            cpu.reg_write(UC_X86_REG_EAX,m.read_i(targets) if cases else 0)
        elif address==0x4FA3A0:
            outputs.append([m.read_i(sp+4*i) for i in range(1,13)])
            cpu.reg_write(UC_X86_REG_EAX,100+len(outputs))

    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for right in (0,1):
        for cases in ([],[[450,230,0]],[[450,230,1]],[[450,230,0],[500,250,0],[600,230,1]]):
            m.reset();outputs.clear();queries.clear();m.write_i(obj,table);m.write_i(obj+0x4008,right)
            for i,(x,y,sleeping) in enumerate(cases):
                t=m.actor+0x10000+i*0x5000;m.write_i(t,table);m.write_i(targets+i*4,t)
                for off,value in ((0x4000,x),(0x4004,y),(0x400C,sleeping)):m.write_i(t+off,value)
            result=m.call(0x7D9750,[],receiver=obj)
            rows.append(dict(right=right,targets=cases,found=bool(result),queries=list(queries),creations=list(outputs)))
    return rows


def burrow_targets():
    """完整7D85A0验证角色登记向量、异队及原+8(...,1)截断距离，不扫描普通怪物活动向量。"""
    m=OriginalSkills();obj,table,world,vector=m.actor+0x1000,m.actor_table+0x1000,m.actor+0x5000,m.actor+0x6000
    for slot,stub,code in ((0x98,0x3E00,'8b8100400000c3'),(0x9C,0x3E40,'8b8104400000c3'),
            (0x2C,0x3E80,'8b810c400000c20400'),(0x1D0,0x3EC0,'8b8108400000c3')):
        m.write_i(table+slot,m.code+stub);m.cpu.mem_write(m.code+stub,bytes.fromhex(code))
    m.write_i(table+8,0x408580);m.cpu.mem_write(0xC5BA03,bytes.fromhex('8b442404c3'));rows=[]
    for targets in ([[301,231,0],[301,230,0]],[[301,231,100],[302,230,0]],[[300,240,0],[308,230,0]],[[320,230,0],[280,230,0]],[[301,230,200],[320,230,0]]):
        m.reset();m.write_i(obj,table);m.write_i(obj+0xD4,world);m.write_i(world+0x10,vector);m.write_i(world+0x14,vector+len(targets)*4)
        for off,value in ((0x4000,300),(0x4004,230),(0x4008,100)):m.write_i(obj+off,value)
        for i,(x,y,team) in enumerate(targets):
            t=m.actor+0x10000+i*0x5000;m.write_i(t,table);m.write_i(vector+i*4,t)
            for off,value in ((0x4000,x),(0x4004,y),(0x4008,team),(0x400C,1)):m.write_i(t+off,value)
        selected=m.call(0x7D85A0,[],receiver=obj)
        rows.append(dict(targets=targets,selected=None if selected==0 else (selected-m.actor-0x10000)//0x5000))
    return rows


def stick_damage_callback():
    """完整61F0E0只对原攻击类型一跳过61EF80，STUCK标志不在此派生门判断。"""
    m=OriginalSkills();target,source,table,attack=m.actor+0x1000,m.actor+0x2000,m.actor_table+0x1000,m.actor+0x6000
    m.write_i(table+0x1A8,m.code+0x3F00);m.cpu.mem_write(m.code+0x3F00,b'\xB8'+struct.pack('<I',attack)+b'\xC3')
    m.cpu.mem_write(0x61EF80,bytes.fromhex('b801000000c20c00'));rows=[]
    for present in (False,True):
        for kind in (0,1,2):
            m.reset();m.write_i(source,table);m.write_i(attack+0x18,kind)
            for stuck in (0,1):
                result=m.call(0x61F0E0,[source if present else 0,0,stuck],receiver=target)
                rows.append(dict(present=present,kind=kind,stuck=stuck,base_called=result==1))
    return rows


def stick_parameters():
    """完整61F6A0对原七整数读取偏移和两只耐久虚接口，空粒子字符串表不会虚构资源。"""
    m=OriginalSkills();obj,table,values=m.actor+0x1000,m.actor_table+0x1000,m.actor+0x6000
    outputs=[]
    for slot,stub in ((0x37C,0x4000),(0x380,0x4040)):
        m.write_i(table+slot,m.code+stub);m.cpu.mem_write(m.code+stub,bytes.fromhex('c20400'))

    def boundary(cpu,address,size,user):
        """仅记录HP接口实际调用，整数读取与各字段赋值保留原61F6A0。"""
        if address in (m.code+0x4000,m.code+0x4040):
            outputs.append([address-m.code,m.read_i(cpu.reg_read(UC_X86_REG_ESP)+4)])

    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for ints in ([1,1,1,0,0,30,10000],[2,3,0,-10,20,40,20000],[0,0,0,0,0,0,0]):
        m.reset();outputs.clear();m.write_i(obj,table);m.write_i(obj+0x208,values);m.write_i(obj+0x20C,values+28)
        for i,n in enumerate(ints):m.write_i(values+4*i,n)
        m.call(0x61F6A0,[],receiver=obj)
        rows.append(dict(ints=ints,release=m.read_i(obj+0x88C),limit=m.read_i(obj+0x890),remove=bool(bytes(m.cpu.mem_read(obj+0x894,1))[0]),
            offset=list(struct.unpack('<3i',m.cpu.mem_read(obj+0x87C,12))),hp_calls=list(outputs)))
    return rows


def zero_level_status_gate():
    """完整4BA9B0保留控制与零等级门；动态属性换算隔离，概率通过和+428消费者仅记录。"""
    m=OriginalSkills();obj,table=m.actor+0x1000,m.actor_table+0x1000
    for slot,stub,code in ((0x544,0x4500,'b801000000c20c00'),(0x428,0x4540,'c21c00')):
        m.write_i(table+slot,m.code+stub);m.cpu.mem_write(m.code+stub,bytes.fromhex(code))
    m.cpu.mem_write(0x4A8E70,bytes.fromhex('c3'));m.cpu.mem_write(0xC5BA03,bytes.fromhex('31c0c3'));outputs=[]

    def boundary(cpu,address,size,user):
        """逐项记录概率查询与实际状态请求；零等级不会到达任一外部回调。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x4A8E70:cpu.reg_write(UC_X86_REG_EAX,int(control))
        elif address in (m.code+0x4500,m.code+0x4540):
            outputs.append(dict(callback='probability' if address==m.code+0x4500 else 'request',arguments=[m.read_i(sp+4*i) for i in range(1,4 if address==m.code+0x4500 else 8)]))

    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for control in (False,True):
        for force in (False,True):
            for level in (0,1):
                m.reset();outputs.clear();m.write_i(obj,table)
                m.call(0x4BA9B0,[8,struct.unpack('<I',struct.pack('<f',100.))[0],level,0,int(force),5000,0,0],receiver=obj)
                rows.append(dict(control=control,force=force,level=level,callbacks=list(outputs)))
    return rows


def ai_modes():
    """完整50B180→7D78F0→500D20，模式提交仅保存原参数；不替换父类或派生的转移判断。"""
    from reference_game_windows_exe import OriginalGameWindows
    m=OriginalGameWindows();table,obj,world,writer=(m.manager+n for n in (0,0x1000,0x5000,0x6000))
    m.write(obj,table);m.write(0x108C6E8,writer);m.write(writer,table);m.write(world+0x98,1280,600)
    m.cpu.mem_write(0x4A8E70,bytes.fromhex('b801000000c3'));m.cpu.mem_write(0x92B830,bytes.fromhex('33c0c3'))
    for slot,stub,code in ((0x618,0x100,'8b4424048981dc220000c20400'),(0x23C,0x200,'33c0c3'),
        (0x8C,0x300,'b8'+world.to_bytes(4,'little').hex()+'c3'),(0x98,0x400,'b841010000c3'),
        (0x9C,0x500,'b8e6000000c3'),(0x44,0x600,'b80b000000c3')):
        m.write(table+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.write(table+0x6DC,0x500D20);changed=[]

    def record(cpu,address,size,user):
        """两只原模式函数先后调用+618，保持连续转移顺序而非只推导最终模式。"""
        changed.append(m.read(cpu.reg_read(UC_X86_REG_ESP)+4))

    m.cpu.hook_add(UC_HOOK_CODE,record,begin=m.stop+0x100,end=m.stop+0x100);rows=[]
    for mode in (0,4,5,13,14,15,27,28):
        for target in (False,True):
            for role in (0,3,8):
                for pattern in (0,1,2):
                    m.write(obj+0x22DC,mode);m.write(obj+0x2430,world if target else 0)
                    m.write(obj+0x2268,role);m.write(obj+0x25C4,pattern);changed.clear();m.call(0x7D78F0,obj)
                    rows.append(dict(mode=mode,target=target,role=role,pattern=pattern,result=m.read(obj+0x22DC),changes=list(changed)))
    return rows


def target_hit_sounds():
    """在1006实际虚表定位 +274，执行原受击函数，保留声音调用与基类调用次序。"""
    from reference_game_windows_exe import OriginalGameWindows
    m = OriginalGameWindows()
    obj, table = m.manager, m.manager + 0x5000
    entry = m.read(0xe3fd24 + 0x274)
    assert entry == 0x7d79b0
    m.write(obj, table)
    m.write(table + 0x118, m.stop + 16)
    events = []

    def trace(cpu, address, size, data):
        """仅隔离 +118 音频端和基类，原参数直接从栈读取。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == 0x50a220:
            events.append(['base', m.read(sp+12)])
        else:
            key = bytes(cpu.mem_read(m.read(sp+4), 64)).decode('utf-16le').split('\0')[0]
            events.append([key, m.read(sp+8), m.read(sp+12), m.read(sp+16)])

    for pc, count in ((m.stop + 16, 16), (0x50a220, 12)):
        m.cpu.mem_write(pc, bytes((0xc2, count, 0)))
        m.cpu.hook_add(UC_HOOK_CODE, trace, begin=pc, end=pc)
    for stuck in (0, 1):
        m.call(entry, obj, m.manager + 0x3000, m.manager + 0x4000, stuck)
    return events
