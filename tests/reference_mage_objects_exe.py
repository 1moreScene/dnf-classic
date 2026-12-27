"""原法师派生OBJ读取器；查询、绘制安装为边界，插值和攻击副本写入执行原指令。"""
import struct
from pathlib import Path
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ECX,UC_X86_REG_ESP
from reference_skill_exe import OriginalSkills
from reference_mage_exe import level_columns,static_columns
from reference_pvf import Archive


def fluorescent_parameters():
    """5F4AA0保留原BC7400、C5C294、固定值归一化与主体/附层ADDAC0消费者实参。"""
    return elemental_parameters('launchfluorescent',0x5F4AA0)


def elemental_parameters(name,entry,statuses=None):
    """执行同一组 +374 消费者。提供列表时给雪人三个空槽，并采集原异常写入。"""
    m=OriginalSkills();obj,table,data=m.actor+0x1000,m.actor_table+0x1000,m.actor+0x6000
    for offset,stub,code in ((0x198,0x1200,'c3'),(0x2B8,0x1200,'c3'),(0x1DC,0x1240,'33c0c3'),(0x1A4,0x1280,'c20400')):
        m.write_i(table+offset,m.code+stub);m.cpu.mem_write(m.code+stub,bytes.fromhex(code))
    for address,code in ((0x4A9D80,'c20800'),(0xC5BA03,'c3'),(0x5658E0,'c3'),(0x562760,'c21800'),
            (0x562690,'c22000'),(0x562570,'c20800'),(0xADDAC0,'c20400'),(0x72DA60,'c20c00')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    # 438B60的保护float读取按已执行的两份池写入结果读出，不替换原伤害计算。
    floating=m.actor+0x7000
    m.cpu.mem_write(0x438B60,b'\xD9\x05'+struct.pack('<I',floating)+b'\xC3')
    scales=[]
    parameters=[]
    if statuses is not None:
        # 只替换保护整数临时对象与其向量的分配和释放，原选槽、算术与字段写入均保留。
        for address,code in ((0x402320,'c20400'),(0x476490,'c20400'),(0xBD4970,'c20400'),(0xBD4FC0,'c3')):
            m.cpu.mem_write(address,bytes.fromhex(code))

    def boundary(cpu,address,size,user):
        """仅提供原资源查询及对象接口，浮点读回使用原写入的保护字段。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0xC5BA03:cpu.reg_write(UC_X86_REG_EAX,m.actor)
        elif address==0x5658E0:cpu.reg_write(UC_X86_REG_EAX,m.skill)
        elif address==0x562570:cpu.reg_write(UC_X86_REG_EAX,static[m.read_i(sp+4)])
        elif address in (0x562760,0x562690):cpu.reg_write(UC_X86_REG_EAX,values[m.read_i(sp+4)])
        elif address==0x438B60:
            index=m.read_i(cpu.reg_read(UC_X86_REG_ECX)+4);at=m.pool[0]+4*index
            value=m.read_i(at)^at^m.key;m.cpu.mem_write(floating,struct.pack('<I',value&0xFFFFFFFF))
        elif address==0x72DA60:cpu.reg_write(UC_X86_REG_EAX,m.read_i(sp+12))
        elif address==0xADDAC0:scales.append(struct.unpack('<f',cpu.mem_read(sp+4,4))[0])
        elif address==0x402320:parameters.append(m.read_i(m.read_i(sp+4)))

    m.cpu.hook_add(UC_HOOK_CODE,boundary)
    pvf=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf');rows=[]
    path=f'skill/mage/{name}.skl'
    static=static_columns(pvf,path)
    for rank in (1,10,20):
        values=level_columns(pvf,path,rank)
        for fraction in (0,1,499,500,999,1000):
            m.reset();scales.clear();m.write_i(obj,table);m.write_i(obj+0x53C,rank)
            m.write_i(obj+0xF4,m.actor+0x7100);m.write_i(obj+0xF8,m.actor+0x7104)
            m.write_i(m.actor+0x7100,m.actor+0x7200)
            m.protect(obj+0x5D8,0);m.protect(obj+0x5E8,0)
            if statuses is not None:
                parameters.clear()
                for i in range(3):
                    m.write_i(obj+0x620+i*4,18)
                    for offset in (0x62C,0x644,0x674):
                        m.protect(obj+offset+i*8,0)
            m.cpu.mem_write(data,struct.pack('<H',fraction))
            m.call(entry,[data,2],receiver=obj)
            if statuses is not None:
                active=[]
                for i in range(3):
                    slot=m.read_i(obj+0x620+i*4)
                    if slot!=18:
                        prob,level,duration=[m.call(0x402180,[],receiver=obj+offset+i*8) for offset in (0x62C,0x644,0x674)]
                        active.append([slot,struct.unpack('<f',struct.pack('<I',prob))[0],level,duration])
                statuses.append((rank,fraction,active,list(parameters)))
            bonus=m.call(0x402180,[],receiver=obj+0x5E8)
            fixed=m.call(0x402180,[],receiver=obj+0x5D8)&0xFFFFFFFF
            rows.append(dict(rank=rank,fraction=fraction,bonus=bonus,fixed=struct.unpack('<f',struct.pack('<I',fixed))[0],scales=list(scales)))
    return rows


if __name__=='__main__':
    import json
    print(json.dumps(fluorescent_parameters(),indent=2))


def element_masteries():
    """完整72DA60验证元素映射、两个学习门、原skill class零门及整数复合。"""
    m=OriginalSkills();active,passive=m.skill,m.skill+0x1000
    m.cpu.mem_write(m.code+0x1400,bytes.fromhex('c20400'));m.write_i(m.actor_table+0x670,m.code+0x1400)
    m.cpu.mem_write(m.code+0x1440,bytes.fromhex('c20400'));m.write_i(m.actor_table+0x6A0,m.code+0x1440)
    m.cpu.mem_write(0x562690,bytes.fromhex('c22000'))

    def boundary(cpu,address,size,user):
        """原虚接口仅返回受控技能和学习等级，所有分支与复合运算保留原函数。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.code+0x1400:cpu.reg_write(UC_X86_REG_EAX,learned if m.read_i(sp+4)==17 else rank)
        elif address==m.code+0x1440:cpu.reg_write(UC_X86_REG_EAX,active if m.read_i(sp+4)==17 else passive)
        elif address==0x562690:cpu.reg_write(UC_X86_REG_EAX,values[1])

    m.cpu.hook_add(UC_HOOK_CODE,boundary)
    pvf=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf');rows=[]
    for group,path in enumerate(('fire','water','dark','light')):
        for rank in (0,1,10):
            values=level_columns(pvf,f'skill/mage/{path}elementmastery.skl',max(1,rank))
            for learned in (0,10):
                for skill_class in (0,1,2,3,4):
                    for bonus in (-40,0,20,100):
                        m.reset();m.protect(active+0x70,skill_class)
                        result=m.call(0x72DA60,[group,17,bonus],receiver=m.actor)
                        rows.append(dict(group=group,rank=rank,learned=learned,skill_class=skill_class,bonus=bonus,result=result))
    return rows


def flame_parameters():
    """完整68EFD0来源安装保留u16窄化、范围缩放、百分比与浮空力写入。"""
    m=OriginalSkills();obj,table=m.actor+0x1000,m.actor_table+0x1000
    m.write_i(m.actor_table+0x670,m.code+0x1600);m.cpu.mem_write(m.code+0x1600,bytes.fromhex('c20400'))
    m.write_i(m.actor_table+0x6A0,m.code+0x1640);m.cpu.mem_write(m.code+0x1640,bytes.fromhex('c20400'))
    m.write_i(m.actor_table+0x1DC,m.code+0x1680);m.cpu.mem_write(m.code+0x1680,bytes.fromhex('33c0c3'))
    m.write_i(table+0x1A4,m.code+0x16C0);m.cpu.mem_write(m.code+0x16C0,bytes.fromhex('c20400'))
    for address,code in ((0x4AA360,'c20400'),(0xC5BA03,'c3'),(0x562760,'c21800'),
            (0x562690,'c22000'),(0xADDAC0,'c20400'),(0x72DA60,'c20c00')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    scales=[]

    def boundary(cpu,address,size,user):
        """外部只返回来源是否存在及原技能列；范围与两份ATK字段由原入口安装。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0xC5BA03:cpu.reg_write(UC_X86_REG_EAX,m.actor if present else 0)
        elif address==m.code+0x1600:cpu.reg_write(UC_X86_REG_EAX,rank)
        elif address==m.code+0x1640:cpu.reg_write(UC_X86_REG_EAX,m.skill)
        elif address in (0x562760,0x562690):cpu.reg_write(UC_X86_REG_EAX,values[m.read_i(sp+4)])
        elif address==0x72DA60:cpu.reg_write(UC_X86_REG_EAX,m.read_i(sp+12))
        elif address==0xADDAC0:scales.append(struct.unpack('<f',cpu.mem_read(sp+4,4))[0])

    m.cpu.hook_add(UC_HOOK_CODE,boundary)
    pvf=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf');rows=[]
    for rank in (0,1,10,20):
        values=level_columns(pvf,'skill/mage/flamestrike.skl',max(1,rank))
        for present in (False,True):
            m.reset();scales.clear();m.write_i(obj,table)
            m.write_i(obj+0xD8,m.actor+0x7200)
            m.write_i(obj+0xF4,m.actor+0x7100);m.write_i(obj+0xF8,m.actor+0x7110)
            for i in range(4):m.write_i(m.actor+0x7100+i*4,m.actor+0x7300+i*0x100)
            m.protect(obj+0x5E8,0);m.protect(obj+0x6D0,0)
            m.call(0x68EFD0,[m.actor],receiver=obj)
            rows.append(dict(rank=rank,present=present,range=struct.unpack('<H',m.cpu.mem_read(obj+0x87C,2))[0],
                bonus=m.call(0x402180,[],receiver=obj+0x5E8),lift=m.call(0x402180,[],receiver=obj+0x6D0),scales=list(scales)))
    return rows


def halloween_parameters():
    """完整694D70/694F70保留双副本攻击写入、蓄力插值及三份生成区域缩放。"""
    m=OriginalSkills();obj,table,data=m.actor+0x1000,m.actor_table+0x1000,m.actor+0x6000
    for offset,stub,code in ((0x198,0x1800,'c3'),(0x2B8,0x1800,'c3'),(0x1DC,0x1840,'33c0c3'),(0x1A4,0x1880,'c20400')):
        m.write_i(table+offset,m.code+stub);m.cpu.mem_write(m.code+stub,bytes.fromhex(code))
    for address,code in ((0x4A9D80,'c20800'),(0xC5BA03,'c3'),(0x5658E0,'c3'),(0x562760,'c21800'),
            (0x562690,'c22000'),(0xADDAC0,'c20400'),(0x72DA60,'c20c00')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    generator_table=m.actor_table+0x2000
    m.write_i(generator_table+0x24,m.code+0x18C0);m.cpu.mem_write(m.code+0x18C0,bytes.fromhex('8d8188000000c3'))
    scales=[]

    def boundary(cpu,address,size,user):
        """只替换技能查询和动画安装，生成区域由实际原循环读写。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0xC5BA03:cpu.reg_write(UC_X86_REG_EAX,m.actor)
        elif address==0x5658E0:cpu.reg_write(UC_X86_REG_EAX,m.skill)
        elif address in (0x562760,0x562690):cpu.reg_write(UC_X86_REG_EAX,values[m.read_i(sp+4)])
        elif address==0x72DA60:cpu.reg_write(UC_X86_REG_EAX,m.read_i(sp+12))
        elif address==0xADDAC0:scales.append(struct.unpack('<f',cpu.mem_read(sp+4,4))[0])

    m.cpu.hook_add(UC_HOOK_CODE,boundary)
    pvf=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf');rows=[]
    import re
    input_areas=[]
    for name in ('shootingstarexpsmoke','shootingstarexp','shootingstarexpetc'):
        text=pvf.read(f'passiveobject/common/particle/{name}.ptl').decode('cp949')
        input_areas.append([int(x) for x in re.search(r'\[create area size\]\s+(-?\d+)\s+(-?\d+)',text).groups()])
    for rank in (1,10,20):
        values=level_columns(pvf,'skill/mage/halloweenbuster.skl',rank)
        for fraction in (0,1,499,500,999,1000):
            for sub in (False,True):
                m.reset();scales.clear();m.write_i(obj,table);m.write_i(obj+0x53C,rank)
                m.write_i(obj+0xEC,m.actor+0x7400);m.write_i(obj+0xF4,m.actor+0x7100)
                m.write_i(m.actor+0x7100,m.actor+0x7200);m.write_i(m.actor+0x7104,m.actor+0x7300)
                m.protect(obj+0x5D8,0);m.protect(obj+0x5E8,13)
                if sub:
                    for i in range(3):
                        g=m.actor+0x4000+i*0x200;m.write_i(g,generator_table)
                        m.write_i(obj+0x880+i*4,g);m.write_i(g+0x98,input_areas[i][0]);m.write_i(g+0x9C,input_areas[i][1])
                m.cpu.mem_write(data,struct.pack('<H',fraction))
                m.call(0x694F70 if sub else 0x694D70,[data,2],receiver=obj)
                bonus=m.call(0x402180,[],receiver=obj+0x5E8)
                scale=struct.unpack('<f',m.cpu.mem_read(obj+(0x87C if sub else 0x880),4))[0]
                areas=[list(struct.unpack('<2i',m.cpu.mem_read(m.actor+0x4000+i*0x200+0x98,8))) for i in range(3)] if sub else []
                rows.append(dict(rank=rank,fraction=fraction,sub=sub,initial_bonus=13,bonus=bonus,scale=scale,scales=list(scales),areas=areas))
    return rows


def halloween_landing():
    """完整6951D0的落地分支捕获+2CC十三实参和原始WORD，销毁必须在创建之后。"""
    m=OriginalSkills();obj,table,data=m.actor+0x1000,m.actor_table+0x1000,m.actor+0x6000
    m.cpu.mem_write(0x4AAE90,bytes.fromhex('c3'));m.cpu.mem_write(0x548E20,bytes.fromhex('c20800'))
    m.cpu.mem_write(0x4A8E70,bytes.fromhex('b801000000c3'))
    for offset,stub,code in ((0xA0,0x1900,'33c0c3'),(0x2CC,0x1940,'c23400'),(0x170,0x1980,'c20400')):
        m.write_i(table+offset,m.code+stub);m.cpu.mem_write(m.code+stub,bytes.fromhex(code))
    calls=[]

    def boundary(cpu,address,size,user):
        """原外部绘制和场景只记调用，落地门、十三实参和一次性位由原函数执行。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.code+0x1940:
            args=[m.read_i(sp+4+i*4) for i in range(13)]
            calls.append(dict(kind='create',arguments=args,data=bytes(cpu.mem_read(args[10],args[9])).hex()))
        elif address==m.code+0x1980:calls.append(dict(kind='destroy',argument=m.read_i(sp+4)))
        elif address==0x548E20:calls.append(dict(kind='shake',arguments=[m.read_i(sp+4),m.read_i(sp+8)]))

    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for rank in (1,16,20):
        for fraction in (0,500,1000):
            m.reset();calls.clear();m.write_i(obj,table);m.write_i(obj+0x53C,rank)
            m.write_i(obj+0xD4,m.actor+0x4000);m.write_i(obj+0x81C,2);m.write_i(obj+0x820,data)
            m.cpu.mem_write(data,struct.pack('<H',fraction));m.call(0x6951D0,[],receiver=obj)
            first=list(calls);m.call(0x6951D0,[],receiver=obj)
            rows.append(dict(rank=rank,fraction=fraction,calls=first,repeated_calls=calls[len(first):],emitted=m.cpu.mem_read(obj+0x87C,1)[0]))
    return rows


def jol_parameters():
    """完整69B240捕获四份动画缩放、固定伤害整数归一化及发射/爆炸参数。"""
    m=OriginalSkills();obj,table,data=m.actor+0x1000,m.actor_table+0x1000,m.actor+0x6000
    for offset,stub,code in ((0x198,0x1A00,'c3'),(0x1DC,0x1A40,'33c0c3')):
        m.write_i(table+offset,m.code+stub);m.cpu.mem_write(m.code+stub,bytes.fromhex(code))
    for address,code in ((0x4A9D80,'c20800'),(0xC5BA03,'c3'),(0x5658E0,'c3'),(0x562760,'c21800'),
            (0x562690,'c22000'),(0xADDAC0,'c20400'),(0x72DA60,'c20c00')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    scales=[]

    def boundary(cpu,address,size,user):
        """外部仅提供当前角色和技能查询，不替换原插值、除法和状态写入。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0xC5BA03:cpu.reg_write(UC_X86_REG_EAX,m.actor)
        elif address==0x5658E0:cpu.reg_write(UC_X86_REG_EAX,m.skill)
        elif address in (0x562760,0x562690):cpu.reg_write(UC_X86_REG_EAX,values[m.read_i(sp+4)])
        elif address==0x72DA60:cpu.reg_write(UC_X86_REG_EAX,m.read_i(sp+12))
        elif address==0xADDAC0:scales.append(struct.unpack('<f',cpu.mem_read(sp+4,4))[0])

    m.cpu.hook_add(UC_HOOK_CODE,boundary)
    pvf=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf');rows=[]
    for rank in (1,10,20):
        values=level_columns(pvf,'skill/mage/launchjol.skl',rank)
        for fraction in (0,1,499,500,999,1000):
            for air in (0,45):
                m.reset();scales.clear();m.write_i(obj,table);m.write_i(obj+0x53C,rank)
                m.write_i(obj+0xEC,m.actor+0x7400);m.write_i(obj+0xF4,m.actor+0x7100)
                for i in range(3):m.write_i(m.actor+0x7100+i*4,m.actor+0x7200+i*0x100)
                payload=struct.pack('<3H',fraction,360,17)+(struct.pack('<I',air) if air else b'')
                m.cpu.mem_write(data,payload);m.call(0x69B240,[data,len(payload)],receiver=obj)
                fields=list(struct.unpack('<6i',m.cpu.mem_read(obj+0x87C,24)))
                rotation=struct.unpack('<f',m.cpu.mem_read(obj+0x890,4))[0]
                rows.append(dict(rank=rank,fraction=fraction,air=air,scales=list(scales),fields=fields,rotation=rotation,
                    speed=m.read_i(obj+0x898),aim=m.read_i(obj+0x89C)))
    return rows


def creation_limits():
    """原4FA3A0和4FA610完整限制门，允许分支仅在真正开始15报文时停止。"""
    m=OriginalSkills();table=m.actor_table;vector=m.actor+0x5000;values=m.actor+0x7000
    for slot,stub,code in ((0x174,0x1C00,'33c0c3'),(0x68,0x1C40,'b801000000c3'),(0x34,0x1C80,'c3'),(0x40,0x1CC0,'b802000000c3')):
        m.write_i(table+slot,m.code+stub);m.cpu.mem_write(m.code+stub,bytes.fromhex(code))
    m.cpu.mem_write(0xC5BA03,b'\xc3')
    dispatch,dispatch_table=m.actor+0x4000,m.actor_table+0x1000
    m.write_i(0x108C6E8,dispatch);m.write_i(dispatch,dispatch_table)
    m.write_i(dispatch_table+8,m.code+0x1D00);m.cpu.mem_write(m.code+0x1D00,b'\xc3')
    sent=[]

    def boundary(cpu,address,size,user):
        """仅动态类型和报文输出为边界，APC向量比较与FFFF返回执行原指令。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.code+0x1C80:cpu.reg_write(UC_X86_REG_EAX,int(apc))
        elif address==0xC5BA03:cpu.reg_write(UC_X86_REG_EAX,m.actor)
        elif address==m.code+0x1D00:
            sent.append([m.read_i(sp+4),m.read_i(sp+8)]);cpu.emu_stop()

    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for entry in (0x4FA3A0,0x4FA610):
        for apc in (False,True):
            for index in (23008,23013,23014,23017,48012):
                m.reset();sent.clear();m.write_i(dispatch,dispatch_table);m.write_i(m.actor+0x3114,vector)
                m.write_i(vector+0xBD8,values);m.write_i(vector+0xBDC,values+12)
                for i,n in enumerate((23013,23008,23017)):m.write_i(values+4*i,n)
                args=[m.actor,index,16]+[0]*(9 if entry==0x4FA3A0 else 7)
                result=m.call(entry,args)
                rows.append(dict(entry=f'{entry:X}',apc=apc,index=index,allowed=bool(sent),result=None if sent else result,packets=list(sent)))
    return rows


def warning_creator():
    """完整6CBD60以+528直接父为真正creator；公共工厂FFFF仍继续执行父warning销毁。"""
    m=OriginalSkills();obj,table,data=m.actor+0x1000,m.actor_table+0x1000,m.actor+0x6000
    m.cpu.mem_write(0x4AAE90,b'\xc3');m.cpu.mem_write(0x4A8E70,bytes.fromhex('b801000000c3'))
    m.write_i(table+0x100,m.code+0x1E00);m.cpu.mem_write(m.code+0x1E00,b'\xb8'+struct.pack('<I',m.actor+0x7000)+b'\xc3')
    m.write_i(table+0x170,m.code+0x1E40);m.cpu.mem_write(m.code+0x1E40,bytes.fromhex('c20400'))
    for address in (0x4FA3A0,0x4FA610):m.cpu.mem_write(address,bytes.fromhex('b8ffff0000c3'))
    calls=[]

    def boundary(cpu,address,size,user):
        """明确以失败工厂返回验证后续销毁；父引用、坐标和原附加区由原入口选择。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address in (0x4FA3A0,0x4FA610):
            args=[m.read_i(sp+4+i*4) for i in range(12 if address==0x4FA3A0 else 10)]
            calls.append(dict(kind='stationary' if address==0x4FA3A0 else 'moving',arguments=args))
        elif address==m.code+0x1E40:calls.append(dict(kind='destroy',argument=m.read_i(sp+4)))

    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for parent in (False,True):
        for moving in (False,True):
            m.reset();calls.clear();m.write_i(obj,table);m.write_i(obj+0x528,m.actor if parent else 0)
            m.cpu.mem_write(m.actor+0x7000+0x168,b'\x20')
            m.cpu.mem_write(obj+0x87C,struct.pack('<Hi3hBB',23013,16,321,230,600,int(moving),1))
            m.write_i(obj+0x81C,2);m.write_i(obj+0x820,data);m.cpu.mem_write(data,struct.pack('<H',500))
            m.call(0x6CBD60,[],receiver=obj)
            rows.append(dict(parent=parent,moving=moving,expected_creator=m.actor if parent else obj,calls=list(calls)))
    return rows


def enhanced_parameters():
    """完整68DC20消费真实39/52字节，保留三种整数宽度及原第一空异常槽选择。"""
    import json
    m=OriginalSkills();obj,table,data=m.actor+0x1000,m.actor_table+0x1000,m.actor+0x6000
    m.write_i(table+0x1A4,m.code+0x2000);m.cpu.mem_write(m.code+0x2000,bytes.fromhex('c20400'))
    for address,code in ((0x4A9D80,'c20800'),(0x402320,'89c8c20400'),(0x473940,'c20c00'),(0xBD4970,'c3'),(0xBD4FC0,'c3')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    parameters=[]

    def boundary(cpu,address,size,user):
        """异常参数容器管理作为边界；解码、状态槽选择和攻击双副本写入仍由原入口执行。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x402320:
            m.protect(cpu.reg_read(UC_X86_REG_ECX),m.read_i(m.read_i(sp+4)))
        elif address==0x473940:
            wrapper=m.read_i(sp+12);index=m.read_i(wrapper+4);at=m.pool[0]+index*4
            parameters.append(m.read_i(at)^at^m.key)

    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    evidence=json.loads((Path(__file__).resolve().parents[1]/'docs/pvf-script/evidence/noirpera-mage-native.json').read_text())
    for source in evidence['enhanced_producer']:
        payload=bytes.fromhex(source['output']['data'])
        m.reset();parameters.clear();m.write_i(obj,table)
        for offset in (0x898,0x8A0,0x8D8):m.protect(obj+offset,0)
        for i in range(3):
            m.write_i(obj+0x620+i*4,18)
            for offset in (0x62C,0x644,0x674):m.protect(obj+offset+i*8,0)
        m.cpu.mem_write(data,payload)
        m.call(0x68DC20,[data,len(payload)],receiver=obj)
        primary=[m.call(0x402180,[],receiver=obj+offset) for offset in (0x898,0x8A0,0x8D8)]
        status=[]
        for i in range(3):
            probability=m.call(0x402180,[],receiver=obj+0x62C+i*8)&0xFFFFFFFF
            status.append(dict(kind=m.read_i(obj+0x620+i*4),probability=struct.unpack('<f',struct.pack('<I',probability))[0],
                level=m.call(0x402180,[],receiver=obj+0x644+i*8),duration=m.call(0x402180,[],receiver=obj+0x674+i*8)))
        rows.append(dict(level=source['level'],friendly=source['friendly'],grade=source['grade'],data=payload.hex(),
            primary=primary,limits=list(struct.unpack('<6i',m.cpu.mem_read(obj+0x8E0,24))),
            percentages=list(struct.unpack('<10i',m.cpu.mem_read(obj+0x8A8,40))),status=status,parameters=list(parameters)))
    return rows


def enhanced_flight_state():
    """完整68D100状态三保留跳数自增、距离时长和百分比/固定值的整数结算。"""
    m=OriginalSkills();obj,table,vec=m.actor+0x1000,m.actor_table+0x1000,m.actor+0x6000
    for slot,stub,code in ((0x108,0x2400,'c20400'),(0xFC,0x2440,'c20400'),(0x104,0x2480,'c22800'),
            (0x94,0x24C0,'c20400'),(0x1A4,0x2500,'c20400'),(0x118,0x2540,'c21000')):
        m.write_i(table+slot,m.code+stub);m.cpu.mem_write(m.code+stub,bytes.fromhex(code))
    for address,code in ((0x4AA9E0,'c21000'),(0x68C9F0,'c3'),(0x9292F0,'b8b80b0000c3'),
            (0xAD9BC0,'c20400'),(0xADABE0,'c3')):m.cpu.mem_write(address,bytes.fromhex(code))
    trail,trail_table=m.actor+0x4000,m.actor_table+0x2000
    m.write_i(trail_table+0xC,m.code+0x2580);m.cpu.mem_write(m.code+0x2580,bytes.fromhex('c21000'))
    origins=[300,230,60]

    def boundary(cpu,address,size,user):
        """对象坐标和动画接口只提供存储，原数值运算及受检计数器自增不替换。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.code+0x24C0:cpu.reg_write(UC_X86_REG_EAX,origins[m.read_i(sp+4)])

    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for destination in ([656,230,60],[300,231,100],[100,200,0],[300,230,60]):
        for count in (0,1,9):
            for percent,fixed in ((200,636),(351,1959)):
                m.reset();m.write_i(obj,table);m.write_i(obj+0x7F4,2)
                m.write_i(obj+0x88C,m.actor+0x5000);m.write_i(obj+0xD8,m.actor+0x5500)
                m.write_i(obj+0x940,trail);m.write_i(trail,trail_table)
                m.protect(obj+0x898,percent);m.protect(obj+0x8A0,fixed);m.protect(obj+0x8D0,count);m.protect(obj+0x8D8,10)
                m.protect(obj+0x244,0);m.protect(obj+0x234,0)
                for i,n in enumerate((100,50,45,40,35,30,25,20,15,10)):m.write_i(obj+0x8A8+4*i,n)
                m.write_vector(vec,destination,4,lambda at,n:m.write_i(at,n))
                m.call(0x68D100,[3,vec,0,0],receiver=obj)
                bits=m.call(0x402180,[],receiver=obj+0x234)&0xFFFFFFFF
                rows.append(dict(destination=list(destination),previous_count=count,percent=percent,fixed=fixed,
                    count=m.call(0x402180,[],receiver=obj+0x8D0),maximum=m.call(0x402180,[],receiver=obj+0x8D8),
                    bonus=m.call(0x402180,[],receiver=obj+0x244),damage_bits=bits,damage=struct.unpack('<f',struct.pack('<I',bits))[0],
                    duration=m.read_i(obj+0x934),origin=list(struct.unpack('<3i',m.cpu.mem_read(obj+0x910,12))),
                    destination_output=list(struct.unpack('<3i',m.cpu.mem_read(obj+0x91C,12)))))
    return rows


def enhanced_tail_samples():
    """87EDC0直接消费真实28字节动画记录和16字节轨迹记录，输出尾层坐标、旋转及有效位。"""
    from reference_game_windows_exe import OriginalGameWindows
    m=OriginalGameWindows();obj=m.manager;records=0x2020000;map_at=0x2030000;points_at=0x2040000
    m.write(0x108D90C,1);m.write(0x108D904,0x3F000000)
    m.cpu.mem_write(0x438B60,bytes.fromhex('d901c3'))
    rows=[]
    for points in ([ [100-i*10,230,60] for i in range(14)],[[100-i*10,230+i*4,60+i*2] for i in range(14)],
        [[100-i*5,230+(i%3)*7,60+i*3] for i in range(14)]):
        for size in (10,20,30):
            m.cpu.mem_write(obj,bytes(0x80));m.write(obj+4,1);m.cpu.mem_write(obj+8,b'\x01\x00');m.write(obj+0xC,30)
            m.write(obj+0x14,records,records+size*28,records+size*28);m.write(obj+0x24,8);m.write(obj+0x28,map_at,len(points),0)
            m.write(map_at,points_at)
            for i in range(size):m.cpu.mem_write(records+i*28,struct.pack('<6iB3x',1,9,0,0,0,0,0))
            for i,p in enumerate(points):m.cpu.mem_write(points_at+i*16,struct.pack('<4i',*p,1000-i*10))
            m.call(0x87EDC0,obj,*points[0],1000)
            outputs=[]
            for i in range(size):
                raw=bytes(m.cpu.mem_read(records+i*28,28));outputs.append(dict(position=list(struct.unpack_from('<3i',raw,8)),rotation=struct.unpack_from('<f',raw,20)[0],active=bool(raw[24])))
            rows.append(dict(points=points,size=size,records=outputs))
    return rows


def enhanced_head_directions():
    """完整68C9F0在五个原常量方向中选帧并捕获主体与两附层的实际残余旋转。"""
    m=OriginalSkills();obj,table=m.actor+0x1000,m.actor_table+0x1000
    for slot,stub,code in ((0xC8,0x2800,'c20400'),(0x80,0x2840,'c20400'),(0xFC,0x2880,'c20400'),
            (0x104,0x28C0,'c22800'),(0x108,0x2900,'c20400')):
        m.write_i(table+slot,m.code+stub);m.cpu.mem_write(m.code+stub,bytes.fromhex(code))
    m.cpu.mem_write(0xAD9BC0,bytes.fromhex('c20400'));m.cpu.mem_write(0xAD8F40,bytes.fromhex('c20400'))
    angles=[];faces=[];installed=[]

    def boundary(cpu,address,size,user):
        """动画接口按槽返回稳定实例，选择、残余角和左右门全部执行原指令。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.code+0x2800:faces.append(m.read_i(sp+4))
        elif address==m.code+0x2840:
            index=m.read_i(sp+4);cpu.reg_write(UC_X86_REG_EAX,m.actor+0x4000+index*0x100)
        elif address==m.code+0x2880:installed.append(m.read_i(sp+4))
        elif address==0xAD8F40:angles.append(struct.unpack('<f',cpu.mem_read(sp+4,4))[0])

    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for dx in (-100,0,100):
        for dy in (-200,-50,0,50,200):
            for dz in (-200,-50,0,50,200):
                m.reset();angles.clear();faces.clear();installed.clear();m.write_i(obj,table)
                m.write_i(obj+0x93C,0xFFFFFFFF)
                for i,p in enumerate((300,230,60)):m.write_i(obj+0x910+4*i,p)
                goal=[300+dx,230+dy,60+dz]
                for i,p in enumerate(goal):m.write_i(obj+0x928+4*i,p)
                m.call(0x68C9F0,[],receiver=obj)
                rows.append(dict(delta=[dx,dy,dz],heading=m.read_i(obj+0x93C),right=bool(faces[0]),angles=list(angles),body_slot=(installed[0]-m.actor-0x4000)//0x100))
    return rows


def enhanced_first_targets():
    """完整68CEC0保留Win32矩形边界、原平面距离及同分首个，目标资格为独立虚接口输入。"""
    m=OriginalSkills();obj,table=m.actor+0x1000,m.actor_table+0x1000;world=m.actor+0x4000;vector=m.actor+0x5000
    source_position=[300,230,60]
    for slot,code in ((0x98,'8b8100040000c3'),(0x9C,'8b8104040000c3'),(0xA0,'8b8108040000c3'),
            (0xCC,'8b810c040000c3'),(0x308,'8b8110040000c20400'),(0x2C,'8b8114040000c20400'),(0x400,'8b8118040000c3')):
        at=m.code+0x3000+slot*8;m.write_i(table+slot,at);m.cpu.mem_write(at,bytes.fromhex(code))
    m.write_i(table+8,0x408580);m.cpu.mem_write(0x4FB700,bytes.fromhex('c20400'))

    def boundary(cpu,address,size,user):
        """敌我关系独立由原4FB700公共证据验证，本处只输入真假，不替换距离和矩形筛选。"""
        if address==0x4FB700:
            sp=cpu.reg_read(UC_X86_REG_ESP);target=m.read_i(sp+4);cpu.reg_write(UC_X86_REG_EAX,m.read_i(target+0x41C))

    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    cases=[[[350,230,0,1,1,1,0],[350,230,0,1,1,1,0]],
        [[350,330,0,1,1,1,0],[350,329,0,1,1,1,0]],
        [[350,130,0,1,1,1,0],[350,129,0,1,1,1,0]],
        [[656,230,0,1,1,1,0],[655,230,0,1,1,1,0]],
        [[256,230,300,1,1,1,0],[257,230,301,1,1,1,0]],
        [[350,230,0,0,1,1,0],[351,230,0,1,1,1,0]],
        [[350,230,0,1,0,1,0],[351,230,0,1,1,1,0]],
        [[350,230,0,1,1,0,0],[351,230,0,1,1,1,0]],
        [[350,230,0,1,1,1,1],[351,230,0,1,1,1,0]],
        [[400,250,0,1,1,1,0],[440,230,0,1,1,1,0]]]
    for right in (False,True):
        for targets in cases:
            m.reset();m.write_i(obj,table);m.write_i(obj+0xD4,world)
            for i,p in enumerate(source_position):m.write_i(obj+0x400+4*i,p)
            m.write_i(obj+0x40C,int(right))
            for i,p in enumerate((100,-44,356,320,300,100)):m.write_i(obj+0x8E0+i*4,p)
            m.write_i(world+0x90,vector);m.write_i(world+0x94,vector+len(targets)*4)
            for i,t in enumerate(targets):
                at=m.actor+0x6000+i*0x800;m.write_i(at,table);m.write_i(vector+i*4,at)
                for k,p in enumerate(t[:3]):m.write_i(at+0x400+k*4,p)
                for off,value in ((0x410,t[4]),(0x414,t[5]),(0x418,t[6]),(0x41C,t[3])):m.write_i(at+off,value)
            selected=m.call(0x68CEC0,[],receiver=obj)
            rows.append(dict(right=right,targets=targets,selected=None if selected==0 else (selected-m.actor-0x6000)//0x800))
    return rows


def enhanced_depths():
    """完整68CC40比较状态三起点和当前目标Y；非飞行态仍执行+9C与原CC偏移相加。"""
    m=OriginalSkills();obj,table=m.actor+0x1000,m.actor_table+0x1000
    m.write_i(table+0x9C,m.code+0x3900);m.cpu.mem_write(m.code+0x3900,bytes.fromhex('8b8100040000c3'))
    rows=[]
    for phase in (0,2,3):
        for origin,goal in ((130,230),(230,130),(230,230),(-50,-100)):
            m.reset();m.write_i(obj,table);m.write_i(obj+0x7F4,phase);m.write_i(obj+0x914,origin);m.write_i(obj+0x92C,goal)
            m.write_i(obj+0x400,321);m.write_i(obj+0xCC,7)
            value=m.call(0x68CC40,[],receiver=obj)
            if value>=0x80000000:value-=0x100000000
            rows.append(dict(phase=phase,origin=origin,goal=goal,value=value))
    return rows


def enhanced_tracking_updates():
    """完整68E780在未到达时保留原平面追踪半径、高度判断及三轴插值，仅隔离基类更新和动画接口。"""
    m=OriginalSkills();obj,table,target=m.actor+0x1000,m.actor_table+0x1000,m.actor+0x6000
    for slot,stub,code in ((0x98,0x3A00,'8b8100040000c3'),(0x9C,0x3A40,'8b8104040000c3'),
            (0xA0,0x3A80,'8b8108040000c3'),(0xF0,0x3AC0,'8b810c040000c3'),(0x88,0x3B00,'c20800')):
        m.write_i(table+slot,m.code+stub);m.cpu.mem_write(m.code+stub,bytes.fromhex(code))
    for address,code in ((0x4AAE90,'c3'),(0x68C9F0,'c3'),(0xBC3B90,'c3')):m.cpu.mem_write(address,bytes.fromhex(code))
    positions=[]

    def boundary(cpu,address,size,user):
        """时间和对象接口提供固定上下文，距离比较和BC7400/C5C294由原函数执行。"""
        if address==0xBC3B90:cpu.reg_write(UC_X86_REG_EAX,50)
        elif address==m.code+0x3B00:
            sp=cpu.reg_read(UC_X86_REG_ESP);positions.append((m.read_i(sp+4),m.read_i(sp+8)))

    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for position in ([500,230,0],[520,230,0],[500,250,0],[600,230,0],[601,230,0],[500,230,300],[500,230,301],[500,230,-5]):
        m.reset();positions.clear();m.write_i(obj,table);m.write_i(target,table)
        m.write_i(obj+0x7F4,3);m.write_i(obj+0x880,0);m.write_i(obj+0x90C,target);m.write_i(obj+0x934,100);m.write_i(obj+0x938,0)
        for base,point in ((0x910,[300,230,60]),(0x91C,[500,231,40]),(0x928,[500,231,40])):
            for i,value in enumerate(point):m.write_i(obj+base+4*i,value)
        for i,value in enumerate(position):m.write_i(target+0x400+4*i,value)
        m.write_i(target+0x40C,80);m.write_i(obj+0x8F4,100);m.write_i(obj+0x8F0,300)
        m.write_i(0x10DD41C,1);m.write_i(0x10DD418,120)
        m.call(0x68E780,[],receiver=obj)
        rows.append(dict(target=position,retained=m.read_i(obj+0x90C)!=0,
            goal=list(struct.unpack('<3i',m.cpu.mem_read(obj+0x928,12))),position=[v for _,v in positions]))
    return rows
