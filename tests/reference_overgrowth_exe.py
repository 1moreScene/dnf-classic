"""执行固定版本 CNOvergrowth 的派生帧门和植物对象回调，不替换原比较或参数组装。"""
from reference_game_windows_exe import OriginalGameWindows
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_EAX
import struct


def raw_seed():
    """按原 103 字节布局提供已声明的 Seed.ptl，原函数仍自行复制和随机修改局部副本。"""
    raw=bytearray(103)
    struct.pack_into('<3H',raw,12,1,1,1)
    struct.pack_into('<6i',raw,18,40,60,30,50,100,130)
    struct.pack_into('<i',raw,72,150)
    struct.pack_into('<i',raw,89,999999)
    struct.pack_into('<H2i',raw,93,2,100,100)
    return bytes(raw)


def frames():
    """保留 8725E0 的原帧门、两个席位、PTL 副本和消耗标志，外部创建只记录完整实参。"""
    m=OriginalGameWindows()
    table,obj,ani,data,target,seed,controls,bug=(m.manager+n for n in (0,0x1000,0x5000,0x6000,0x7000,0x8000,0x9000,0xA000))
    m.write(obj,table);m.write(target,table);m.write(obj+0xD8,ani)
    m.write(obj+0x208,data);m.write(obj+0x20C,data+32)
    m.write(data,15000,20,80,60,40,20,10,700)
    m.write(obj+0x500,321,230,0,1);m.write(target+0x500,425,275,80,1)
    m.cpu.mem_write(seed,raw_seed())
    bug_motion=bytearray(103)
    struct.pack_into('<H2i',bug_motion,12,1,0,0)
    struct.pack_into('<2i',bug_motion,18,250,250)
    struct.pack_into('<i',bug_motion,89,1800)
    struct.pack_into('<H2i',bug_motion,93,3,100,100)
    m.cpu.mem_write(bug,bytes(bug_motion))
    m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'))
    for entry in (0x50D200,0x870A00):m.cpu.mem_write(entry,b'\xc3')
    m.cpu.mem_write(0x4A8E70,b'\xa1'+controls.to_bytes(4,'little')+b'\xc3')
    m.cpu.mem_write(0x8708D0,b'\xa1'+(controls+4).to_bytes(4,'little')+b'\xc3')
    m.cpu.mem_write(0x8707D0,b'\xa1'+(obj+0x2430).to_bytes(4,'little')+b'\xc3')
    m.cpu.mem_write(0x8722A0,bytes.fromhex('c21c00'))
    m.cpu.mem_write(0x4FA3A0,b'\xc3')
    m.cpu.mem_write(0x92B830,b'\xa1'+(controls+8).to_bytes(4,'little')+b'\xc3')
    for slot,stub,code in (
        (0x98,0x100,'8b8100050000c3'),(0x9C,0x200,'8b8104050000c3'),
        (0xA0,0x300,'8b8108050000c3'),(0xCC,0x400,'8b810c050000c3'),
        (0x2CC,0x500,'c23400'),(0x118,0x600,'c21000'),
        (0x2D4,0x700,'a1'+(controls+12).to_bytes(4,'little').hex()+'c20400'),
        (0xBC,0x800,'c21c00'),
    ):
        m.write(table+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.write(table+0x1D8,0x43E640)
    outputs=[];random=[]

    def record(cpu,address,size,user):
        """抽样仍按原四次调用顺序；记录 ANI 特效、静止/运动创建和原音频标签。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x92B830:
            n=len(random)*37+17;random.append(n);m.write(controls+8,n)
        elif address==m.stop+0x700:
            m.write(controls+12,bug if m.read(sp+4)==0xE7DD3C else seed)
        elif address==m.stop+0x800:
            # +BC 的输出由固定场景落点输入提供；该公共搜索另有独立证据。
            m.write(m.read(sp+4),321);m.write(m.read(sp+8),230)
        elif address in (0x8722A0,0x4FA3A0,m.stop+0x500,m.stop+0x600):
            if address==m.stop+0x600:
                p=m.read(sp+4);value=bytes(cpu.mem_read(p,180)).decode('utf-16le').split('\0')[0]
                outputs.append(dict(kind='sound',value=value));return
            n=7 if address==0x8722A0 else 12 if address==0x4FA3A0 else 13
            args=[m.read(sp+4+4*i) for i in range(n)]
            event=dict(kind='effect' if n==7 else 'stationary' if n==12 else 'moving',args=args)
            if n==13 and args[2]:event['motion']=bytes(cpu.mem_read(args[2],103)).hex()
            outputs.append(event)

    m.cpu.hook_add(UC_HOOK_CODE,record)
    rows=[]
    for slot in range(6):
        m.write(obj+0x1E20,8);m.write(obj+0x20DC,slot)
        for control in (False,True):
            m.write(controls,int(control))
            for right in (False,True):
                m.write(obj+0x50C,int(right))
                for count in (0,18,20,21):
                    m.write(controls+4,count)
                    for has_target in (False,True):
                        m.write(obj+0x2430,target if has_target else 0)
                        for frame in (-1,0,1,2,5,6,10):
                            m.write(ani+0xF8,frame);m.write(obj+0x3008,1);m.write(obj+0x3020,1)
                            outputs.clear();random.clear();m.call(0x8725E0,obj)
                            first=list(outputs);first_random=list(random);m.call(0x8725E0,obj)
                            assert outputs==first and random==first_random
                            # 接口指针不是可移植参数，其余字段原样保留。
                            for e in first:
                                if e['kind']=='stationary':e['args'][0]=0
                                if e['kind']=='moving':e['args'][2]=0
                            rows.append(dict(slot=slot,controls=control,right=right,count=count,target=has_target,
                                             frame=frame,outputs=first,random=first_random))
    assert any(e['kind']=='moving' for row in rows for e in row['outputs'])
    assert any(e['kind']=='stationary' for row in rows for e in row['outputs'])
    return rows


def gates():
    """执行原 870A00 和 8725E0 的严格 HP 门；保留 fild/fmul/向零截断及四条一次性阈值。"""
    m=OriginalGameWindows()
    table,obj,kinds,manager,pool_a,pool_b=(m.manager+n for n in (0,0x1000,0x6000,0x7000,0x8000,0x9000))
    m.write(obj,table);m.write(obj+0x2610,kinds)
    m.write(0x1298BC8,manager);m.write(0x1298BCC,0x13579246);m.write(manager+0x44,pool_a,pool_b)
    m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0x50D200,b'\xc3')
    m.cpu.mem_write(m.stop+0x100,bytes.fromhex('8b8100050000c3'))
    m.cpu.mem_write(m.stop+0x200,bytes.fromhex('8b8104050000c3'))
    m.write(table+0x240,m.stop+0x100);m.write(table+0x244,m.stop+0x200)
    for i in range(6):m.write(kinds+i*0x60+4,i)
    rows=[]
    for maximum in (1000,100000001):
        for hp in (maximum,maximum*80//100,maximum*80//100-1,maximum*60//100-1,
                   maximum//2,maximum//2-1,maximum*40//100-1,maximum*20//100-1):
            m.write(obj+0x500,hp,maximum)
            for seed in (False,True):
                for half in (False,True):
                    for thresholds in ((80,60,40,20),(-1,60,40,20),(-1,-1,-1,-1)):
                        m.write(obj+0x3010,*thresholds);m.write(obj+0x3020,int(half))
                        m.write(kinds+0xC0,int(seed));m.write(obj+0x1E20,0)
                        for i in (2,3):
                            for pool in (pool_a,pool_b):
                                at=pool+4*i;m.write(at,at^0x13579246^int(seed if i==2 else half))
                        m.call(0x8725E0,obj)
                        flags=[bool(m.read(pool_a+4*i)^(pool_a+4*i)^0x13579246) for i in (2,3)]
                        remaining=[struct.unpack('<i',m.cpu.mem_read(obj+0x3010+i*4,4))[0] for i in range(4)]
                        rows.append(dict(maximum=maximum,hp=hp,seed=seed,half=half,thresholds=thresholds,
                                         ready=flags,remaining=remaining,half_consumed=bool(m.read(obj+0x3020)&255)))
    return rows


def temporary_data():
    """执行原 6BE920：身份、六个浮点值各向零截断并写短整数，尾部标志后保留原第十八字节。"""
    m=OriginalGameWindows()
    table,target,box,length=(m.manager+n for n in (0,0x1000,0x2000,0x3000))
    m.write(target,table)
    m.cpu.mem_write(m.stop+0x100,bytes.fromhex('8b8100050000c3'))
    m.cpu.mem_write(m.stop+0x200,bytes.fromhex('8b8104050000c3'))
    m.write(table+0x40,m.stop+0x100);m.write(table+0x44,m.stop+0x200)
    m.cpu.mem_write(0x438B60,bytes.fromhex('d901c3'))
    rows=[]
    for identity in ([0x111,11],[0x211,7]):
        m.write(target+0x500,*identity)
        for values in ([321,230,77,0,0,0],[1.9,-2.9,3.9,4.9,5.1,6.8],[-32769,32768,0,12,20,40]):
            for flag in (0,1):
                m.cpu.mem_write(box,b''.join(struct.pack('<fI',v,0) for v in values))
                at=m.call(0x6BE920,0,length,target,box,flag)
                raw=bytes(m.cpu.mem_read(at,m.read(length)))
                rows.append(dict(identity=identity,values=values,flag=flag,bytes=raw.hex()))
    return rows


def mistylime_damage():
    """执行 872ED0 和原 STL 迭代器，覆盖有序多属性、x87 半伤、控制端治疗门。"""
    from itertools import combinations
    m=OriginalGameWindows()
    table,obj,source,attack,head,controls=(m.manager+n for n in (0,0x1000,0x5000,0x6000,0x7000,0x8000))
    m.write(obj,table);m.write(source,table);m.write(attack+0x40,head)
    m.cpu.mem_write(0x5074E0,b'\xa1'+(controls+4).to_bytes(4,'little')+bytes.fromhex('c21800'))
    m.cpu.mem_write(0x4A8E70,b'\xa1'+controls.to_bytes(4,'little')+b'\xc3')
    for slot,stub,code in ((0x1A8,0x100,'b8'+attack.to_bytes(4,'little').hex()+'c3'),
                           (0x240,0x200,'b82c010000c3'),(0x40C,0x300,'c20c00')):
        m.write(table+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    changes=[]

    def record(cpu,address,size,user):
        """只记录 HP 边界，不替换原属性循环、比较、浮点乘法与返回值。"""
        if address==m.stop+0x300:
            sp=cpu.reg_read(UC_X86_REG_ESP)
            changes.append([m.read(sp+4+4*i) for i in range(3)])

    m.cpu.hook_add(UC_HOOK_CODE,record)
    rows=[]
    for length in range(6):
        for elements in combinations(range(5),length):
            nodes=[head+0x100*(i+1) for i in range(length)]
            m.write(head,nodes[0] if nodes else head,nodes[0] if nodes else head,nodes[-1] if nodes else head,0)
            m.cpu.mem_write(head+0x10,b'\x00\x01')
            for i,node in enumerate(nodes):
                m.write(node,head,nodes[i-1] if i else head,nodes[i+1] if i+1<length else head,elements[i])
                m.cpu.mem_write(node+0x10,b'\x00\x00')
            for damage in (0,1,3,101,100000001):
                m.write(controls+4,damage)
                for control in (False,True):
                    m.write(controls,int(control));changes.clear()
                    result=m.call(0x872ED0,obj,0,0,0,source,0,0)
                    rows.append(dict(elements=elements,damage=damage,controls=control,result=result,hp=list(changes)))
    return rows


def flower_transform():
    """执行 7D3E10、原 BC3Bxx 活动时钟与 7D40B0，记录到期后完整十六参数与注销顺序。"""
    m=OriginalGameWindows()
    table,obj,controls,manager,pool_a,pool_b,clock=(m.manager+n for n in (0,0x1000,0x6000,0x7000,0x8000,0x9000,0xA000))
    secret=0x13579246
    m.write(0x1298BC8,manager);m.write(0x1298BCC,secret);m.write(manager+0x44,pool_a,pool_b)
    m.write(obj,table)
    protected={}

    def protect(address,value):
        """双副本保护值只提供原对象输入，读取、写入和暂停均执行固定 EXE 原代码。"""
        index=protected.setdefault(address,len(protected))
        m.write(address,(address+index)^secret,index)
        for pool in (pool_a,pool_b):m.write(pool+index*4,(pool+index*4)^secret^value)

    protect(obj+0x1E20,0)
    for at,value in ((8,0),(0x10,1),(0x18,0),(0x20,0),(0x28,0)):protect(obj+0x3014+at,value)
    protect(obj+0x2604,0)
    m.cpu.mem_write(0xBD05E0,b'\xa1'+clock.to_bytes(4,'little')+b'\xc3')
    m.cpu.mem_write(0x50D200,b'\xc3')
    m.cpu.mem_write(0x4A8E70,b'\xa1'+controls.to_bytes(4,'little')+b'\xc3')
    for slot,stub,code in ((0x98,0x100,'b841010000c3'),(0x9C,0x200,'b8e6000000c3'),
                           (0xCC,0x300,'b801000000c3'),(0x1DC,0x400,'b828000000c3'),
                           (0x1D0,0x500,'b864000000c3'),(0x2DC,0x600,'c24000'),(0x67C,0x700,'c3')):
        m.write(table+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    outputs=[]

    def record(cpu,address,size,user):
        """外部工厂和频道移除只记录边界，保留实际到期比较、标志消费及先创建后移除顺序。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x600:outputs.append(dict(kind='summon',args=[m.read(sp+4+4*i) for i in range(16)]))
        elif address==m.stop+0x700:outputs.append(dict(kind='remove'))

    m.cpu.hook_add(UC_HOOK_CODE,record)
    rows=[]
    timer=obj+0x3014
    for argument in (0,60000,0xFFFFFFFF):
        for control in (False,True):
            m.cpu.mem_write(obj+0x3012,b'\x00');m.write(clock,1000);m.write(controls,int(control));m.call(0x7D3E10,obj,argument)
            for now in (1000,60999,61000,61001):
                m.write(clock,now);outputs.clear();m.call(0x7D40B0,obj)
                rows.append(dict(argument=argument,controls=control,now=now,outputs=list(outputs),armed=bool(m.cpu.mem_read(obj+0x3012,1)[0])))
    assert any(e['kind']=='summon' for row in rows for e in row['outputs'])
    return rows


def succubus_birth():
    """执行父构造 7BF970 调用的 872C30，只记录原虚函数 +118 的声音常量。"""
    m=OriginalGameWindows();table,obj=m.manager,m.manager+0x1000
    m.write(obj,table);m.write(table+0x118,m.stop+0x100)
    m.cpu.mem_write(m.stop+0x100,bytes.fromhex('c21000'));sounds=[]

    def record(cpu,address,size,user):
        """读取原宽字符内容，避免依据素材名猜测出生音效。"""
        pointer=m.read(cpu.reg_read(UC_X86_REG_ESP)+4)
        sounds.append(bytes(cpu.mem_read(pointer,160)).decode('utf-16le').split('\0')[0])

    m.cpu.hook_add(UC_HOOK_CODE,record,begin=m.stop+0x100,end=m.stop+0x100)
    m.call(0x872C30,obj)
    return sounds


def succubus_ai_modes():
    """执行完整 50B180→872C50，+618 只记录原转移，保留父类和派生类的连续模式变化。"""
    m=OriginalGameWindows();table,obj,world,writer=(m.manager+n for n in (0,0x1000,0x5000,0x6000))
    m.write(obj,table);m.write(0x108C6E8,writer);m.write(writer,table)
    m.write(world+0x98,1280,600)
    m.cpu.mem_write(0x4A8E70,bytes.fromhex('b801000000c3'))
    m.cpu.mem_write(0x92B830,bytes.fromhex('33c0c3'))
    for slot,stub,code in ((0x618,0x100,'8b4424048981dc220000c20400'),
                           (0x23C,0x200,'33c0c3'),(0x8C,0x300,'b8'+world.to_bytes(4,'little').hex()+'c3'),
                           (0x98,0x400,'b841010000c3'),(0x9C,0x500,'b8e6000000c3'),(0x44,0x600,'b80b000000c3')):
        m.write(table+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.write(table+0x6DC,0x500D20);changed=[]

    def record(cpu,address,size,user):
        """保留原500D20的普通/领主分派，不在Python替换原两条设置动作。"""
        changed.append(m.read(cpu.reg_read(UC_X86_REG_ESP)+4))

    m.cpu.hook_add(UC_HOOK_CODE,record,begin=m.stop+0x100,end=m.stop+0x100)
    rows=[]
    for mode in (0,4,5,13,14,15,27,28):
        for has_target in (False,True):
            for role in (0,3,8):
                for pattern in (0,1,2):
                    m.write(obj+0x22DC,mode);m.write(obj+0x2430,world if has_target else 0)
                    m.write(obj+0x2268,role);m.write(obj+0x25C4,pattern);changed.clear()
                    m.call(0x872C50,obj)
                    rows.append(dict(mode=mode,target=has_target,role=role,pattern=pattern,result=m.read(obj+0x22DC),changes=list(changed)))
    return rows


def ai_mode_cadence():
    """执行原 501820 的完整时间门与动作禁派，记录 +60C 和仍会刷新的 +2668。"""
    m=OriginalGameWindows();table,obj,clock=(m.manager+n for n in (0,0x1000,0x6000))
    m.write(obj,table);m.write(obj+0x2430,obj)
    m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0xBC3B90,b'\xa1'+clock.to_bytes(4,'little')+b'\xc3')
    m.cpu.mem_write(0x4A8E70,bytes.fromhex('b801000000c3'))
    m.cpu.mem_write(0x51C4D0,bytes.fromhex('b801000000c20400'))
    for slot,stub,code in ((0x400,0x100,'33c0c3'),(0x46C,0x200,'b801000000c20400'),
                           (0x6B4,0x300,'c3'),(0x60C,0x400,'c3'),(0x6B8,0x500,'c3'),
                           (0x6AC,0x600,'c3'),(0x6A8,0x700,'c3')):
        m.write(table+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    calls=[]

    def record(cpu,address,size,user):
        """仅记录原 +60C 实际调度，不把 333 的比较在 Python 中重算为预期。"""
        calls.append(m.read(clock))

    m.cpu.hook_add(UC_HOOK_CODE,record,begin=m.stop+0x400,end=m.stop+0x400)
    rows=[]
    for state in (0,2,3,4,5,8,9):
        m.write(obj+0x1E20,state);m.write(obj+0x2668,0)
        for now in (0,333,334,500,667,668):
            m.write(clock,now);calls.clear();m.call(0x501820,obj)
            rows.append(dict(state=state,now=now,calls=list(calls),checked=m.read(obj+0x2668)))
    return rows


def ai_mode_directions():
    """执行 5086C0 的 4/5/13/14/15 方向消费者；原边界与概率不替换，寻路用已声明外部结果。"""
    m=OriginalGameWindows()
    table,obj,world,map_,info,points,random,out=(m.manager+n for n in (0,0x1000,0x5000,0x6000,0x7000,0x8000,0x9000,0xA000))
    m.write(obj,table);m.write(obj+0xD4,world);m.write(world+0x114,map_);m.write(map_+0x40,info)
    m.write(info+0x218,points,points+7*0x24)
    for slot,stub,code in ((0xE8,0x100,'b804000000c3'),(0xEC,0x200,'b804000000c3'),
                           (0x98,0x300,'8b8100050000c3'),(0x618,0x400,'8b4424048981dc220000c20400')):
        m.write(table+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.cpu.mem_write(0x505E20,bytes.fromhex('8b442404c700010000008b442408c70003000000c20800'))
    m.cpu.mem_write(0x92B830,b'\xa1'+random.to_bytes(4,'little')+b'\xc3')
    numbers=[]

    def draw(cpu,address,size,user):
        """外部随机序列只作为输入，记录原实际抽样次数和顺序。"""
        n=(len(numbers)*37+seed)%100;numbers.append(n);m.write(random,n)

    m.cpu.hook_add(UC_HOOK_CODE,draw,begin=0x92B830,end=0x92B830)
    rows=[]
    for mode in (4,5,13,14,15):
        for x in (79,80,500,1488,1489):
            for seed in (0,39,40,79,80,99):
                m.write(obj+0x22DC,mode);m.write(obj+0x2430,obj);m.write(obj+0x500,x)
                m.write(out,4,4);numbers.clear();m.call(0x5086C0,obj,out,out+4,1568)
                rows.append(dict(mode=mode,x=x,seed=seed,random=list(numbers),direction=[m.read(out),m.read(out+4)]))
    return rows


def ai_mode_source():
    """执行原50B180的Active来源跟随门及5086C0→5065B0方向，242C不当成旧攻击目标。"""
    m=OriginalGameWindows()
    table,obj,source,data,controls,out=(m.manager+n for n in (0,0x1000,0x5000,0x6000,0x7000,0x8000))
    m.write(obj,table);m.write(source,table);m.write(obj+0x2610,data,data+0x60)
    m.write(data+0x28,120);m.write(data+0x48,30)
    m.write(obj+0x2558,350);m.write(obj+0x500,321,230);m.write(source+0x500,600,400)
    m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0x4A8E70,bytes.fromhex('b801000000c3'))
    for slot,stub,code in ((0x23C,0x100,'8b8108050000c3'),(0x618,0x200,'8b4424048981dc220000c20400'),
                           (8,0x300,'a1'+controls.to_bytes(4,'little').hex()+'c20800'),
                           (0xE8,0x400,'b804000000c3'),(0xEC,0x500,'b804000000c3'),
                           (0x98,0x600,'8b8100050000c3'),(0x9C,0x700,'8b8104050000c3')):
        m.write(table+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    rows=[]
    for has_source in (False,True):
        for target in (False,True):
            for state in (0,2):
                for distance in (174,175,176,500):
                    m.write(obj+0x242C,source if has_source else 0);m.write(obj+0x2430,obj if target else 0)
                    m.write(obj+0x508,state);m.write(obj+0x22DC,5);m.write(controls,distance)
                    m.call(0x50B180,obj);mode=m.read(obj+0x22DC)
                    rows.append(dict(source=has_source,target=target,state=state,distance=distance,mode=mode))
    for source_position in ([600,400],[381,245],[380,244],[-100,-20]):
        m.write(source+0x500,*source_position);m.write(obj+0x242C,source);m.write(obj+0x22DC,24);m.write(controls,176)
        m.write(out,4,4);m.call(0x5086C0,obj,out,out+4,1568)
        rows.append(dict(source_position=source_position,ranges=[120,30],direction=[m.read(out),m.read(out+4)]))
    return rows


def plant_frames():
    """执行 30520/30521 的两端帧门，保留 4FAB70 的十六项原创建参数。"""
    m=OriginalGameWindows()
    table,obj,ani,data,parent,controls=(m.manager+n for n in (0,0x1000,0x5000,0x6000,0x7000,0x8000))
    m.write(obj,table);m.write(parent,table);m.write(obj+0xD8,ani)
    m.write(obj+0x208,data);m.write(obj+0x20C,data+12);m.write(data,40,60000,1500)
    m.write(obj+0x500,321,230,17)
    m.cpu.mem_write(0x4AAE90,b'\xc3')
    m.cpu.mem_write(0x4A8E70,b'\xa1'+controls.to_bytes(4,'little')+b'\xc3')
    for slot,stub,code in (
        (0x98,0x100,'8b8100050000c3'),(0x9C,0x200,'8b8104050000c3'),
        (0xA0,0x300,'8b8108050000c3'),(0x170,0x400,'c20400'),
        (0x174,0x500,'33c0c3'),(0x118,0x600,'c21000'),
        (0x198,0x700,'b8'+parent.to_bytes(4,'little').hex()+'c3'),
        (0x1D0,0x800,'b864000000c3'),(0x2DC,0x900,'c24000'),
        (0x2A0,0xA00,'c21400'),
    ):
        m.write(table+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.write(table+0x1D8,0x43E640)
    outputs=[]

    def record(cpu,address,size,user):
        """仅记录外部声音、状态、销毁和召唤接口；执行原函数自己的阶段与阈值判断。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x900:outputs.append(dict(kind='summon',args=[m.read(sp+4+4*i) for i in range(16)]))
        elif address==m.stop+0x400:outputs.append(dict(kind='destroy'))
        elif address==m.stop+0x600:
            p=m.read(sp+4);outputs.append(dict(kind='sound',value=bytes(cpu.mem_read(p,120)).decode('utf-16le').split('\0')[0]))
        elif address==m.stop+0xA00:outputs.append(dict(kind='state',args=[m.read(sp+4+4*i) for i in range(5)]))

    m.cpu.hook_add(UC_HOOK_CODE,record)
    rows=[]
    for index,entry in ((30520,0x6C16F0),(30521,0x6C1830)):
        for control in (False,True):
            m.write(controls,int(control))
            for phase in (0,2,3):
                for z in (0,20,21,50):
                    m.write(obj+0x508,z)
                    for frame in (-1,0,5,6,9,10):
                        m.write(obj+0x87C,phase);m.write(ani+0xF8,frame)
                        outputs.clear();m.call(entry,obj)
                        rows.append(dict(index=index,controls=control,phase=phase,z=z,frame=frame,outputs=list(outputs)))
    assert any(e['kind']=='summon' for row in rows for e in row['outputs'])
    return rows


if __name__=='__main__':
    import json
    print(json.dumps(dict(frames=frames(),plants=plant_frames(),gates=gates(),temporary=temporary_data(),mistylime=mistylime_damage()),ensure_ascii=False,indent=2))
