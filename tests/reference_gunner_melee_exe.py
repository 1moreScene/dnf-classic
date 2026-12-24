"""固定 EXE 的 FastKnee 参数分支与输入状态门；外部技能查询、安装和安全容器用明确边界提供。"""
import struct
import re
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows
from reference_pvf import Archive
from pathlib import Path


def skill_data(pvf, path):
    """读取同版 SKL 地下城数据，保留原有列宽与静态列。"""
    raw=pvf.read(path).decode('cp949')
    dungeon=re.search(r'\[dungeon\](.*?)\[/dungeon\]',raw,re.S)[1]
    values=list(map(int,re.search(r'\[level info\](.*?)\[/level info\]',dungeon,re.S)[1].split()))
    width=values.pop(0)
    static_match=re.search(r'\[static data\](.*?)\[/static data\]',dungeon,re.S)
    static=[] if static_match is None else list(map(int,static_match[1].split()))
    return width,values,static


def afterimage_parameters():
    """执行 70E709 两次真实 5B9FF0 调用，读取三个档位的九字段配置。"""
    m=OriginalGameWindows()
    actor,appendage=m.manager,m.manager+0x5000
    m.write(actor+0x3D14,appendage)
    m.cpu.reg_write(UC_X86_REG_ESI,actor)
    m.cpu.reg_write(UC_X86_REG_EAX,appendage)
    m.cpu.reg_write(UC_X86_REG_EDI,0xFFFFFFFF)
    m.cpu.reg_write(UC_X86_REG_EBP,m.stack+256)
    m.cpu.reg_write(UC_X86_REG_ESP,m.stack)
    m.cpu.emu_start(0x70E709,0x70E762,count=1000)
    return [[m.read(appendage+0x70+grade*0x24+i*4) for i in range(9)] for grade in range(3)]


