"""固定Citris-60 CNDarkSteel原生状态生产者与对象生命周期；不启动原客户端或网络。"""
from pathlib import Path
import struct
from itertools import product
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ECX,UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows


def producers():
    """完整8710E0；基类50D200、图形/物理接口与时钟为边界，原阶段和十三项创建向量不替换。"""
    m=OriginalGameWindows();table,obj,ani,binding,physics,physics_table,armor,armor_table=(m.manager+n for n in (0,0x1000,0x5000,0x6000,0x7000,0x8000,0x9000,0xA000))
    m.write(obj,table);m.write(obj+0xD8,ani);m.write(obj+0xC8,binding);m.write(binding,physics);m.write(obj+0x3010,armor);m.write(armor,armor_table)
    m.write(armor_table+0x68,m.stop+0x100);m.cpu.mem_write(m.stop+0x100,bytes.fromhex('b801000000c3'))
    m.write(physics,physics_table);m.write(physics_table+8,m.stop+0x200);m.write(physics_table+0xC,m.stop+0x300)
    m.cpu.mem_write(m.stop+0x200,bytes.fromhex('d905')+struct.pack('<I',m.manager+0xB000)+bytes.fromhex('c20400'));m.cpu.mem_write(m.stop+0x300,bytes.fromhex('c20800'))
    for offset,stub,code in ((0x2CC,0x400,'c23400'),(0xA0,0x500,'c3'),(0x3B0,0x600,'c20400'),(0xFC,0x700,'c20400'),(0x104,0x800,'c22800'),(0x4B0,0x900,'c21800'),(0x4C4,0xA00,'c20c00'),(0x118,0xB00,'c21000'),(0x2A0,0xC00,'c21400'),(0x2D4,0xD00,'c20400')):
        m.write(table+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x402180,'8b01c3'),(0x4A8E70,'c3'),(0x50D200,'c3'),(0x4C9380,'c20800'),(0x4C9620,'c20400'),(0x86ECA0,'c20400'),(0x522B60,'c20400'),(0xBC3C70,'c3'),(0xBC3BF0,'c20800'),(0x4467F0,'c3'),(0x92B830,'c3'),(0x870AE0,'c3'),(0x548E20,'c20800')):m.cpu.mem_write(address,bytes.fromhex(code))
    output=[];draws=0
    def boundary(cpu,address,size,user):
        """控制、随机与查询对象均显式输入；记录原调用顺序和各派生字段变更。"""
        nonlocal draws
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x4A8E70:cpu.reg_write(UC_X86_REG_EAX,int(controls))
        elif address==m.stop+0x400:output.append(dict(kind='create',arguments=[m.read(sp+4+i*4) for i in range(13)]))
        elif address==m.stop+0x500:cpu.reg_write(UC_X86_REG_EAX,height)
        elif address==m.stop+0x600:cpu.reg_write(UC_X86_REG_EAX,m.read(sp+4))
        elif address==m.stop+0x700:output.append(dict(kind='body',index=m.read(sp+4)))
        elif address==m.stop+0x800:output.append(dict(kind='attach',arguments=[m.read(sp+4+i*4) for i in range(10)]))
        elif address==m.stop+0xD00:cpu.reg_write(UC_X86_REG_EAX,0x2030000)
        elif address==0x92B830:
            cpu.reg_write(UC_X86_REG_EAX,[239,59,120,1,0][draws%5]);draws+=1
        elif address==0x4467F0:cpu.reg_write(UC_X86_REG_EAX,int(expired))
        elif address==0x522B60:output.append(dict(kind='jump',height=m.read(sp+4)))
        elif address==0x86ECA0:output.append(dict(kind='aim',duration=m.read(sp+4)))
        elif address==0x4C9620:output.append(dict(kind='frame',value=m.read(sp+4)))
        elif address==0x4C9380:output.append(dict(kind='gravity',mode=m.read(sp+4),acceleration=m.read(sp+8)))
        elif address==0x870AE0:output.append(dict(kind='weight'))
        elif address==0x548E20:output.append(dict(kind='shake',force=m.read(sp+4),duration=m.read(sp+8)))
        elif address==m.stop+0xC00:output.append(dict(kind='state',state=m.read(sp+4)))
    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    scenarios=[(slot,frame,count,0,0,0,0,False) for slot,frame,count in product((1,3,4),(-1,0,1,2,3,4,5,6),range(4))]
    scenarios += [(2,frame,0,stage,height,vertical,landed,expired) for frame,stage,height,vertical,landed,expired in product((0,2,8), (0,1,2,4), (0,50,600,601), (0,1), (0,4), (False,True))]
    for controls in (False,True):
        for slot,frame,count,stage,height,vertical,landed,expired in scenarios:
            m.write(obj+0x1E20,8);m.write(obj+0x20DC,slot);m.write(ani+0xF8,frame);m.write(obj+0x3014,count);m.write(obj+0x301C,stage);m.write(obj+0x3024,count)
            m.cpu.mem_write(obj+0x3008,b'\x01');m.cpu.mem_write(obj+0x3018,b'\x00\x00');m.write(binding+0xE4,landed);m.write(physics+36,-2000)
            m.cpu.mem_write(m.manager+0xB000,struct.pack('<f',float(vertical)));output.clear();draws=0
            m.call(0x8710E0,obj)
            rows.append(dict(controls=controls,slot=slot,frame=frame,count=count,stage=stage,height=height,vertical=vertical,landed=landed,expired=expired,output=list(output),next=[m.read(obj+0x3014),m.read(obj+0x301C),m.read(obj+0x3024)]))
    assert any(len([c for c in r['output'] if c['kind']=='create'])==8 for r in rows)
    return rows


