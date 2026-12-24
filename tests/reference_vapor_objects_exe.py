"""在固定 EXE 隔离执行维波物件；外部场景、时钟、动画和创建接口只作为输入边界。"""
from reference_game_windows_exe import OriginalGameWindows
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP
import struct


def schedule_order():
    """逐项核对同版战斗帧先派发消息、后更新对象；静态顺序不冒充实际延迟观测。"""
    m=OriginalGameWindows()
    calls=[(0xB18A93,0x44B700),(0x44B733,0xBDF010),(0xBDF14C,0xBE19A0),
        (0xB18BD5,0x550200),(0x550400,0x51E180)]
    for instruction,target in calls:
        data=bytes(m.cpu.mem_read(instruction,5))
        assert data[0]==0xE8 and instruction+5+struct.unpack('<i',data[1:])[0]==target
    assert bytes(m.cpu.mem_read(0xBDF172,3))==bytes.fromhex('ff5204')
    assert m.read(0xD1CB34+4)==0x942550
    assert bytes(m.cpu.mem_read(0x51E1A3,3))==bytes.fromhex('ff5220')
    return dict(calls=[[f'{at:X}',f'{target:X}'] for at,target in calls],
        receive=['BDF172','D1CB34+4','942550'],update=['51E1A3','object+20','4A8980'],
        scope='静态战斗帧先收包后推进，不保证气泡阶段二早于本次 13；真实跨席时钟及延迟未观测。')


def physics_defaults():
    """执行原 4A91E0→522430 构造，零加速度及无限剩余时间不从现有 Rust 值推导。"""
    from unicorn.x86_const import UC_X86_REG_EIP
    m=OriginalGameWindows()
    obj,owner=m.manager,m.manager+0x1000
    m.cpu.mem_write(obj,b'\xcc'*0x13C)
    m.cpu.mem_write(0x405070,b'\xc3')
    m.cpu.mem_write(0x4044C0,b'\xc3')
    m.cpu.mem_write(0x522710,b'\xc3')

    def secure_boundary(cpu,address,size,user):
        """仅省略加密字段注册写回；从 5224DA 起两份运动记录初始化仍执行原指令。"""
        cpu.reg_write(UC_X86_REG_EIP,0x5224DA)

    m.cpu.hook_add(UC_HOOK_CODE,secure_boundary,begin=0x5224A0,end=0x5224A0)
    m.call(0x4A91E0,obj,owner)

    def record(pointer):
        """原记录 +1C 为加速度、+28 为时间，方向为末端单字节。"""
        return dict(position=[m.read(pointer+4+4*i) for i in range(3)],
            velocity=[m.read(pointer+16+4*i) for i in range(3)],
            acceleration=[struct.unpack('<i',m.cpu.mem_read(pointer+28+4*i,4))[0] for i in range(3)],
            remaining=[struct.unpack('<i',m.cpu.mem_read(pointer+40+4*i,4))[0] for i in range(3)],
            direction=m.cpu.mem_read(pointer+52,1)[0])

    current,previous=record(obj+8),record(obj+0x3D)
    assert current==previous==dict(position=[0,0,0],velocity=[0,0,0],acceleration=[0,0,0],remaining=[-1,-1,-1],direction=1)
    assert m.read(obj+0x74)==owner
    return dict(current=current,previous=previous)