def windmill_windows():
    """执行 721394…721493 原滑铲关闭和起身回旋开启窗口，不把整个受击状态视为可发动。"""
    m=OriginalGameWindows()
    table,actor,skill=m.manager,m.manager+0x1000,m.manager+0x6000
    m.write(actor,table)
    for offset,stub,code in ((0x6A0,0x100,'c20400'),(0x5B8,0x200,'c3')):
        m.write(table+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x402180,'8b01c3'),(0xBC3B90,'c3'),(0x5619D0,'c20400'),(0x565DE0,'c3')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    changes=[]

    def record(cpu,address,size,user):
        """外部仅提供时钟、恢复门和现有允许位，实际开关方向及边界保留原指令。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x100:cpu.reg_write(UC_X86_REG_EAX,skill)
        elif address==m.stop+0x200:cpu.reg_write(UC_X86_REG_EAX,int(can_recover))
        elif address==0xBC3B90:cpu.reg_write(UC_X86_REG_EAX,now)
        elif address==0x565DE0:cpu.reg_write(UC_X86_REG_EAX,int(enabled))
        elif address==0x5619D0:changes.append(bool(m.read(sp+4)))

    m.cpu.hook_add(UC_HOOK_CODE,record)
    rows=[]
    for state in (4,12):
        for phase in (0,2):
            for can_recover in (False,True):
                for enabled in (False,True):
                    for deadline in (-1,10):
                        for now in (9,10,11):
                            changes.clear()
                            m.write(actor+0x1E20,state);m.write(actor+0x1FD4,phase)
                            m.write(actor+0x34B8,deadline);m.write(actor+0x3520,deadline)
                            m.cpu.mem_write(actor+0x2304,bytes([enabled]))
                            for register,value in ((UC_X86_REG_ESI,actor),(UC_X86_REG_EBX,0),
                                    (UC_X86_REG_EBP,m.stack+256),(UC_X86_REG_ESP,m.stack)):
                                m.cpu.reg_write(register,value)
                            m.cpu.emu_start(0x721394,0x721493,count=1000)
                            signed=lambda at:struct.unpack('<i',m.cpu.mem_read(actor+at,4))[0]
                            rows.append(dict(state=state,phase=phase,can_recover=can_recover,enabled=enabled,
                                deadline=deadline,now=now,changes=list(changes),
                                attack_enabled=bool(m.cpu.mem_read(actor+0x2304,1)[0]),
                                dash_deadline=signed(0x34B8),recovery_deadline=signed(0x3520)))
    return rows


def triple_lift_parameters():
    """执行 67779D…677A6A 独立浮空弹安装；32列一只乘已安装倍率，不再归一固定攻击力。"""
    m=OriginalGameWindows()
    table,actor,bullet,btable,skill,triple=(m.manager+n for n in (0,0x1000,0x6000,0x8000,0x9000,0xA000))
    m.write(actor,table);m.write(bullet,btable)
    for receiver,offset,stub,code in ((table,0x6A0,0x100,'c20400'),(table,0x670,0x200,'c20400'),(btable,0x1DC,0x300,'33c0c3')):
        m.write(receiver+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x402180,'8b01c3'),(0x404540,'8b4424048b108911c20400'),
            (0x562690,'c22000'),(0x4D9B00,'c21400')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    columns=[]

    def record(cpu,address,size,user):
        """角色等级与 SKL 列查询由边界提供，原列索引、写入偏移、归一和追加百分比均执行原指令。"""
        sp=cpu.reg_read(UC_X86_REG_ESP);first=m.read(sp+4)
        if address==m.stop+0x100:cpu.reg_write(UC_X86_REG_EAX,triple if first==32 else skill)
        elif address==m.stop+0x200:cpu.reg_write(UC_X86_REG_EAX,1 if first==32 else level)
        elif address in (0x562690,0x4D9B00):
            is_triple=cpu.reg_read(UC_X86_REG_ECX)==triple
            columns.append([f'{address:X}',32 if is_triple else 47,first])
            cpu.reg_write(UC_X86_REG_EAX,triple_values[first] if is_triple else values[first])

    m.cpu.hook_add(UC_HOOK_CODE,record)
    pvf=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf')
    width,data,_=skill_data(pvf,'skill/atgunner/liftshot.skl')
    _,triple_values,_=skill_data(pvf,'skill/atgunner/tripleclutch.skl')
    rows=[]
    for level in (1,5,20):
        values=data[(level-1)*width:level*width]
        for combo in (False,True):
            columns.clear();m.write(bullet+0x88C,level);m.write(bullet+0x884,60)
            m.cpu.mem_write(actor+0x3D10,bytes([combo]))
            for register,value in ((UC_X86_REG_EDI,actor),(UC_X86_REG_ESI,bullet),
                    (UC_X86_REG_EBP,m.stack+256),(UC_X86_REG_ESP,m.stack)):
                m.cpu.reg_write(register,value)
            m.cpu.emu_start(0x67779D,0x677A6A,count=2000)
            integer=lambda at:struct.unpack('<i',m.cpu.mem_read(bullet+at,4))[0]
            rows.append(dict(level=level,combo=combo,values=values,additional=triple_values[1],columns=list(columns),
                damage_bonus=integer(0x244),damage=struct.unpack('<f',m.cpu.mem_read(bullet+0x234,4))[0],
                push=integer(0x324),lift=integer(0x32C)))
    return rows


def afterimage_sampling():
    """执行 5BA570 原定时门；外部帧快照和过期容器分别记录，不替代时间比较。"""
    m=OriginalGameWindows()
    table,actor,appendage=m.manager,m.manager+0x1000,m.manager+0x5000
    m.write(actor,table)
    m.write(table+0x100,m.stop+0x100)
    m.cpu.mem_write(m.stop+0x100,bytes.fromhex('33c0c3'))
    m.cpu.mem_write(0x5BA390,bytes.fromhex('c20400'))
    m.cpu.mem_write(0x5BA490,bytes.fromhex('c3'))
    m.cpu.mem_write(0xBC3B90,bytes.fromhex('c3'))
    captured=[]

    def record(cpu,address,size,user):
        """保留原 F0 读写和 interval 边界，仅向公共时钟查询提供当前时间。"""
        if address==0xBC3B90:cpu.reg_write(UC_X86_REG_EAX,now)
        elif address==0x5BA390:captured.append(True)

    m.cpu.hook_add(UC_HOOK_CODE,record)
    rows=[]
    for grade in range(3):
        m.write(0x114F90C,grade)
        m.write(appendage+0x74+grade*0x24,40)
        for stopped in (False,True):
            for last in (-1,0,10,40):
                for now in (0,39,40,41,79,80):
                    m.write(appendage+0xF0,last)
                    m.cpu.mem_write(appendage+0xF4,bytes([0,stopped]))
                    captured.clear()
                    m.call(0x5BA570,appendage,actor)
                    rows.append(dict(grade=grade,stopped=stopped,last=last,now=now,
                        captured=bool(captured),next_last=struct.unpack('<i',m.cpu.mem_read(appendage+0xF0,4))[0]))
    return rows


def windmill_parameters():
    """执行 70D2EE…70D4EC 原参数与两轴安装，技能查询仅提供资源中的原始列。"""
    m=OriginalGameWindows()
    table,obj,skill,move=(m.manager+n for n in (0,0x1000,0x6000,0x7000))
    m.write(obj,table)
    for offset,stub,code in ((0x1DC,0x100,'33c0c3'),(0x4BC,0x200,'c21800'),
            (0x4B0,0x300,'c21800'),(0x4C4,0x400,'c20c00'),
            (0x6A0,0x500,'c20400'),(0x670,0x600,'c20400')):
        m.write(table+offset,m.stop+stub)
        m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0x404540,bytes.fromhex('8b4424048b108911c20400'))
    for address,code in ((0x4D9B00,'c21400'),(0x562690,'c22000'),(0x562570,'c20800')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    speeds,axes,columns=[],[],[]
    row,static,move_level=[0]*4,[0],0

    def record(cpu,address,size,user):
        """记录实际栈顺序并提供原接口边界，不替换乘法、除法、浮点和截断指令。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        first=m.read(sp+4)
        if address==m.stop+0x500:
            cpu.reg_write(UC_X86_REG_EAX,move if first==35 else skill)
        elif address==m.stop+0x600:
            cpu.reg_write(UC_X86_REG_EAX,move_level if first==35 else level)
        elif address in (0x4D9B00,0x562690):
            moving=cpu.reg_read(UC_X86_REG_ECX)==move
            columns.append([f'{address:X}',35 if moving else 3,first])
            cpu.reg_write(UC_X86_REG_EAX,(moves if moving else row)[first])
        elif address==0x562570:
            cpu.reg_write(UC_X86_REG_EAX,static[first])
        elif address==m.stop+0x200:
            values=[m.read(sp+4+4*i) for i in range(6)]
            speeds.append(values[:4]+[struct.unpack('<f',v.to_bytes(4,'little'))[0] for v in values[4:]])
        elif address==m.stop+0x300:
            axes.append([m.read(sp+4+4*i) for i in range(6)])

    m.cpu.hook_add(UC_HOOK_CODE,record)
    pvf=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf')
    rows=[]
    for female in (False,True):
        job="atgunner" if female else "gunner"
        width,data,static=skill_data(pvf,f'skill/{job}/windmill.skl')
        move_width,move_data,_=skill_data(pvf,f'skill/{job}/airraid.skl')
        assert width==4
        for level in (1,20,30):
            row=data[(level-1)*width:level*width]
            for move_level,moves in ((0,[0,0]),(16,move_data[15*move_width:15*move_width+2])):
                speeds.clear();axes.clear();columns.clear()
                m.cpu.reg_write(UC_X86_REG_ESI,obj)
                m.cpu.reg_write(UC_X86_REG_EBP,m.stack+256)
                m.cpu.reg_write(UC_X86_REG_ESP,m.stack)
                m.cpu.emu_start(0x70D2EE,0x70D4EC,count=5000)
                rows.append(dict(female=female,level=level,values=row,static=static,
                    move_level=move_level,move_values=moves,columns=list(columns),
                    damage_bonus=struct.unpack('<i',m.cpu.mem_read(obj+0x244,4))[0],
                    damage=struct.unpack('<f',m.cpu.mem_read(obj+0x234,4))[0],
                    count=m.read(obj+0x3528),speeds=list(speeds),axes=list(axes)))
    return rows