def weight_drawing():
    """完整6C1DE0；ANI推进/绘制为记录接口，原前层门、帧门、一次性位和属性+50保持原指令。"""
    m=OriginalGameWindows();obj,table,start,loop,spark,change1,change2=(m.manager+n for n in (0,0x1000,0x2000,0x3000,0x4000,0x5000,0x6000))
    m.write(obj+4,0x123456);m.write(obj+0x70,start,loop,spark);m.write(obj+0x80,change1,change2)
    for change in (change1,change2):m.write(change,table)
    m.write(table+0x50,m.stop+0x100);m.cpu.mem_write(m.stop+0x100,bytes.fromhex('c21c00'))
    for address,code in ((0xADABE0,'c3'),(0xAD9230,'c21000')):m.cpu.mem_write(address,bytes.fromhex(code))
    events=[]
    def capture(cpu,address,size,user):
        """接触到画布边界只记原实参，属性仍由原循环向两份独立实例逐项提交。"""
        sp=cpu.reg_read(UC_X86_REG_ESP);receiver=cpu.reg_read(UC_X86_REG_ECX)
        if address==0xAD9230:events.append(dict(kind='draw',clip=(receiver-start)//0x1000,position=[m.read(sp+8),m.read(sp+12),m.read(sp+16)]))
        elif address==m.stop+0x100:events.append(dict(kind='append',instance=(receiver-change1)//0x1000,arguments=[m.read(sp+4+i*4) for i in range(7)]))
    m.cpu.hook_add(UC_HOOK_CODE,capture);rows=[]
    for front,active,frame in product((False,True),(False,True),(-1,0,1,2,3,20)):
        m.cpu.mem_write(obj+0x7c,bytes([int(active)]));m.write(start+0xf8,frame);events.clear()
        m.call(0x6C1DE0,obj,int(front),321,230,999)
        rows.append(dict(front=front,active=active,frame=frame,after=bool(m.cpu.mem_read(obj+0x7c,1)[0]),events=list(events)))
    assert sum(len([e for e in r['events'] if e['kind']=='append']) for r in rows)==6
    return rows


def weight_configuration():
    """执行完整6C5970原安全整数期限写入及两份4770B0构造，缓存解析仅返回ANI句柄。"""
    m=OriginalGameWindows();obj,manager,pool_a,pool_b=(m.manager+n for n in (0,0x1000,0x2000,0x3000))
    secret=0x13579246;m.write(0x1298BC8,manager);m.write(0x1298BCC,secret);m.write(manager+0x44,pool_a,pool_b);m.write(obj+0x44,0)
    m.cpu.mem_write(0xADE260,bytes.fromhex('c20c00'));m.cpu.mem_write(0x4770B0,bytes.fromhex('c21400'));m.cpu.mem_write(0x401E80,bytes.fromhex('c20400'))
    events=[]
    def capture(cpu,address,size,user):
        """CRT分配沿公共夹具，记录资源原UTF16路径和五项属性构造参数。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x401E80:
            cpu.reg_write(UC_X86_REG_EAX,m.cursor);m.cursor+=0x400
        elif address==0xADE260:
            pointer=m.read(sp+4);name=bytes(cpu.mem_read(pointer,260)).decode('utf-16le').split('\0')[0];events.append(dict(kind='animation',path=name));cpu.reg_write(UC_X86_REG_EAX,cpu.reg_read(UC_X86_REG_ECX))
        elif address==0x4770B0:
            events.append(dict(kind='change',arguments=[m.read(sp+4+i*4) for i in range(5)]));cpu.reg_write(UC_X86_REG_EAX,cpu.reg_read(UC_X86_REG_ECX))
    m.cpu.hook_add(UC_HOOK_CODE,capture);m.call(0x6C5970,obj,10000)
    assert len(events)==5
    return dict(duration=m.read(pool_a)^pool_a^secret,events=events)


def armor_maintenance():
    """完整8710E0在非攻击状态也先维持CNSuperArmor；50D200为独立调度边界。"""
    m=OriginalGameWindows();obj,table,armor,armor_table,ani=(m.manager+n for n in (0,0x4000,0x5000,0x6000,0x7000))
    m.write(obj,table);m.write(obj+0x3010,armor);m.write(armor,armor_table);m.write(obj+0xd8,ani);m.write(ani+0xf8,0xffffffff)
    for slot,stub,code in ((0x68,0x100,'c3'),(0x50,0x200,'c21c00')):m.write(armor_table+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'));m.cpu.mem_write(0x50D200,b'\xc3');events=[]
    def capture(cpu,address,size,user):
        """只将原活动查询布尔值作为输入，原+50来源、受体和期限向量全部保留。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x100:cpu.reg_write(UC_X86_REG_EAX,int(active))
        elif address==m.stop+0x200:events.append([m.read(sp+4+i*4) for i in range(7)])
    m.cpu.hook_add(UC_HOOK_CODE,capture);rows=[]
    for state,active in product((0,4,8),(False,True)):
        m.write(obj+0x1E20,state);m.write(obj+0x20DC,0);events.clear();m.call(0x8710E0,obj)
        rows.append(dict(state=state,active=active,appends=list(events)))
    assert all(bool(r['appends'])!=r['active'] for r in rows)
    return rows


def steel_damage_state():
    """真实4AA9E0状态1→6C1D00；保留先写新HP再比较本次伤害，数字/世界/基类回调为边界。"""
    m=OriginalGameWindows();obj,table,vector,arguments=(m.manager+n for n in (0,0x1000,0x2000,0x3000));m.write(obj,table);m.write(vector+4,arguments)
    for slot,stub,code in ((0x35C,0x100,'8d8100370000c3'),(0x240,0x200,'8b8100370000c3'),(0x9C,0x300,'b8e6000000c3'),(0x60,0x400,'31c0c3'),(0x174,0x500,'8b8104370000c3'),(0x170,0x600,'c20400')):
        m.write(table+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.write(table+0x368,0x6C1D00)
    for address,code in ((0x4A5770,'c3'),(0x51CC50,'31c0c20800'),(0x4A9ED0,'c21400')):m.cpu.mem_write(address,bytes.fromhex(code))
    events=[]
    def capture(cpu,address,size,user):
        """读取真实写回后的HP快照，销毁和基类回调顺序完整保留。"""
        if address==m.stop+0x600:events.append(dict(kind='destroy',hp=m.read(obj+0x3700)))
        elif address==0x4A9ED0:events.append(dict(kind='base',hp=m.read(obj+0x3700)))
    m.cpu.hook_add(UC_HOOK_CODE,capture);rows=[]
    for hp,amount,destroyed in product((0,1,5000),(0,1,2499,2500,2501,3000,5000),(False,True)):
        remaining=hp-amount;m.write(obj+0x3700,hp,int(destroyed));m.write(arguments,amount,remaining,321,230,0,0xffff,0xffff);events.clear()
        m.call(0x4AA9E0,obj,1,vector,0,0)
        rows.append(dict(hp=hp,amount=amount,destroyed=destroyed,remaining=remaining,after=m.read(obj+0x3700),events=list(events)))
    assert any(r['remaining']>0 and any(e['kind']=='destroy' for e in r['events']) for r in rows)
    return rows


def cloud_updates():
    """完整6C60D0；6C5F60库存、两计时器、随机/控制与+BC落点是显式边界，原状态/十四项预警保留。"""
    m=OriginalGameWindows();obj,table,ani,ints,creator,targets,items=(m.manager+n for n in (0,0x1000,0x2000,0x3000,0x4000,0x5000,0x6000))
    m.write(obj,table);m.write(obj+0xd8,ani);m.write(obj+0x208,ints,ints+36);m.write(ints,30498,200,100,1,1000,10,10000,3,6);m.write(obj+0x1f0,250);m.write(obj+0x8a8,1000);m.write(obj+0x8d8,10000)
    m.write(obj+0x500,321,230);m.write(creator,table);m.write(creator+0x500,800,400)
    for i in range(2):m.write(targets+i*0x100,table);m.write(targets+i*0x100+0x500,421+i*20,250+i*20);m.write(items+i*4,targets+i*0x100)
    m.write(table+0x1d8,0x43E640)
    for slot,stub,code in ((0x1a0,0x100,'8d81d8010000c3'),(0x98,0x200,'8b8100050000c3'),(0x9c,0x300,'8b8104050000c3'),(0x8c,0x400,'c20c00'),(0x198,0x500,'c3'),(0xbc,0x600,'c21c00'),(0x2d0,0x700,'c23800'),(0x170,0x800,'c20400')):
        m.write(table+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x4AAE90,'c3'),(0x6C3090,'c20400'),(0x402180,'8b01c3'),(0xBC3B90,'c3'),(0x6C5F60,'c20c00'),(0x92B830,'c3'),(0x4A8E70,'c3'),(0xBC3C70,'c3'),(0xBC3BF0,'c20800')):m.cpu.mem_write(address,bytes.fromhex(code))
    events=[];draws=0
    def capture(cpu,address,size,user):
        """固定stub与动态数据/钩子返回避免Unicorn可执行缓存复用，保留实际原分支随机调用次数。"""
        nonlocal draws
        sp=cpu.reg_read(UC_X86_REG_ESP);receiver=cpu.reg_read(UC_X86_REG_ECX)
        if address==0xBC3B90:cpu.reg_write(UC_X86_REG_EAX,interval if receiver==obj+0x880 else lifetime)
        elif address==0x6C5F60:m.write(obj+0x8f4,items if steels else 0,items+8 if steels else 0)
        elif address==0x4A8E70:cpu.reg_write(UC_X86_REG_EAX,int(controls))
        elif address==0x92B830:cpu.reg_write(UC_X86_REG_EAX,parity if draws==0 else 5 if draws==1 else draws);draws+=1
        elif address==0x6C3090:m.write(obj+0x87c,m.read(sp+4));events.append(dict(kind='motion',stage=m.read(sp+4)))
        elif address==m.stop+0x400:events.append(dict(kind='position',value=[m.read(sp+4+i*4) for i in range(3)]))
        elif address==m.stop+0x500:cpu.reg_write(UC_X86_REG_EAX,creator if has_creator else 0)
        elif address==m.stop+0x600:cpu.reg_write(UC_X86_REG_EAX,int(passable))
        elif address==m.stop+0x700:events.append(dict(kind='warning',arguments=[m.read(sp+4+i*4) for i in range(14)]))
        elif address==m.stop+0x800:events.append(dict(kind='destroy'))
    m.cpu.hook_add(UC_HOOK_CODE,capture);rows=[]
    for controls,stage,finished,interval,lifetime,steels,has_creator,passable,parity in product((False,True),range(4),(False,True),(999,1000),(9999,10000),(False,True),(False,True),(False,True),(0,1)):
        m.write(obj+0x87c,stage);m.cpu.mem_write(ani+0x168,bytes([0x20 if finished else 0]));events.clear();draws=0;m.call(0x6C60D0,obj)
        rows.append(dict(controls=controls,stage=stage,finished=finished,interval=interval,lifetime=lifetime,steels=steels,creator=has_creator,passable=passable,parity=parity,after=m.read(obj+0x87c),events=list(events),random_calls=draws))
    assert any(sum(e['kind']=='warning' for e in r['events'])==8 for r in rows)
    return rows


def teleport_targets():
    """完整8710E0阶段3；玩家槽/距离是显式世界接口，原严格最近值/同距顺序及保留Z由原代码决定。"""
    m=OriginalGameWindows();obj,table,ani,binding,physics,physics_table,armor,armor_table,targets=(m.manager+n for n in (0,0x4000,0x5000,0x6000,0x7000,0x8000,0x9000,0xa000,0xb000))
    m.write(obj,table);m.write(obj+0xd8,ani);m.write(obj+0xc8,binding);m.write(binding,physics);m.write(physics,physics_table);m.write(obj+0x3010,armor);m.write(armor,armor_table)
    m.write(armor_table+0x68,m.stop+0x100);m.cpu.mem_write(m.stop+0x100,bytes.fromhex('b801000000c3'))
    m.write(physics_table+8,m.stop+0x200);m.cpu.mem_write(m.stop+0x200,bytes.fromhex('d9eec20400'))
    m.write(physics_table+0xc,m.stop+0x300);m.cpu.mem_write(m.stop+0x300,bytes.fromhex('c20800'))
    for slot,stub,code in ((8,0x400,'c20800'),(0x98,0x500,'8b8100050000c3'),(0x9c,0x600,'8b8104050000c3'),(0xa0,0x700,'8b8108050000c3'),(0x8c,0x800,'c20c00'),(0x3b0,0x900,'31c0c20400'),(0xfc,0xa00,'c20400'),(0x104,0xb00,'c22800')):
        m.write(table+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x402180,'8b01c3'),(0x50D200,'c3'),(0x4A8E70,'31c0c3'),(0x571010,'b804000000c20400'),(0x4931E0,'c20400'),(0x4C9380,'c20800')):m.cpu.mem_write(address,bytes.fromhex(code))
    events=[]
    def capture(cpu,address,size,user):
        """不改循环或最小值变量；位置 setter 的三项写入是完整观测输出。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x4931E0:
            index=m.read(sp+4);cpu.reg_write(UC_X86_REG_EAX,targets+index*0x600 if index<len(points) and points[index] is not None else 0)
        elif address==m.stop+0x400:
            # 公共4A6CE0已经独立证明有29%纵轴修正和32位回绕；此处世界接口输入保持同一实际距离。
            target=m.read(sp+4);index=(target-targets)//0x600;point=points[index]
            y=int((point[1]-230)/(29.*struct.unpack('<f',struct.pack('<f',0.01))[0]));square=((point[0]-321)**2+y*y)&0xffffffff
            square=square if square<0x80000000 else square-0x100000000;cpu.reg_write(UC_X86_REG_EAX,int(square**0.5) if square>=0 else 0)
        elif address==m.stop+0x800:events.append(dict(kind='position',value=[m.read(sp+4+i*4) for i in range(3)]))
        elif address==m.stop+0xa00:events.append(dict(kind='body'))
        elif address==m.stop+0xb00:events.append(dict(kind='layer',value=m.read(sp+4)))
        elif address==0x4C9380:events.append(dict(kind='gravity',mode=m.read(sp+4),value=m.read(sp+8)))
    m.cpu.hook_add(UC_HOOK_CODE,capture);rows=[]
    for points in ([],[None,None,None,None],[(421,230),(221,230),(321,430),None],[(921,230),(321,330),(321,210),(321,231)],[(100321,230),None,None,None]):
        for index,point in enumerate(points):
            if point is not None:m.write(targets+index*0x600,table);m.write(targets+index*0x600+0x500,*point)
        m.write(obj+0x1e20,8);m.write(obj+0x20dc,2);m.write(ani+0xf8,0);m.write(obj+0x301c,3,-1500);m.write(obj+0x500,321,230,700);m.cpu.mem_write(obj+0x3018,b'\x00\x00');events.clear();m.call(0x8710E0,obj)
        rows.append(dict(players=points,events=list(events),after=m.read(obj+0x301c)))
    assert rows[2]['events'][0]['value']==[421,230,700]
    return rows


def registered_and_removed():
    """完整51F090/51DAA0确认+164新增和+168移除；容器登记/删除及类型查询为边界，原通知循环保持。"""
    m=OriginalGameWindows();world,table,descriptor,objects,first,target,last=(m.manager+n for n in (0,0x1000,0x2000,0x3000,0x4000,0x5000,0x6000))
    m.write(descriptor+0xc,7);m.write(world+0x10,objects,objects+12);m.write(objects,first,target,last)
    for obj in (first,target,last):m.write(obj,table)
    for slot,stub,code in ((0x28,0x100,'b8'+struct.pack('<I',descriptor).hex()+'c3'),(0x2c,0x200,'31c0c20400'),(0x60,0x300,'31c0c3'),(0x5c,0x400,'c20400'),(0x164,0x500,'c20400'),(0x168,0x600,'c20400'),(0x10,0x700,'c3')):
        m.write(table+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x51C4D0,'31c0c20400'),(0x449800,'b801000000c3'),(0x404540,'c20400'),(0x499C80,'c20400'),(0x402180,'b801000000c3'),(0x51C090,'c20800')):m.cpu.mem_write(address,bytes.fromhex(code))
    m.write(0x10DC134,0);events=[]
    def capture(cpu,address,size,user):
        """真实循环决定自通知位置及其余观察者次序，夹具只记录接口向量。"""
        if address in (m.stop+0x500,m.stop+0x600):
            sp=cpu.reg_read(UC_X86_REG_ESP);events.append(dict(slot=0x164 if address==m.stop+0x500 else 0x168,receiver=cpu.reg_read(UC_X86_REG_ECX)-first,object=m.read(sp+4)-first))
    m.cpu.hook_add(UC_HOOK_CODE,capture);rows=[]
    for action in ('register','remove'):
        events.clear()
        if action=='register':m.call(0x51F090,world,0,2,0,target,0,0,0)
        else:m.call(0x51DAA0,world,target,0,1)
        rows.append(dict(action=action,events=list(events)))
    assert [e['slot'] for e in rows[0]['events']]==[0x164]*3
    assert [e['slot'] for e in rows[1]['events']]==[0x168]*3
    return rows


def object_time_source():
    """完整4A77D0→BC3E90/521C10，实际双副本时钟切换保留当前时间，并传播到主体/附层/物理。"""
    from reference_regeneration_exe import OriginalRegenerationClock
    rows=[]
    for body,count,paused in product((False,True),(0,1,2),(False,True)):
        m=OriginalRegenerationClock();obj=m.actor;animation=obj+0x4000;header=obj+0x5000;handle=obj+0x6000;extension=obj+0x7000;table=obj+0x7100
        m.write_i(obj+0xc8,handle);m.write_i(handle+0x78,extension);m.write_i(extension,table)
        stub=m.code+0x7000;m.write_i(table+0x44,stub);m.cpu.mem_write(stub,bytes.fromhex('c20400'))
        m.write_i(obj+0xd8,animation if body else 0);m.write_i(obj+0xe0,header);nodes=[obj+0x5100+i*0x20 for i in range(count)]
        m.write_i(header,nodes[0] if nodes else header)
        clocks=[obj+0x20,obj+0x50,obj+0x80,handle+0xa0]
        if body:clocks.append(animation+0x20)
        for i,node in enumerate(nodes):
            layer=obj+0x5400+i*0x200;m.write_i(node,nodes[i+1] if i+1<len(nodes) else header);m.write_i(node+0xc,layer);clocks.append(layer+0x20)
        for index in range(16):m.write_i(m.clock_data+index*4,100 if index==0 else 5000)
        for clock in clocks:
            for offset,value in ((8,0),(0x10,1),(0x18,0),(0x20,0),(0x28,0)):m.protect(clock+offset,value)
            m.call(0xBC3BF0,[0,0],receiver=clock)
        m.write_i(m.clock_data,125)
        if paused:
            for clock in clocks:m.call(0xBC3DC0,[],receiver=clock)
        before=[m.call(0xBC3B90,[],receiver=c) for c in clocks];calls=[]
        def capture(cpu,address,size,user):
            """物理扩展的虚表+44也是原传递，不由Python给时钟套用新来源。"""
            if address==stub:calls.append(m.read_i(cpu.reg_read(UC_X86_REG_ESP)+4))
        m.cpu.hook_add(UC_HOOK_CODE,capture);m.call(0x4A77D0,[2],receiver=obj)
        after=[m.call(0xBC3B90,[],receiver=c) for c in clocks];sources=[m.call(0x402180,[],receiver=c+8) for c in clocks]
        m.write_i(m.clock_data,1000);m.write_i(m.clock_data+8,5040)
        later=[m.call(0xBC3B90,[],receiver=c) for c in clocks]
        rows.append(dict(body=body,layers=count,paused=paused,source=m.read_i(obj+0xb0),before=before,after=after,sources=sources,later=later,physics_calls=calls))
    assert all(r['before']==r['after'] and all(s==2 for s in r['sources']) for r in rows)
    return rows


def scene_callbacks():
    """真实86EA30/86EA70：自身新增调用音效槽25与BGM7；自身移除写CountDown+58并撤销7。"""
    m=OriginalGameWindows();obj,table,other,ui,countdown=(m.manager+n for n in (0,0x4000,0x5000,0x6000,0x9000));m.write(obj,table);m.write(other,table);m.write(ui+0x18f4,countdown);m.write(0x108C6F0,ui)
    m.write(table+0x56c,m.stop+0x100);m.cpu.mem_write(m.stop+0x100,bytes.fromhex('c20800'))
    for address,code in ((0x584CD0,'c3'),(0x584D80,'c3'),(0x4A5FE0,'c20400'),(0x505D10,'c20400')):m.cpu.mem_write(address,bytes.fromhex(code))
    events=[]
    def capture(cpu,address,size,user):
        """基类及BGM管理器作为外部边界，保留派生方法的自身身份门和写入顺序。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x100:events.append(dict(kind='sound',slot=m.read(sp+4),variant=m.read(sp+8)))
        elif address in (0x584CD0,0x584D80):events.append(dict(kind='bgm_register' if address==0x584CD0 else 'bgm_unregister',value=m.read(sp+4),cancelled=bool(m.cpu.mem_read(countdown+0x58,1)[0])))
        elif address in (0x4A5FE0,0x505D10):events.append(dict(kind='base_added' if address==0x4A5FE0 else 'base_removed'))
    m.cpu.hook_add(UC_HOOK_CODE,capture);rows=[]
    for own,added in product((False,True),(False,True)):
        events.clear();m.cpu.mem_write(countdown+0x58,b'\0');m.call(0x86EA30 if added else 0x86EA70,obj,obj if own else other)
        rows.append(dict(own=own,added=added,events=list(events),cancelled=bool(m.cpu.mem_read(countdown+0x58,1)[0])))
    assert any(e.get('value')==7 for e in rows[-1]['events'])
    return rows


def bgm_priority():
    """完整584CD0/584D80/584930与原有序容器；仅替换原音频播放/停组和MAP字符串查询边界。"""
    m=OriginalGameWindows();service,table,room,definition,names,texts=(m.manager+n for n in (0,0x1000,0x2000,0x3000,0x4000,0x5000))
    m.write(service,table);m.write(0x108C6E8,service);m.write(table+0x8c,m.stop+0x100);m.cpu.mem_write(m.stop+0x100,b'\xb8'+struct.pack('<I',room)+b'\xc3')
    m.write(room+0x40,definition);m.write(definition+0x1b4,names,names+8);m.write(names,0,1)
    map_tags=['M_NPERA','GBLARAD_AMB']
    for i,tag in enumerate(map_tags):m.cpu.mem_write(texts+i*0x100,(tag+'\0').encode('utf-16le'))
    for address in (0x4498C0,0x449910,0xB30C10):m.cpu.mem_write(address,b'\xc3')
    events=[]
    def capture(cpu,address,size,user):
        """原注册和撤销不重写；记录实际选择标签与0x316E67起的音频组。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x4498C0:
            pointer=m.read(sp+4);events.append(['play',bytes(cpu.mem_read(pointer,160)).decode('utf-16le').split('\0')[0],m.read(sp+8)])
        elif address==0x449910:events.append(['stop',m.read(sp+4)])
        elif address==0xB30C10:cpu.reg_write(UC_X86_REG_EAX,texts+m.read(cpu.reg_read(UC_X86_REG_ECX))*0x100)
    m.cpu.hook_add(UC_HOOK_CODE,capture)
    def snapshot():
        """读取原红黑树键值，不经operator[]观察以免额外插入记录。"""
        player=m.read(0x10DCE94);head=m.read(player+8);out=[]
        def node(pointer):
            """头结点为原哨兵，子结点采用原left/key/value/right字段顺序。"""
            if pointer==head:return
            node(m.read(pointer));out.append([m.read(pointer+0xc),m.read(pointer+0x10)]);node(m.read(pointer+8))
        node(m.read(head+4));return dict(selected=m.read(player),entries=out)
    rows=[]
    scenarios=[[(True,10),(True,7),(True,7),(False,7)],[(True,10),(True,6),(True,6),(True,7),(False,6),(False,6),(False,7)],[(True,10),(True,3),(True,7),(False,7),(False,3)]]
    for sequence in scenarios:
        m.write(0x10DCE94,0);steps=[]
        for add,kind in sequence:
            events.clear();m.call(0x584CD0 if add else 0x584D80,0,kind)
            steps.append(dict(add=add,kind=kind,events=list(events),**snapshot()))
        rows.append(steps)
    assert rows[0][-1]['events'][-2][1]=='M_NPERA'
    return rows


def countdown_queries():
    """完整A9FDC0→A9FEB0；世界、地图字段和当前经过时间是输入，取消位及所有期限分支执行原指令。"""
    m=OriginalGameWindows();obj,service,table,room,definition,info,rules=(m.manager+n for n in (0,0x1000,0x2000,0x3000,0x4000,0x5000,0x6000))
    m.write(service,table);m.write(table+0x8c,m.stop+0x100);m.cpu.mem_write(m.stop+0x100,b'\xc3');m.write(0x108C6E8,service);m.write(0x108BDD8,info);m.write(info+0x28,rules)
    m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'))
    def query(cpu,address,size,user):
        """第二次世界查询消失也沿原返回分支，不在Python替换期限或比较结果。"""
        if address==m.stop+0x100:
            sp=cpu.reg_read(UC_X86_REG_ESP);later=m.read(sp) in (0xA9FECF,0xA9FEEC)
            cpu.reg_write(UC_X86_REG_EAX,room if present and not (disappear and later) else 0)
    m.cpu.hook_add(UC_HOOK_CODE,query);rows=[]
    for present,cancelled,special,limit,extra,rules_flag,explicit,elapsed,disappear in product((False,True),(False,True),(False,True),(-1,0,1000),(False,True),(False,True),(False,True),(-1,0,1000),(False,True)):
        m.write(room+0x94,definition);m.write(definition+0xb4,limit);m.write(definition+0x240,100);m.write(room+0xa8,elapsed)
        m.cpu.mem_write(definition+0x23c,bytes([int(extra)]));m.cpu.mem_write(definition+0x220,bytes([int(explicit)]));m.write(rules+0x1bc,int(rules_flag))
        m.cpu.mem_write(obj+0x58,bytes([int(cancelled)]));m.cpu.mem_write(0x108C72A,bytes([int(special)]))
        selected=m.call(0xA9FDC0,obj);selected=selected if selected<0x80000000 else selected-0x100000000
        expired=bool(m.call(0xA9FEB0,obj)&255)
        rows.append(dict(present=present,cancelled=cancelled,special=special,limit=limit,extra=extra,rules_flag=rules_flag,explicit=explicit,elapsed=elapsed,disappear=disappear,selected=selected,expired=expired))
    assert any(r['expired'] for r in rows) and all(not r['expired'] for r in rows if r['cancelled'])
    return rows


def steel_landing():
    """完整6C6C60及真实4A77D0/BC3E90；资源/构造/地图查询/世界登记是记录边界，Dust时钟保持原保护值。"""
    from reference_regeneration_exe import OriginalRegenerationClock
    m=OriginalRegenerationClock();obj=m.actor;table=m.actor_table;animation=0x2070000;dust=0x2070200;handle=0x2071000;header=0x2072000;motions=0x2073000
    slots=[(0xa0,0x100,'c3'),(0x98,0x200,'b841010000c3'),(0x9c,0x300,'b8e6000000c3'),(0x2ec,0x400,'c20400'),(0xfc,0x500,'c20400'),(0xb8,0x600,'c20800'),(0xb4,0x700,'c20400'),(0x170,0x800,'c20400')]
    for slot,offset,code in slots:m.write_i(table+slot,m.code+0x7000+offset);m.cpu.mem_write(m.code+0x7000+offset,bytes.fromhex(code))
    # 构造器边界只装入真实布局；随后6C6C60仍自行覆盖Dust原虚表并调其真实+58。
    for address,code in ((0x401E80,'c20400'),(0xADE260,'c20c00'),(0x4A1690,'8bc1c20c00'),(0x51F090,'c21c00'),(0x548E20,'c20800'),(0x4AAE90,'c3')):m.cpu.mem_write(address,bytes.fromhex(code))
    place=m.code+0x7900;m.cpu.mem_write(place,bytes.fromhex('c20c00'));m.write_i(0xD248F4+0x8c,place)
    events=[];allocations=0
    def capture(cpu,address,size,user):
        """只记录被原入口调用的接口，+58和所有计时器转换继续执行原机器码。"""
        nonlocal allocations
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x401E80:cpu.reg_write(UC_X86_REG_EAX,animation if allocations==0 else dust);allocations+=1
        elif address==0xADE260:cpu.reg_write(UC_X86_REG_EAX,animation)
        elif address==m.code+0x7100:cpu.reg_write(UC_X86_REG_EAX,height&0xffffffff)
        elif address==m.code+0x7400:events.append(dict(kind='attack',value=m.read_i(sp+4)))
        elif address==0x548E20:events.append(dict(kind='shake',arguments=[m.read_i(sp+4),m.read_i(sp+8)]))
        elif address==0x4A77D0:events.append(dict(kind='time_source',value=m.read_i(sp+4)))
        elif address==0x51F090:events.append(dict(kind='register',arguments=[m.read_i(sp+4+i*4) for i in range(7)]))
        elif address==place:events.append(dict(kind='position',value=[m.read_i(sp+4+i*4) for i in range(3)]))
        elif address==m.code+0x7500:events.append(dict(kind='body',value=m.read_i(sp+4)))
        elif address==m.code+0x7600:cpu.reg_write(UC_X86_REG_EAX,int(passable));events.append(dict(kind='xy',arguments=[m.read_i(sp+4),m.read_i(sp+8)]))
        elif address==m.code+0x7700:cpu.reg_write(UC_X86_REG_EAX,int(z_passable));events.append(dict(kind='z',value=m.read_i(sp+4)))
        elif address==m.code+0x7800:events.append(dict(kind='destroy'))
        elif address==0x4AAE90:events.append(dict(kind='base'))
    # 钩子中不可递归emu_start，登记时钟来源在完整入口返回后读取。
    m.cpu.hook_add(UC_HOOK_CODE,capture);rows=[]
    for landed,height,passable,z_passable in product((False,True),(-1,0,1),(False,True),(False,True)):
        m.cpu.mem_write(obj+0x87c,bytes([int(landed)]));m.write_i(obj+0xf4,motions);m.write_i(motions,123)
        m.write_i(dust+0xd8,animation);m.write_i(dust+0xe0,header);m.write_i(header,header);m.write_i(dust+0xc8,handle)
        m.write_i(handle+0x78,0);m.write_i(m.clock_data,100);m.write_i(m.clock_data+8,5000)
        clocks=[dust+0x20,dust+0x50,dust+0x80,animation+0x20,handle+0xa0]
        for clock in clocks:
            for offset,value in ((8,0),(0x10,1),(0x18,0),(0x20,0),(0x28,0)):m.protect(clock+offset,value)
            m.call(0xBC3BF0,[0,0],receiver=clock)
        m.write_i(m.clock_data,125);events.clear();allocations=0;m.call(0x6C6C60,[],receiver=obj)
        source=m.call(0x402180,[],receiver=animation+0x28);elapsed=m.call(0xBC3B90,[],receiver=animation+0x20)
        m.write_i(m.clock_data+8,5040);m.write_i(m.clock_data,1000);later=m.call(0xBC3B90,[],receiver=animation+0x20)
        first=list(events);events.clear();m.call(0x6C6C60,[],receiver=obj)
        rows.append(dict(landed=landed,height=height,passable=passable,z_passable=z_passable,after=bool(m.cpu.mem_read(obj+0x87c,1)[0]),events=first,again=list(events),source=source,elapsed=elapsed,later=later))
    assert any(e['kind']=='time_source' for r in rows for e in r['events'])
    return rows


def cloud_added():
    """完整6C3F80；RTTI与来源虚接口显式输入，真实6C3090换动作作为记录边界。"""
    m=OriginalGameWindows();cloud,table,target,other=(m.manager+n for n in (0,0x1000,0x2000,0x3000));m.write(target,table)
    stub=m.stop+0x100;m.write(table+0x198,stub);m.cpu.mem_write(stub,b'\xc3')
    for address,code in ((0x4A5FE0,'c20400'),(0xC5BA03,'c3'),(0x6C3090,'c20400')):m.cpu.mem_write(address,bytes.fromhex(code))
    events=[]
    def capture(cpu,address,size,user):
        """输入只决定对象类型及直接来源，派生回调自身判断后才会记录动作二。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0xC5BA03:cpu.reg_write(UC_X86_REG_EAX,target if passive else 0)
        elif address==stub:cpu.reg_write(UC_X86_REG_EAX,cloud if own else other)
        elif address==0x6C3090:events.append(m.read(sp+4))
    m.cpu.hook_add(UC_HOOK_CODE,capture);rows=[]
    for present,passive,own in product((False,True),(False,True),(False,True)):
        events.clear();m.call(0x6C3F80,cloud,target if present else 0);rows.append(dict(present=present,passive=passive,own=own,motions=list(events)))
    assert sum(bool(r['motions']) for r in rows)==1
    return rows


def cloud_targets():
    """完整6C5F60扫描原世界被动对象向量及绝对坐标比较；输出vector插入仅记录原候选身份。"""
    m=OriginalGameWindows();cloud,table,world,inventory,target,out=(m.manager+n for n in (0,0x1000,0x2000,0x3000,0x4000,0x5000))
    for obj in (cloud,target):m.write(obj,table)
    for slot,stub,code in ((0x98,0x100,'8b8100050000c3'),(0x9c,0x200,'8b8104050000c3')):
        m.write(table+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.cpu.mem_write(0x4FFC00,bytes.fromhex('c20400'));m.write(cloud+0xd4,world);m.write(cloud+0x500,321,230);m.write(world+0x90,inventory,inventory+4);m.write(inventory,target)
    selected=[]
    def capture(cpu,address,size,user):
        """保留原库存迭代和边界比较，只在append接口读取已通过的对象指针。"""
        if address==0x4FFC00:
            sp=cpu.reg_read(UC_X86_REG_ESP);selected.append(m.read(m.read(sp+4))==target)
    m.cpu.hook_add(UC_HOOK_CODE,capture);rows=[]
    for dx,dy,index in product((-201,-200,0,200,201),(-101,-100,0,100,101),(30496,30498)):
        m.write(target+0x1d8,index);m.write(target+0x500,321+dx,230+dy);selected.clear();m.call(0x6C5F60,cloud,200,100,out)
        rows.append(dict(dx=dx,dy=dy,index=index,selected=bool(selected)))
    assert sum(r['selected'] for r in rows)==9
    return rows


def scene_empty_sound():
    """86EA30实际进入5041D0的空槽路径；25号没有资源声明时不抽随机、不创建声音。"""
    m=OriginalGameWindows();obj,table=m.manager,m.manager+0x4000;m.write(obj,table);m.write(table+0x56c,0x5041D0)
    query=m.stop+0x100;m.cpu.mem_write(query,bytes.fromhex('31c0c3'));m.write(table+0x400,query)
    for address,code in ((0x4A5FE0,'c20400'),(0x584CD0,'c3')):m.cpu.mem_write(address,bytes.fromhex(code))
    events=[]
    def capture(cpu,address,size,user):
        """调用者仍给出25/-1；空音效表让原选择器在位置查询、随机和发声之前返回。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x5041D0:events.append(dict(kind='selector',arguments=[m.read(sp+4),m.read(sp+8)]))
        elif address==0x584CD0:events.append(dict(kind='bgm_register',value=m.read(sp+4)))
        elif address in (0x92B830,0xB30C10):raise AssertionError('empty DarkSteel sound slot must not choose a resource')
    m.cpu.hook_add(UC_HOOK_CODE,capture);m.call(0x86EA30,obj,obj)
    assert events==[dict(kind='selector',arguments=[25,0xffffffff]),dict(kind='bgm_register',value=7)]
    return events