def bubble_cases():
    """执行原气泡的四阶段和真实 +268 回调，记录状态、HP 请求、脱离 PTL 和 14 参数。"""
    m=OriginalGameWindows()
    table,obj,doc,values,motions,ani,target,target_table,control=(m.manager+n for n in (0,0x1000,0x3000,0x4000,0x5000,0x6000,0x7000,0x8000,0x9000))
    m.write(obj,table);m.write(target,target_table);m.write(obj+0xD8,ani)
    m.write(obj+0x208,values);m.write(obj+0x20C,values+16);m.write(values,1000,7000,2000,30)
    m.write(doc+0x30,values,values+16);m.write(obj+0xF4,motions)
    for i in range(3):m.write(motions+4*i,ani+0x200*(i+1))
    m.write(target+0x500,425,275,10);m.write(target+0x510,900,1000,9)
    m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0x4AAE90,b'\xc3')
    m.cpu.mem_write(0x4AA6D0,bytes.fromhex('b801000000c20c00'))
    m.cpu.mem_write(0x4A8E70,b'\xa1'+control.to_bytes(4,'little')+b'\xc3')
    m.cpu.mem_write(0xBC3BF0,bytes.fromhex('8b442404894128c20800'))
    m.cpu.mem_write(0xBC3B90,bytes.fromhex('8b4104c3'))
    m.cpu.mem_write(0xBC3C70,bytes.fromhex('c7410400000000c3'))
    m.cpu.mem_write(0xC5BA03,bytes.fromhex('8b442404c3'))
    m.cpu.mem_write(0x521F20,bytes.fromhex('c20400'))
    m.cpu.mem_write(0x407070,bytes.fromhex('c20400'))
    m.cpu.mem_write(0x557BF0,b'\xc3')
    m.cpu.mem_write(0x4BBE00,b'\xc3')
    m.cpu.mem_write(0x4FAF50,b'\xc3')
    m.cpu.mem_write(0x46FF80,bytes.fromhex('c20c00'))
    m.cpu.mem_write(0x470250,b'\xc3')
    for offset,stub,code in (
        (0x98,0x100,'8b8100050000c3'),(0x9C,0x200,'8b8104050000c3'),(0xA0,0x300,'8b8108050000c3'),
        (0x84,0x400,'c20c00'),(0x8C,0x500,'c20c00'),(0xFC,0x600,'8b4424048981d8000000c20400'),
        (0x118,0x700,'c21000'),(0x170,0x800,'c20400'),(0x1A0,0x900,'b8'+doc.to_bytes(4,'little').hex()+'c3'),
        (0x37C,0xA00,'c20400'),(0x380,0xB00,'c20400'),(0x23C,0xC00,'8b8118050000c3'),
        (0x240,0xD00,'8b8110050000c3'),(0x244,0xE00,'8b8114050000c3'),
        (0x2A0,0xF00,'c21400'),(0x2A4,0x1000,'c3'),(0x40C,0x1100,'c20c00'),
    ):
        m.write(table+offset,m.stop+stub);m.write(target_table+offset,m.stop+stub)
        m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.write(table+0x1D8,0x43E640)
    calls,pushed=[],[]

    def record(cpu,address,size,user):
        """仅替换外部接口，实际帧门、阶段、百分比与原常量仍由机器码计算。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0xF00:
            state=m.read(sp+4)
            calls.append(dict(kind='state',state=state,arguments=list(pushed[-5:]) if state==4 else [],
                options=[m.read(sp+4+4*i) for i in (2,3,4)]))
        elif address==m.stop+0x1100:
            calls.append(dict(kind='hp',arguments=[m.read(sp+4+4*i) for i in range(2)]))
        elif address==m.stop+0x800:calls.append(dict(kind='destroy'))
        elif address==m.stop+0x700:
            p=m.read(sp+4);calls.append(dict(kind='sound',tag=bytes(cpu.mem_read(p,90)).decode('utf-16le').split('\0')[0]))
        elif address in (m.stop+0x400,m.stop+0x500):
            calls.append(dict(kind='position',arguments=[m.read(sp+4+4*i) for i in range(3)]))
        elif address==0x521F20:calls.append(dict(kind='detach',argument=m.read(sp+4)))
        elif address==0x4BBE00:
            calls.append(dict(kind='report',arguments=[m.read(sp+4+4*i) for i in range(3,8)]))
        elif address==0x4FAF50:
            calls.append(dict(kind='hit',flags=[m.read(sp+4+4*i) for i in (3,4)]))
        elif address==0x407070:pushed.append(m.read(m.read(sp+4)))

    m.cpu.hook_add(UC_HOOK_CODE,record)
    contacts=[];frames=[]
    for controls in (False,True):
        m.write(control,int(controls))
        for stage in range(4):
            for stuck in (False,True):
                for hp in (0,100,900):
                    m.write(obj+0x87C,stage);m.write(obj+0x8B0,target if stage!=3 else 0)
                    m.write(target+0x510,hp,1000,9);calls.clear();pushed.clear()
                    m.call(0x6C5B10,obj,target,0,int(stuck))
                    contacts.append(dict(controls=controls,stage=stage,stuck=stuck,hp=hp,
                        result=m.read(obj+0x87C),calls=list(calls)))
        for stage in range(4):
            for ended in (False,True):
                for elapsed in (0,1999,2000,2001,6999,7000,7001):
                    for has_target in (False,True):
                        m.write(obj+0x87C,3);m.call(0x6C1F00,obj)
                        m.write(obj+0xD8,ani);m.write(obj+0x87C,stage);m.write(obj+0x8B0,target if has_target else 0)
                        m.write(obj+0x8A8,2000 if stage==3 else 7000);m.write(obj+0x884,elapsed)
                        m.write(target+0x518,9);m.write(ani+0x168,0x20 if ended else 0)
                        calls.clear();pushed.clear();m.call(0x6C2650,obj)
                        frames.append(dict(controls=controls,stage=stage,ended=ended,elapsed=elapsed,target=has_target,
                            result=m.read(obj+0x87C),calls=list(calls)))
    assert any(r['calls']==[dict(kind='hp',arguments=[600,0])] for r in contacts if not r['controls'] and r['stage']==2 and r['hp']==900)
    return dict(contacts=contacts,frames=frames)


def steam_velocity():
    """执行 6C15B0 的三轴及原 BC7400，记录实际传给 522130 的单精度速度位模式。"""
    m=OriginalGameWindows()
    table,obj,values,target,target_table,control=(m.manager+n for n in (0,0x1000,0x3000,0x4000,0x5000,0x6000))
    m.write(obj,table);m.write(target,target_table);m.write(obj+0x208,values);m.write(obj+0x20C,values+20)
    m.write(obj+0x1F0,80);m.write(obj+0x8AC,target);m.write(obj+0x500,321,230,0)
    m.cpu.mem_write(0x4A8E70,b'\xa1'+control.to_bytes(4,'little')+b'\xc3')
    m.cpu.mem_write(0x522130,bytes.fromhex('c20800'))
    for offset,stub,code in ((0x98,0x100,'8b8100050000c3'),(0x9C,0x200,'8b8104050000c3'),
        (0xA0,0x300,'8b8108050000c3'),(0x94,0x400,'8b4424048b848100050000c20400')):
        m.write(table+offset,m.stop+stub);m.write(target_table+offset,m.stop+stub)
        m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.write(table+0x1D8,0x43E640)
    recorded=[]

    def record(cpu,address,size,user):
        """速度设置边界只记录，本段不使用重写的插值公式产生期望。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        recorded.append([m.read(sp+4),m.read(sp+8)])

    m.cpu.hook_add(UC_HOOK_CODE,record,begin=0x522130,end=0x522130)
    rows=[]
    for controls in (False,True):
        m.write(control,int(controls))
        for percentage in (0,25,100,200):
            m.write(values,1000,percentage,2000,50,-20)
            for delta in (-400,-200,-100,-50,-1,0,1,49,50,99,100,199,200,400):
                m.write(target+0x500,321+delta,230+delta,delta-80)
                recorded.clear();m.call(0x6C15B0,obj)
                rows.append(dict(controls=controls,percentage=percentage,delta=delta,velocities=list(recorded)))
    assert any(r['velocities']==[[0,0x44160000],[1,0x43C80000],[2,0x43480000]] for r in rows)
    return rows