def windmill_phases():
    """执行 71C9EA 原回旋更新；灰尘创建在调用前停止，其余重播、脱层和请求保持原分支。"""
    m=OriginalGameWindows()
    table,obj,ani,stand,frame=(m.manager+n for n in (0,0x1000,0x6000,0x7000,0x8000))
    m.write(obj,table)
    for offset,stub,code in ((0x1AC,0x100,'c3'),(0x2A0,0x200,'c21400'),
            (0x108,0x300,'c20400'),(0x3B0,0x400,'c20400'),(0xFC,0x500,'c20400')):
        m.write(table+offset,m.stop+stub)
        m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0xAD9BC0,'c20400'),(0xAD8030,'c20400'),
            (0x4A5210,'c20400'),(0x4C9620,'c20400')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    actions=[]

    def record(cpu,address,size,user):
        """保存原 +1AC、+FC、+108 等接口调用；不把请求行为改写成 Python 状态机。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        receiver=cpu.reg_read(UC_X86_REG_ECX)
        if address==m.stop+0x100:actions.append(['clear'])
        elif address==m.stop+0x200:actions.append(['state',m.read(sp+4)])
        elif address==m.stop+0x300:actions.append(['detach',m.read(sp+4)-obj])
        elif address==m.stop+0x400:
            actions.append(['motion',m.read(sp+4)])
            cpu.reg_write(UC_X86_REG_EAX,stand)
        elif address==m.stop+0x500:m.write(obj+0xD8,m.read(sp+4))
        elif address==0xAD9BC0:actions.append(['restart',receiver-obj])
        elif address==0xAD8030:cpu.reg_write(UC_X86_REG_EAX,frame)
        elif address==0x4A5210:actions.append(['delay',m.read(m.read(sp+4))])
        elif address==0x4C9620:actions.append(['seek',m.read(sp+4)])
        elif address==0x71CB00:
            actions.append(['dust'])
            cpu.emu_stop()

    m.cpu.hook_add(UC_HOOK_CODE,record)
    rows=[]
    for female in (False,True):
        for count in (1,2):
            for current in range(count+1):
                for body_frame in (0,2):
                    for cleared in (False,True):
                        for ended in (False,True):
                            actions.clear()
                            m.write(obj+0xD8,ani)
                            m.write(obj+0x3524,current,count)
                            m.cpu.mem_write(obj+0x352C,bytes([cleared]))
                            m.cpu.mem_write(obj+0x2414,bytes([female]))
                            m.write(obj+0x3530,obj+0x9000,obj+0xA000,obj+0xB000,77)
                            m.write(ani+0xF8,body_frame)
                            m.write(ani+0x168,0x20 if ended else 0)
                            m.cpu.reg_write(UC_X86_REG_ESI,obj)
                            m.cpu.reg_write(UC_X86_REG_EBP,m.stack+256)
                            m.cpu.reg_write(UC_X86_REG_ESP,m.stack)
                            m.cpu.emu_start(0x71C9EA,0x720F07,count=2000)
                            rows.append(dict(female=female,count=count,current=current,frame=body_frame,
                                cleared=cleared,ended=ended,next_current=m.read(obj+0x3524),
                                next_cleared=bool(m.cpu.mem_read(obj+0x352C,1)[0]),actions=list(actions)))
    return rows


def parameters(triple=False):
    """执行 70E793…70EAB8，不替换参数列选择、整数除法、浮点缩放和六项速度实参。"""
    m=OriginalGameWindows()
    table,obj,skill,values=(m.manager+n for n in (0,0x1000,0x6000,0x7000))
    m.write(obj,table)
    m.write(obj+0x345C,m.manager+0x8000)
    for offset, stub, code in ((0x3B0,0x100,'c20400'),(0xFC,0x200,'c20400'),
        (0x1A4,0x300,'c20400'),(0x4B0,0x400,'c21800'),(0x4C4,0x500,'c20c00'),
        (0x104,0x600,'c22800'),(0x1DC,0x700,'33c0c3'),(0x4BC,0x800,'c21800'),
        (0x118,0x900,'c21000')):
        m.write(table+offset,m.stop+stub)
        m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.write(table+0x6A0,m.stop+0xA00)
    m.cpu.mem_write(m.stop+0xA00,bytes.fromhex('c20400'))
    m.write(table+0x670,m.stop+0xB00)
    m.cpu.mem_write(m.stop+0xB00,bytes.fromhex('b801000000c20400'))
    m.cpu.mem_write(0x537A00,bytes.fromhex('33c0c20400'))
    m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'))
    # 保护写入器只替换存储表示；保留原代码给出的目标偏移和值。
    m.cpu.mem_write(0x404540,bytes.fromhex('8b4424048b108911c20400'))
    m.cpu.mem_write(0x46F2F0,bytes.fromhex('8b442404d901d800d919c20400'))
    m.cpu.mem_write(0x4D9B00,bytes.fromhex('8b4424048b0485')+values.to_bytes(4,'little')+bytes.fromhex('c21400'))
    m.cpu.mem_write(0x562690,bytes.fromhex('c22000'))
    m.cpu.mem_write(0x7010A0,bytes.fromhex('c20800'))
    speeds,sounds,columns=[],[],[]

    def record(cpu,address,size,user):
        """记录真实接口边界，不能从反编译的嵌套调用排列猜列号或六参顺序。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x800:
            raw=[m.read(sp+4+4*i) for i in range(6)]
            speeds.append(raw[:4]+[struct.unpack('<f',v.to_bytes(4,'little'))[0] for v in raw[4:]])
        elif address==m.stop+0x900:
            sounds.append(bytes(cpu.mem_read(m.read(sp+4),100)).decode('utf-16le').split('\0')[0])
        elif address in (0x4D9B00,0x562690):
            columns.append([f'{address:X}',m.read(sp+4)])
            if address==0x562690:
                combo=cpu.reg_read(UC_X86_REG_ECX)==skill+0x100
                cpu.reg_write(UC_X86_REG_EAX,additional if combo else values_row[m.read(sp+4)])
        elif address==m.stop+0xA00:
            cpu.reg_write(UC_X86_REG_EAX,skill+0x100 if m.read(sp+4)==32 else skill)

    m.cpu.hook_add(UC_HOOK_CODE,record)
    rows=[]
    pvf=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf')
    raw=pvf.read('skill/gunner/fastknee.skl').decode('cp949')
    dungeon=re.search(r'\[dungeon\](.*?)\[/dungeon\]',raw,re.S)[1]
    data=list(map(int,re.search(r'\[level info\](.*?)\[/level info\]',dungeon,re.S)[1].split()))
    width=data.pop(0)
    assert width==7
    _,triple_data,_=skill_data(pvf,'skill/atgunner/tripleclutch.skl')
    additional=triple_data[0]
    for level in (1,11,24):
        values_row=data[(level-1)*width:level*width]
        for female in (False,True):
            m.write(values,*values_row)
            m.write(obj+0x234,0)
            m.write(obj+0x3D10,int(triple))
            m.cpu.mem_write(obj+0x2414,bytes([female]))
            for register,value in ((UC_X86_REG_ESI,obj),(UC_X86_REG_EBP,m.stack+256),
                (UC_X86_REG_ESP,m.stack),(UC_X86_REG_EDI,0xFFFFFFFF)):
                m.cpu.reg_write(register,value)
            m.write(m.stack+256-0x2C,0)
            speeds.clear();sounds.clear();columns.clear()
            m.cpu.emu_start(0x70E793,0x7160D4,count=10000)
            integer=lambda at:struct.unpack('<i',m.cpu.mem_read(obj+at,4))[0]
            floating=lambda at:struct.unpack('<f',m.cpu.mem_read(obj+at,4))[0]
            rows.append(dict(female=female,level=level,values=values_row,columns=list(columns),
                damage_bonus=integer(0x244),damage=floating(0x234),probability=floating(0x288),
                status_level=integer(0x2A0),duration=integer(0x2D0),hit_scale=floating(0x3BC),
                speeds=list(speeds),sounds=list(sounds)))
            if triple:rows[-1]['additional']=additional
    expected=[['4D9B00',6],['4D9B00',0]]+([['562690',0]] if triple else [])+[
        ['562690',2],['562690',3],['562690',4],['562690',5],['562690',1]]
    assert all(row['columns']==expected for row in rows)
    return rows