def steam_targets():
    """执行 6C3CA0 的两种 RTTI 和最近比较，距离 getter 及敌我判断是明确外部输入。"""
    from unicorn.x86_const import UC_X86_REG_EAX
    m=OriginalGameWindows()
    table,obj,scene,items,control=(m.manager+n for n in (0,0x1000,0x3000,0x4000,0x5000))
    pointers=[m.manager+0x6000+i*0x1000 for i in range(4)]
    m.write(obj,table);m.write(obj+0xD4,scene);m.write(scene+0x90,items,items+16);m.write(items,*pointers)
    m.cpu.mem_write(0xC5BA03,b'\xc3')
    m.cpu.mem_write(0x4FB700,bytes.fromhex('8b4424048b8024050000c20400'))
    m.cpu.mem_write(0x4A8E70,b'\xa1'+control.to_bytes(4,'little')+b'\xc3')
    for offset,stub,code in ((8,0x100,'8b4424048b8020050000c20800'),(0x118,0x200,'c21000'),(0x170,0x300,'c20400')):
        m.write(table+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    destroyed=[]

    def record(cpu,address,size,user):
        """RTTI 边界依据显式角色输入；函数本身的偏好切换与严格比较不替换。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0xC5BA03:
            pointer=m.read(sp+4);kind=m.read(pointer+0x528);requested=m.read(sp+16)
            valid=kind==1 if requested==0xFC6894 else kind in (0,1)
            cpu.reg_write(UC_X86_REG_EAX,pointer if valid else 0)
        elif address==m.stop+0x300:destroyed.append(True)

    m.cpu.hook_add(UC_HOOK_CODE,record)
    rows=[]
    cases=[[(0,500,1),(1,200,1),(1,300,1),(1,300,1)],
        [(0,500,1),(1,0,1),(0,900,1),(2,1000,1)],
        [(0,500,1),(1,200,0),(0,600,1),(1,100,1)],
        [(0,0,1),(0,0,1),(2,900,1),(1,0,0)],
        [(0,10,1),(0,100,1),(0,200,1),(0,200,1)],
        [(2,100,1),(1,200,0),(0,300,0),(2,400,1)]]
    for controls in (False,True):
        m.write(control,int(controls))
        for case in cases:
            m.write(obj+0x8AC,0);m.write(obj+0x8B4,0);destroyed.clear()
            for pointer,(kind,distance,enemy) in zip(pointers,case):m.write(pointer,table);m.write(pointer+0x520,distance,enemy,kind)
            m.call(0x6C3CA0,obj)
            chosen=m.read(obj+0x8AC)
            rows.append(dict(controls=controls,targets=case,selected=pointers.index(chosen) if chosen else None,destroyed=bool(destroyed)))
    assert rows[0]['selected']==2 and rows[1]['selected']==0
    return rows


def defenses():
    """原 6C14F0/6C3C40 的 ATK 类型和元素防御门；元素查询是已明确的外部接口输入。"""
    from unicorn.x86_const import UC_X86_REG_EAX
    m=OriginalGameWindows()
    obj,table,attack,percent=(m.manager+n for n in (0,0x1000,0x2000,0x3000))
    m.write(obj,table);m.write(table+0x1A8,m.stop+0x100)
    m.cpu.mem_write(m.stop+0x100,b'\xb8'+attack.to_bytes(4,'little')+b'\xc3')
    m.cpu.mem_write(0x472480,bytes.fromhex('c20400'))

    def element(cpu,address,size,user):
        """只有元素 getter 替换，保留原两次查询短路顺序和百分比写入。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        index=m.read(sp+4)
        cpu.reg_write(UC_X86_REG_EAX,(m.read(attack+0x600)>>index)&1)

    m.cpu.hook_add(UC_HOOK_CODE,element,begin=0x472480,end=0x472480)
    rows=[]
    for kind in range(5):
        m.write(attack+0x178,kind);result=m.call(0x6C14F0,obj,percent,obj)
        rows.append(dict(class_name='CNBubbleBullet',attack_type=kind,elements=0,kind=result,percent=m.read(percent)))
    for mask in range(16):
        m.write(attack+0x600,mask);result=m.call(0x6C3C40,obj,percent,obj)
        rows.append(dict(class_name='CNSteamChaser',attack_type=0,elements=mask,kind=result,percent=m.read(percent)))
    assert rows[1]['kind']==0 and rows[5]['kind']==3 and rows[6]['kind']==0
    return rows


def cloud_frames():
    """执行 6C28A0、6C2960 和 6C4B10，保留四阶段、两个时钟和 +2D0 十四项参数。"""
    m = OriginalGameWindows()
    table, obj, doc, values, motions, target, targets, target_table, control = (
        m.manager + n for n in (0,0x1000,0x3000,0x4000,0x5000,0x7000,0x8000,0x9000,0xA000))
    m.write(obj, table)
    m.write(obj+0x208, values)
    m.write(obj+0x20C, values+28)
    m.write(values,30070,200,100,1,1000,10,60000)
    m.write(obj+0xF4,motions)
    m.write(doc+0x18,250)
    m.write(doc+0x30,values,values+28)
    m.write(obj+0x500,321,230,0)
    m.write(target,target_table)
    m.write(target+0x500,425,275,0)
    m.write(targets,target,target,target)
    m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0x4AAE90,b'\xc3')
    m.cpu.mem_write(0xAD9BC0,bytes.fromhex('c20400'))
    m.cpu.mem_write(0xBC3BF0,bytes.fromhex('8b442404894128c20800'))
    m.cpu.mem_write(0xBC3B90,bytes.fromhex('8b4104c3'))
    m.cpu.mem_write(0xBC3C70,bytes.fromhex('c7410400000000c3'))
    m.cpu.mem_write(0x4A8E70,b'\xa1'+control.to_bytes(4,'little')+b'\xc3')
    m.cpu.mem_write(0x4FC970,bytes.fromhex('c20c00'))
    for i in range(8):
        m.write(motions+4*i,m.manager+0xB000+0x200*i)
    for offset,stub,code in (
        (0x98,0x100,'8b8100050000c3'),(0x9C,0x200,'8b8104050000c3'),
        (0xA0,0x300,'8b8108050000c3'),
        (0x8C,0x400,'8b4424048981000500008b4424088981040500008b44240c898108050000c20c00'),
        (0xFC,0x500,'8b4424048981d8000000c20400'),
        (0x104,0x600,'c22800'),(0x108,0x700,'c20400'),
        (0x2D0,0x800,'c23800'),(0x170,0x900,'c20400'),
        (0x1A0,0xA00,'b8'+doc.to_bytes(4,'little').hex()+'c3'),
    ):
        m.write(table+offset,m.stop+stub)
        m.write(target_table+offset,m.stop+stub)
        m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.write(table+0x1D8,0x43E640)
    created,attached,removed,destroyed,query = [],[],[],[],[]
    count = 0

    def record(cpu,address,size,user):
        """完整记录参数；选敌函数的返回值和列表是此测试唯一的场景查询输入。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x800:
            created.append([m.read(sp+4+4*i) for i in range(14)])
        elif address==m.stop+0x600:
            attached.append([m.read(sp+4+4*i) for i in range(10)])
        elif address==m.stop+0x700:
            removed.append(m.read(sp+4))
        elif address==m.stop+0x900:
            destroyed.append(m.read(sp+4))
        elif address==0x4FC970:
            query.append([m.read(sp+4+4*i) for i in range(3)])
            m.write(obj+0x8E4,targets if count else 0,targets+4*count if count else 0,targets+4*count if count else 0)
            from unicorn.x86_const import UC_X86_REG_EAX
            cpu.reg_write(UC_X86_REG_EAX,target if count else 0)

    m.cpu.hook_add(UC_HOOK_CODE,record)
    rows=[]
    for stage in range(4):
        for controls in (False,True):
            for ended in (False,True):
                for elapsed in (0,999,1000,60000,60001):
                    for count in (0,1,3):
                        m.write(obj+0x87C,0)
                        m.call(0x6C28A0,obj)
                        m.call(0x6C2960,obj,stage)
                        m.write(obj+0x884,elapsed)
                        m.write(obj+0x8B4,elapsed)
                        m.write(control,int(controls))
                        m.write(obj+0x500,321,230,0)
                        for i in range(8):
                            m.write(m.manager+0xB000+0x200*i+0x168,0x20 if ended else 0)
                        created.clear();attached.clear();removed.clear();destroyed.clear();query.clear()
                        m.call(0x6C4B10,obj)
                        rows.append(dict(stage=stage,controls=controls,ended=ended,elapsed=elapsed,targets=count,
                            result=m.read(obj+0x87C),position=[m.read(obj+0x500+4*i) for i in range(3)],
                            created=list(created),destroyed=list(destroyed),queried=bool(query)))
    assert any(r['created']==[[425,275,0,425,275,30070,10,0,4,100,1,0,0,0]] for r in rows)
    return rows


def collect():
    """只返回已执行的原函数输入输出，不把外部接口替身当作原机制完整回放。"""
    from pathlib import Path
    import hashlib
    return {'exe_sha256':hashlib.sha256(Path('raw-exe/DNF.exe').read_bytes()).hexdigest(),
        'pvf_sha256':hashlib.sha256(Path('dnf-client/Script.pvf').read_bytes()).hexdigest(),
        'scope':'原派生阶段与完整调用参数；场景查询、时钟、ANI 和外部受体接口为显式输入，不等于原客户端联机实测。',
        'cloud_frames':cloud_frames(),'bubble':bubble_cases(),'steam_velocity':steam_velocity(),'steam_targets':steam_targets(),
        'defenses':defenses(),'physics_defaults':physics_defaults(),'schedule_order':schedule_order()}


if __name__=='__main__':
    import json
    from pathlib import Path
    Path('docs/pvf-script/evidence/noirpera-vapor-objects.json').write_text(json.dumps(collect(),ensure_ascii=False,indent=2)+'\n')