def inputs():
    """7218DF…7219CD 覆盖原状态集合、查询失败、消耗失败、普通/TwinGun请求和结束回站立。"""
    m=OriginalGameWindows()
    table,obj,ani=(m.manager+n for n in (0,0x1000,0x6000))
    m.write(obj,table)
    m.write(obj+0xD8,ani)
    m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0x56B360,b'\xC3')
    m.cpu.mem_write(0x6FE180,b'\xC3')
    m.write(table+0x760,m.stop+0x100)
    m.cpu.mem_write(m.stop+0x100,bytes.fromhex('33c0c20800'))
    m.write(table+0x78C,m.stop+0x200)
    m.cpu.mem_write(m.stop+0x200,bytes.fromhex('c21000'))
    m.write(table+0x2A0,m.stop+0x300)
    m.cpu.mem_write(m.stop+0x300,bytes.fromhex('c21400'))
    uses,requests=[],[]
    accepted=True

    def record(cpu,address,size,user):
        """只提供公共使用接口的布尔结果，保存原代码实际压入的全部标志。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x56B360:cpu.reg_write(UC_X86_REG_EAX,0 if matched else 0xFFFFFFFF)
        elif address==0x6FE180:cpu.reg_write(UC_X86_REG_EAX,int(transformed))
        elif address==m.stop+0x200:
            uses.append([m.read(sp+4+i*4) for i in range(4)])
            cpu.reg_write(UC_X86_REG_EAX,int(accepted))
        elif address==m.stop+0x300:
            requests.append([m.read(sp+4+i*4) for i in range(5)])

    m.cpu.hook_add(UC_HOOK_CODE,record)
    rows=[]
    for state in (0,3,4,6,8,11,19,23,46,49):
        for transformed in (False,True):
            for matched in (False,True):
                for accepted in (False,True):
                    for ended in (False,True):
                        m.write(obj+0x1E20,state)
                        m.write(ani+0x168,0x20 if ended else 0)
                        m.cpu.reg_write(UC_X86_REG_ESI,obj)
                        m.cpu.reg_write(UC_X86_REG_EBX,0)
                        m.cpu.reg_write(UC_X86_REG_EBP,m.stack+256)
                        m.cpu.reg_write(UC_X86_REG_ESP,m.stack)
                        uses.clear();requests.clear()
                        m.cpu.emu_start(0x7218DF,0x7219CD,count=2000)
                        rows.append(dict(state=state,transformed=transformed,matched=matched,accepted=accepted,
                            ended=ended,uses=list(uses),requests=list(requests)))
    return rows


if __name__=='__main__':
    import json
    print(json.dumps(dict(parameters=parameters(),inputs=inputs()),indent=2))
