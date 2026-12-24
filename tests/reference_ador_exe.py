"""固定原 EXE 的 CNAdor2 更新、模式和接触门；外部时钟及对象接口显式作为输入。"""
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_EAX
from reference_game_windows_exe import OriginalGameWindows


def audio_registration():
    """执行 BE9DC0–BE9E08 和完整 BEA420；外部新项插入/对象析构仅记录调用。"""
    m=OriginalGameWindows()
    manager,root,record,key,other,old,new,table=(m.manager+n for n in
        (0,0x3000,0x3100,0x3200,0x3300,0x3400,0x3500,0x3600))
    name='SHU_DIE';m.cpu.mem_write(key,(name+'\0').encode('utf-16le'))
    m.cpu.mem_write(other,('OTHER'+'\0').encode('utf-16le'))
    h=0x1505
    for c in name+'\0':h=(h*33+ord(c))&0xFFFFFFFF
    m.write(new,table);m.write(table+4,m.stop+0x100)
    m.cpu.mem_write(m.stop+0x100,bytes.fromhex('c20400'))
    m.cpu.mem_write(0xBEA640,bytes.fromhex('c20800'))
    calls=[];lookup=[]
    def record_call(cpu,address,size,data):
        """保留真正的节点查找结果，避免把节点 +10 误认为标签的循环时间字段。"""
        if address==0xBE9DDD:lookup.append(cpu.reg_read(UC_X86_REG_EAX))
        else:calls.append('insert' if address==0xBEA640 else 'destroy_new')
    for address in (0xBEA640,m.stop+0x100,0xBE9DDD):
        m.cpu.hook_add(UC_HOOK_CODE,record_call,begin=address,end=address)
    rows=[]
    for present in (False,True):
        for matches in (False,True):
            for delay in (-1,0,1000):
                calls.clear();lookup.clear();m.write(manager+0x1A88,root if present else 0)
                m.write(root,0,0,0,0,record);m.write(record,old,h,key if matches else other)
                m.write(old+0x10,delay)
                m.write(m.stack-0x40,manager);m.write(m.stack-0x28,key);m.write(m.stack-0x14,8)
                m.cpu.reg_write(UC_X86_REG_EBP,m.stack);m.cpu.reg_write(UC_X86_REG_ESP,m.stack-0x200)
                m.cpu.reg_write(UC_X86_REG_EDI,new)
                m.cpu.emu_start(0xBE9DC0,0xBE9E08,count=2000)
                rows.append(dict(present=present,matches=matches,loop_delay=delay,
                    returns_hash_node=lookup==[root],calls=calls.copy()))
    return rows


def mode_attack_gates():
    """完整执行 5009D0→8278A0(旧)/827800(新)，仅基类回调和方向选择为外部输入。"""
    m=OriginalGameWindows()
    table,obj,manager,pool_a,pool_b,attacks=(m.manager+n for n in
        (0,0x1000,0x6000,0x7000,0x8000,0x9000))
    m.write(obj,table);m.write(0x1298BC8,manager);m.write(0x1298BCC,0x13579246)
    m.write(manager+0x44,pool_a,pool_b);m.write(obj+0x2610,attacks)
    m.write(attacks+4,0);m.write(attacks+100,1)
    for slot,address in ((0x610,0x8278A0),(0x614,0x827800)):
        m.write(table+slot,address)
    for slot,address,code in ((0x304,m.stop+0x100,'b803000000c3'),(0x6B8,m.stop+0x200,'c3')):
        m.write(table+slot,address);m.cpu.mem_write(address,bytes.fromhex(code))
    for address in (0x507A40,0x50BE40):m.cpu.mem_write(address,bytes.fromhex('c20400'))
    rows=[]
    for old in (4,7,13):
        for new in (4,7,13):
            for initial in ((False,False),(False,True),(True,False),(True,True)):
                m.write(obj+0x22DC,old)
                for pool in (pool_a,pool_b):
                    for i,enabled in enumerate(initial):m.write(pool+i*4,(pool+i*4)^0x13579246^int(enabled))
                m.call(0x5009D0,obj,new)
                enabled=[[m.read(pool+i*4)^(pool+i*4)^0x13579246 for i in range(2)] for pool in (pool_a,pool_b)]
                assert enabled[0]==enabled[1]
                rows.append(dict(old=old,new=new,initial=initial,enabled=enabled[0]))
    return rows


def fixed_destination():
    """完整执行 501050 保存起点/终点及 5086C0 模式25；坐标访问和初始化模式为外部接口。"""
    m=OriginalGameWindows();table,obj,out=(m.manager+n for n in (0,0x1000,0x6000))
    m.write(obj,table)
    for slot,address,code in ((0x98,m.stop+0x100,'8b8100050000c3'),
        (0x9C,m.stop+0x200,'8b8104050000c3'),(0xE8,m.stop+0x300,'b804000000c3'),
        (0xEC,m.stop+0x400,'b804000000c3'),
        (0x618,m.stop+0x500,'8b4424048981dc220000c20400'),
        (0x5FC,m.stop+0x600,'c781dc2200000d000000c3')):
        m.write(table+slot,address);m.cpu.mem_write(address,bytes.fromhex(code))
    rows=[]
    for origin in ([0,0],[100,50]):
        for dx in (-11,-10,0,10,11,80):
            for dy in (-11,-10,0,10,11,80):
                goal=[origin[0]+dx,origin[1]+dy];m.write(obj+0x500,*origin)
                m.call(0x501050,obj,*goal)
                stored=[m.read(obj+field) for field in (0x265C,0x2658,0x2664,0x2660)]
                for shift in ([0,0],[5,-7],[100,100]):
                    here=[origin[i]+shift[i] for i in range(2)]
                    m.write(obj+0x500,*here);m.write(obj+0x22DC,25);m.write(out,4,4)
                    m.call(0x5086C0,obj,out,out+4,1568)
                    rows.append(dict(origin=origin,goal=goal,here=here,stored=stored,
                        direction=[m.read(out),m.read(out+4)],mode=m.read(obj+0x22DC)))
    return rows


def notifications():
    """执行完整827940，含原模式进出/指定坐标接口/浮点倍率；基类、渲染和创建为外部记录边界。"""
    import struct
    m=OriginalGameWindows()
    table,obj,manager,a,b,attacks,target,message,world=(m.manager+n for n in
        (0,0x1000,0x6000,0x7000,0x8000,0x9000,0xA000,0xB000,0xC000))
    m.write(obj,table);m.write(target,table);m.write(0x1298BC8,manager);m.write(0x1298BCC,0x13579246)
    m.write(manager+0x44,a,b);m.write(obj+0x2610,attacks);m.write(obj+0x54,1234)
    fields=[attacks,attacks+0x60,attacks+0xC0,obj+0x2558,obj+0x524+0x230,obj+0x2608]
    for index,field in enumerate(fields):m.write(field+4,index)
    for slot,address in ((0x618,0x5009D0),(0x610,0x8278A0),(0x614,0x827800),
                          (0x648,0x501050),(0x368,0x7A6880)):
        m.write(table+slot,address)
    boundaries={0x4C35D0:('feedback',2),0xB48B70:('schedule',4),0x548E20:('shake',2)}
    for address,code in ((0x505B80,'c20400'),(0x507A40,'c20400'),(0x50BE40,'c20400'),
        (0xBC3B90,'8b4104c3'),(0x4C35D0,'c20800'),(0xB48B70,'c21000'),(0x548E20,'c20800')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    for i,(slot,name,code,count) in enumerate(((0x98,'x','8b8100050000c3',0),
        (0x9C,'y','8b8104050000c3',0),(0x304,'kind','b803000000c3',0),
        (0x6B8,'direction','c3',0),(0x36C,'refresh','c20400',1),
        (0x60,'world','b8'+world.to_bytes(4,'little').hex()+'c3',0),
        (0x2CC,'create','c23400',13),(0x67C,'retire','c3',0))):
        address=m.stop+0x100+i*0x40;m.write(table+slot,address);m.cpu.mem_write(address,bytes.fromhex(code))
        if name in ('refresh','create','retire'):boundaries[address]=(name,count)
    events=[]
    def record(cpu,address,size,data):
        """读取原调用栈实参，真正模式、目标、fury及安全数值由原指令写入。"""
        name,count=boundaries[address];sp=cpu.reg_read(UC_X86_REG_ESP)
        events.append([name,*[m.read(sp+4+4*i) for i in range(count)]])
    for address in boundaries:m.cpu.hook_add(UC_HOOK_CODE,record,begin=address,end=address)
    def read_field(index):
        """读取两份原安全容器的一致值，不重写通知分支或浮点算法。"""
        values=[m.read(pool+4*index)^(pool+4*index)^0x13579246 for pool in (a,b)]
        assert values[0]==values[1];return values[0]
    rows=[]
    for command in (13,14,15):
        for fury in (-1,0,1,2):
            for role in range(9):
                for present in (False,True):
                    events.clear();m.write(obj+0x22DC,4);m.write(obj+0x2268,role)
                    m.write(obj+0x30B0,fury,80,90);m.write(obj+0x2430,0);m.write(obj+0x500,100,200)
                    m.write(target+0x500,600,400);m.write(message,command,0,42,target if present else 0,0)
                    for pool in (a,b):
                        for index,value in enumerate((1,0,0,350,0x3F800000,0)):
                            m.write(pool+index*4,(pool+index*4)^0x13579246^value)
                    m.call(0x827940,obj,message)
                    rows.append(dict(command=command,fury=fury,role=role,target=present,
                        after_fury=struct.unpack('<i',m.cpu.mem_read(obj+0x30B0,4))[0],
                        mode=m.read(obj+0x22DC),goal=[m.read(obj+0x30B4),m.read(obj+0x30B8)],
                        target_assigned=m.read(obj+0x2430)==target,sight=read_field(3),
                        multiplier=struct.unpack('<f',read_field(4).to_bytes(4,'little'))[0],
                        enabled=[read_field(i) for i in range(3)],no_drop=read_field(5),
                        events=[event.copy() for event in events]))
    return rows


def command_graphics(entries=((False,0x4C3370),(True,0x4C35D0))):
    """完整执行4C3370/4C35D0；原资源常量、坐标压栈与登记实参保留，图形分配/注册/绑定为外部接口。"""
    from unicorn.x86_const import UC_X86_REG_ECX
    m=OriginalGameWindows();table,obj,physics=(m.manager+n for n in (0,0x1000,0x6000))
    m.write(obj,table)
    for slot,entry in ((0x1A0,0x408FE0),(0xF0,0x4086E0)):m.write(table+slot,entry)
    for i,slot in enumerate((0x98,0x9C,0xA0)):
        address=m.stop+0x100+i*0x40;m.write(table+slot,address)
        m.cpu.mem_write(address,bytes.fromhex('8b81')+(0x500+i*4).to_bytes(4,'little')+b'\xc3')
    for address,code in ((0x401E80,'c3'),(0xADE260,'8bc1c20c00'),
        (0x4A1690,'8bc1c781c8000000'+physics.to_bytes(4,'little').hex()+'c20c00'),
        (0x51F090,'c21c00'),(0x521B70,'c20400')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    for slot,stub,code in ((0x58,0x300,'c20400'),(0x8C,0x400,'c20c00'),(0x4C,0x500,'8b81c8000000c3')):
        m.write(0xD248F4+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    events=[]
    def boundary(cpu,address,size,data):
        """不在夹具计算位置；坐标只从原+8C调用栈记录，原字符串按UTF16直接读取。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x401E80:
            cpu.reg_write(UC_X86_REG_EAX,m.cursor);m.cursor+=0x400
        elif address==0xADE260:
            pointer=m.read(sp+4);raw=bytes(cpu.mem_read(pointer,160))
            events.append(['animation',raw.decode('utf-16le').split('\0')[0]])
        elif address==m.stop+0x400:events.append(['position',*[m.read(sp+4+i*4) for i in range(3)]])
        elif address==m.stop+0x300:events.append(['layer',m.read(sp+4)])
        elif address==0x51F090:
            args=[m.read(sp+4+i*4) for i in range(7)]
            events.append(['register',args[0]==obj,args[1],args[2],args[4]==obj,args[5],args[6]])
        elif address==0x521B70:events.append(['follow',m.read(sp+4)==obj])
    for address in (0x401E80,0xADE260,m.stop+0x300,m.stop+0x400,0x51F090,0x521B70):
        m.cpu.hook_add(UC_HOOK_CODE,boundary,begin=address,end=address)
    rows=[]
    for received,entry in entries:
        for position in ([321,230,7],[-10,12,0]):
            for floating in (0,15):
                for height in (-1,0,60):
                    for offset in ([0,0],[-5,8]):
                        events.clear();m.cursor=0x2080000
                        m.write(obj+0x500,*position);m.write(obj+0x1F0,floating);m.write(obj+0x15C,height)
                        m.call(entry,obj,*offset)
                        for event in events:
                            if event[0]=='position':event[1:]=[v if v<0x80000000 else v-0x100000000 for v in event[1:]]
                        rows.append(dict(received=received,position=position,floating=floating,height=height,
                            offset=offset,events=[event.copy() for event in events]))
    return rows


def counter_receives():
    """完整825080→501AA0→7E52C0→B48D40，查询/RTTI/消息流为显式外部输入。"""
    import struct
    m=OriginalGameWindows()
    table,obj,first,target,controller,reader,reader_table,head,node=(m.manager+n for n in
        (0,0x1000,0x6000,0x9000,0xA000,0xB000,0xC000,0xD000,0xD100))
    m.write(obj,table,0x11111111);m.write(first,table,0x22222222);m.write(controller,table)
    m.write(reader,reader_table);m.write(0x108C6E8,reader);m.write(0x10DD95C,1)
    m.write(table+0x44,m.stop+0x100);m.cpu.mem_write(m.stop+0x100,bytes.fromhex('b80b000000c3'))
    m.write(table+4,m.stop+0x200);m.cpu.mem_write(m.stop+0x200,bytes.fromhex('c20400'))
    m.write(reader_table+0x54,m.stop+0x300);m.cpu.mem_write(m.stop+0x300,bytes.fromhex('c20400'))
    for address,code in ((0x51CC50,'c20800'),(0xC5BA03,'c3'),(0x4C3370,'c20800')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    state={}
    def boundary(cpu,address,size,data):
        """派发目标由原消息第三字段匹配内部ID，不能把带包头的header误当成真正接收对象。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x300:
            value=state['words'][state['read']];state['read']+=1
            cpu.mem_write(m.read(sp+4),struct.pack('<H',value))
        elif address==0x51CC50:
            which=len(state['lookups']);state['lookups'].append([m.read(sp+4),m.read(sp+8)])
            cpu.reg_write(UC_X86_REG_EAX,(first if which==0 else target) if state['found'][which] else 0)
        elif address==0xC5BA03:
            which=len(state['types']);state['types'].append(hex(m.read(sp+16)))
            cpu.reg_write(UC_X86_REG_EAX,m.read(sp+4) if state['casts'][which] else 0)
        elif address==m.stop+0x200:
            pointer=m.read(sp+4);state['messages'].append([m.read(pointer+4*i) for i in range(5)])
        else:state['feedback']+=1
    for address in (m.stop+0x300,0x51CC50,0xC5BA03,m.stop+0x200,0x4C3370):
        m.cpu.hook_add(UC_HOOK_CODE,boundary,begin=address,end=address)
    rows=[]
    for has_controller in (False,True):
        for controller_word in (11,22):
            for command in (14,15):
                for found in ((False,False),(False,True),(True,False),(True,True)):
                    for casts in ((False,False),(False,True),(True,False),(True,True)):
                        state.update(words=[controller_word,command,0x211,81,0x111,22],read=0,lookups=[],types=[],messages=[],feedback=0,found=found,casts=casts)
                        m.write(obj+0x4C8,controller if has_controller else 0)
                        m.write(0x1164F10,head,1);m.write(head,node,node);m.write(node,head,head,first)
                        result=m.call(0x825080,obj)
                        messages=[['0D',msg[1]==0x11111111,msg[2]==0x22222222,msg[3]==target,msg[4]] for msg in state['messages']]
                        rows.append(dict(has_controller=has_controller,controller_word=controller_word,command=command,
                            found=found,casts=casts,result=result,read=state['read'],lookups=state['lookups'].copy(),
                            types=state['types'].copy(),messages=messages,feedback=state['feedback']))
    return rows


def counter_updates():
    """完整6C31C0；原倒计时/有效位/遍历和WORD顺序不替换，文本及网络端口记录实际实参。"""
    from unicorn.x86_const import UC_X86_REG_ECX
    m=OriginalGameWindows()
    table,obj,owner,local,world,array,first,second,other,reader,reader_table,transport,transport_table,text=(m.manager+n for n in
        (0,0x1000,0x2000,0x3000,0x4000,0x5000,0x6000,0x7000,0x8000,0x9000,0xA000,0xB000,0xC000,0xD000))
    m.write(obj,0xDCB9B4);m.write(obj+0xA0,5000);m.write(obj+0x98,5000)
    for pointer,identity,ador in ((owner,[0x111,22],False),(local,[0x111,11],False),
        (first,[0x211,10000],True),(second,[0x211,10001],True),(other,[0x211,3],False)):
        m.write(pointer,table);m.write(pointer+0x500,*identity);m.write(pointer+0x50C,int(ador))
    m.write(0x10DC134,local);m.write(reader,reader_table);m.write(0x108C6E8,reader)
    m.write(transport,transport_table);m.write(0x114F928,transport)
    for address,code in ((0xBC3B90,'8b4104c3'),(0x402180,'8b01c3'),(0x401CD0,'c3'),
        (0x539A70,'c21000'),(0x578EA0,'c3'),(0xC5BA03,'c3')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    ports={}
    for i,(which,slot,name,code,count) in enumerate(((table,0x40,'net','8b8100050000c3',0),
        (table,0x44,'uid','8b8104050000c3',0),(table,0x60,'world','8b8108050000c3',0),
        (table,0x50,'text','b8'+text.to_bytes(4,'little').hex()+'c3',0),
        (reader_table,8,'begin','c20800',2),(reader_table,0x24,'word','c20400',1),
        (transport_table,0x44,'send','c21000',4))):
        address=m.stop+0x100+i*0x40;m.write(which+slot,address);m.cpu.mem_write(address,bytes.fromhex(code))
        if name in ('begin','word','send'):ports[address]=(name,count)
    state={}
    def boundary(cpu,address,size,data):
        """没有控制门替身：自身+68直接执行原4712B0有效位getter，包头UID来自另一个本机角色。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x401CD0:state['numbers'].append(m.read(sp+16))
        elif address==0xC5BA03:
            pointer=m.read(sp+4);cpu.reg_write(UC_X86_REG_EAX,pointer if m.read(pointer+0x50C) else 0)
        elif address==0x578EA0:state['base']+=1
        elif address==0x539A70:state['text'].append([m.read(sp+8),m.read(sp+12),m.read(sp+16)])
        else:
            name,count=ports[address];values=[m.read(sp+4+i*4) for i in range(count)]
            state['ports'].append([name,*values])
    for address in (0x401CD0,0xC5BA03,0x578EA0,0x539A70,*ports):
        m.cpu.hook_add(UC_HOOK_CODE,boundary,begin=address,end=address)
    rows=[]
    for attached in (False,True):
        for valid in (False,True):
            for has_world in (False,True):
                for elapsed in (0,1,999,1000,4999,5000,5001,6000):
                    for members in ([],[first],[other,first,second]):
                        state.update(numbers=[],ports=[],text=[],base=0)
                        m.write(obj+4,owner if attached else 0);m.cpu.mem_write(obj+0x50,bytes([valid]));m.write(obj+0x74,elapsed)
                        m.write(owner+0x508,world if has_world else 0)
                        m.write(world+0x10,array,array+4*len(members));m.write(array,*members)
                        m.call(0x6C31C0,obj)
                        rows.append(dict(attached=attached,valid=valid,world=has_world,elapsed=elapsed,
                            members=[m.read(pointer+0x504) for pointer in members],numbers=state['numbers'].copy(),
                            ports=[port.copy() for port in state['ports']],text=state['text'].copy(),base=state['base'],
                            after_valid=bool(m.read(obj+0x50)&255)))
    return rows


def fireball_contacts():
    """完整6C34E0→6C6DF0/6C3420；RTTI、目标附加管理器和通用挂接为显式接口。"""
    from unicorn.x86_const import UC_X86_REG_ECX
    m=OriginalGameWindows()
    table,obj,victim,manager,array,existing,world,objects,other,new=(m.manager+n for n in
        (0,0x1000,0x3000,0x4000,0x5000,0x6000,0x7000,0x8000,0x9000,0xA000))
    m.write(obj,table);m.write(victim,table);m.write(other,table)
    m.write(obj+0xD4,world);m.write(obj+0x1D8,30502);m.write(other+0x1D8,30502)
    m.write(existing,0xDCB9B4)
    for slot,address in ((0x68,0x408400),):m.write(table+slot,address)
    for slot,stub,code in ((0x3E8,0x100,'8b8108050000c3'),(0x118,0x200,'c21000')):
        m.write(table+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x401E80,'c3'),(0x4725A0,'8bc1c3'),(0x405070,'c3'),
        (0xBC3C70,'c3'),(0xBC3BF0,'c20800'),(0x578F40,'c21c00'),(0xC5BA03,'c3'),(0x4AA6D0,'c20c00')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    state={}
    def boundary(cpu,address,size,data):
        """408400真正读取目标+158；6C3420真正写自身+87C，不以同编号批量改其它对象。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x401E80:
            state['created'].append(m.read(sp+4));cpu.reg_write(UC_X86_REG_EAX,new)
        elif address==0xC5BA03:
            pointer,kind=m.read(sp+4),m.read(sp+16)
            if kind==0xFC6874:result=pointer if state['active'] else 0
            elif kind==0xFE7184:result=pointer if state['existing']!='wrong_class' else 0
            elif kind==0xFE4C8C:result=pointer if pointer==obj or state['world']=='other_fireball' else 0
            else:raise AssertionError(hex(kind))
            cpu.reg_write(UC_X86_REG_EAX,result)
        elif address==m.stop+0x200:
            pointer=m.read(sp+4);tag=bytes(cpu.mem_read(pointer,80)).decode('utf-16le').split('\0')[0]
            state['sounds'].append([tag,m.read(sp+8)])
        elif address==0x578F40:
            args=[m.read(sp+4+i*4) for i in range(7)]
            state['attached'].append([args[0]==victim,args[1]==victim,*args[2:]])
        elif address==0xBC3BF0:state['timer'].append([m.read(sp+4),m.read(sp+8)])
        elif address==0x4AA6D0:state['base']+=1
    for address in (0x401E80,0xC5BA03,m.stop+0x200,0x578F40,0xBC3BF0,0x4AA6D0):
        m.cpu.hook_add(UC_HOOK_CODE,boundary,begin=address,end=address)
    rows=[]
    for phase in (0,1,2):
        for stuck in (False,True):
            for active in (False,True):
                for enabled in (False,True):
                    for kind in ('no_manager','empty','wrong_parent','wrong_class','invalid','valid'):
                        for members in ('empty','self','other_fireball'):
                            state.update(active=active,existing=kind,world=members,created=[],sounds=[],attached=[],timer=[],base=0)
                            m.write(obj+0x87C,phase);m.write(other+0x87C,71);m.cpu.mem_write(victim+0x158,bytes([enabled]))
                            m.write(victim+0x508,0 if kind=='no_manager' else manager)
                            m.write(manager+4,array,array if kind=='empty' else array+4);m.write(array,existing)
                            m.write(existing+4,other if kind=='wrong_parent' else victim)
                            m.cpu.mem_write(existing+0x50,bytes([kind!='invalid']))
                            selected=[] if members=='empty' else [obj if members=='self' else other]
                            m.write(world+0x90,objects,objects+len(selected)*4);m.write(objects,*selected)
                            m.call(0x6C34E0,obj,victim,0,int(stuck))
                            rows.append(dict(phase=phase,stuck=stuck,active=active,enabled=enabled,existing=kind,world=members,
                                after=m.read(obj+0x87C),other_after=m.read(other+0x87C),created=state['created'].copy(),
                                sounds=state['sounds'].copy(),attached=state['attached'].copy(),timer=state['timer'].copy(),base=state['base']))
    return rows


def ai_modes():
    """完整执行 825060；本批场景没有诱饵对象，其世界查询边界另行记录调用次数。"""
    m=OriginalGameWindows()
    table,obj=m.manager,m.manager+0x1000
    m.write(obj,table)
    for entry,code in ((0x50B180,'c3'),):
        m.cpu.mem_write(entry,bytes.fromhex(code))
    m.write(table+0x618,m.stop+0x100)
    m.cpu.mem_write(m.stop+0x100,bytes.fromhex('8b4424048981dc220000c20400'))
    m.write(table+0x6EC,m.stop+0x200)
    m.cpu.mem_write(m.stop+0x200,b'\xc3')
    calls=[]
    def record(cpu,address,size,data):
        """基类及无诱饵查询使用外部边界，但所有派生模式比较保留原指令。"""
        calls.append('base' if address==0x50B180 else 'decoy')
    for entry in (0x50B180,m.stop+0x200):
        m.cpu.hook_add(UC_HOOK_CODE,record,begin=entry,end=entry)
    rows=[]
    for mode in (0,1,4,5,7,13,14,15,24,25):
        for target in (False,True):
            for fury in (-1,0,1,2):
                calls.clear()
                m.write(obj+0x22DC,mode);m.write(obj+0x2430,int(target));m.write(obj+0x3090,0)
                m.write(obj+0x30B0,fury)
                m.call(0x825060,obj)
                rows.append(dict(mode=mode,target=target,fury=fury,after=m.read(obj+0x22DC),calls=list(calls)))
    return rows


def updates():
    """827B80 包含实际尾调用 827690；仅省略 8272D0 公共更新和已证实的外部接口。"""
    m=OriginalGameWindows()
    table,obj,manager,pool_a,pool_b,world,control=(m.manager+n for n in
        (0,0x1000,0x6000,0x7000,0x8000,0x9000,0xA000))
    m.write(obj,table);m.write(0x1298BC8,manager);m.write(0x1298BCC,0x13579246)
    m.write(manager+0x44,pool_a,pool_b);m.write(obj+0x2608,0);m.write(world+0x114,world)
    m.cpu.mem_write(0x8272D0,b'\xc3')
    m.cpu.mem_write(0x4A8E70,b'\xa1'+control.to_bytes(4,'little')+b'\xc3')
    m.cpu.mem_write(0xBC3B90,bytes.fromhex('8b4104c3'))
    m.cpu.mem_write(0xBC3C70,bytes.fromhex('c7410400000000c3'))
    m.cpu.mem_write(0x548E20,bytes.fromhex('c20800'))
    stubs={
        0x23C:('state','8b81201e0000c3',0),
        0x1AC:('history','c3',0),
        0x240:('hp','8b8100050000c3',0),
        0x244:('maximum','8b8104050000c3',0),
        0x618:('mode','8b4424048981dc220000c20400',1),
        0x2CC:('create','c23400',13),
        0x67C:('retire','c3',0),
        0x60:('world','b8'+world.to_bytes(4,'little').hex()+'c3',0),
    }
    events=[];boundaries={0x548E20:('shake',2),0xBC3C70:('clear',0),0x8272D0:('base',0)}
    for i,(slot,(name,code,count)) in enumerate(stubs.items()):
        address=m.stop+0x100+i*0x40
        m.write(table+slot,address);m.cpu.mem_write(address,bytes.fromhex(code))
        if name in ('history','mode','create','retire'):
            boundaries[address]=(name,count)
    def record(cpu,address,size,data):
        """保留原调用次序和十三项真实创建参数，不在夹具内执行派生判断。"""
        name,count=boundaries[address];stack=cpu.reg_read(UC_X86_REG_ESP)
        events.append([name,*[m.read(stack+4+4*i) for i in range(count)]])
    for address in boundaries:
        m.cpu.hook_add(UC_HOOK_CODE,record,begin=address,end=address)
    rows=[]
    for state in (0,4,8):
        for elapsed in (0,100,101,200):
            for guarded in (False,True):
                for mode in (4,7):
                    for hp,maximum in ((0,1000),(150,1000),(151,1000),(150,1001),(16777217,111848113)):
                        for controls in (False,True):
                            for explode in (False,True):
                                events.clear()
                                m.write(obj+0x1E20,state);m.write(obj+0x30C4,elapsed)
                                m.cpu.mem_write(obj+0x30BC,bytes((int(explode),int(guarded))))
                                m.write(obj+0x30B0,-1);m.write(obj+0x22DC,mode)
                                m.write(obj+0x500,hp,maximum);m.write(obj+0x54,1234);m.write(obj+0x30AC,0)
                                m.write(control,int(controls))
                                for pool in (pool_a,pool_b):m.write(pool,pool^0x13579246)
                                m.call(0x827B80,obj)
                                rows.append(dict(state=state,elapsed=elapsed,guarded=guarded,mode=mode,
                                    hp=hp,maximum=maximum,controls=controls,explode=explode,
                                    after=m.read(obj+0x22DC),since=m.read(obj+0x30AC),
                                    guard=bool(m.read(obj+0x30BD)&255),clock=m.read(obj+0x30C4),
                                    no_drop=m.read(pool_a)^pool_a^0x13579246,events=[r.copy() for r in events]))
    return rows


def contacts():
    """824510 在基础 +268 前检查自身动作和标志，原 STUCK 参数不影响这个门。"""
    m=OriginalGameWindows();table,obj=m.manager,m.manager+0x1000
    m.write(obj,table)
    for slot,stub,code in ((0x23C,0x100,'8b81201e0000c3'),(0x4DC,0x200,'8b81dc200000c3')):
        m.write(table+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for entry,code in ((0xBC3C70,'c3'),(0xBC3BF0,'c20800'),(0x507FA0,'c20c00')):
        m.cpu.mem_write(entry,bytes.fromhex(code))
    calls=[]
    def record(cpu,address,size,data):
        """虚部件仅记录公共计时器调用，保留派生的字段和动作比较。"""
        calls.append({0xBC3C70:'clear',0xBC3BF0:'start',0x507FA0:'base'}[address])
    for address in (0xBC3C70,0xBC3BF0,0x507FA0):
        m.cpu.hook_add(UC_HOOK_CODE,record,begin=address,end=address)
    rows=[]
    for state in (0,4,8):
        for slot in (0,1,2):
            for guarded in (False,True):
                for stuck in (False,True):
                    calls.clear();m.write(obj+0x1E20,state);m.write(obj+0x20DC,slot)
                    m.cpu.mem_write(obj+0x30BD,bytes([guarded]))
                    m.call(0x824510,obj,0,0,int(stuck))
                    rows.append(dict(state=state,slot=slot,guarded=guarded,stuck=stuck,calls=list(calls)))
    return rows


def birth_equipment():
    """完整执行 82C2D0 的普通 601/610 创建分支，记录原资源与挂接及激活接口。"""
    m=OriginalGameWindows();table,obj,other,equipment=(m.manager+n for n in (0,0x1000,0x5000,0x6000))
    m.write(obj,table);m.write(other,table);m.write(equipment,table)
    for entry,code in ((0x824140,'c20400'),(0x401E80,'b8'+equipment.to_bytes(4,'little').hex()+'c3'),
        (0x4F7670,'b8'+equipment.to_bytes(4,'little').hex()+'c20800')):
        m.cpu.mem_write(entry,bytes.fromhex(code))
    for slot,stub,code in ((0x37C,0x100,'8b8100050000c3'),
        (0x43C,0x200,'b8'+equipment.to_bytes(4,'little').hex()+'c20800'),(8,0x300,'c20400')):
        m.write(table+slot,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    calls=[]
    def record(cpu,address,size,data):
        """资源名取原 UTF-16 常量，不用测试侧拼接目标文件名。"""
        stack=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x4F7670:
            pointer=m.read(stack+4)
            name=bytes(cpu.mem_read(pointer,160)).decode('utf-16le').split('\0')[0]
            calls.append(['cache',name,m.read(stack+8)])
        elif address==m.stop+0x200:
            calls.append(['attach',m.read(stack+8)])
        else:calls.append(['activate',m.read(stack+4)])
    for address in (0x4F7670,m.stop+0x200,m.stop+0x300):
        m.cpu.hook_add(UC_HOOK_CODE,record,begin=address,end=address)
    rows=[]
    for index in (601,610):
        for created_self in (False,True):
            for parent in (False,True):
                calls.clear();m.write(obj+0x1D8,index);m.write(obj+0x500,other if parent else 0)
                m.call(0x82C2D0,obj,obj if created_self else other)
                rows.append(dict(index=index,created_self=created_self,parent=parent,calls=[r.copy() for r in calls]))
    return rows


def timed_events():
    """执行 B48B70→B48AA0→B48940→B48B20→7E52C0→B48D40；只提供时钟和对象 +4 回调。"""
    m=OriginalGameWindows()
    table,obj,head,node,buffer=(m.manager+n for n in (0,0x1000,0x6000,0x6100,0x8000))
    queue=0x1164F18
    m.write(obj,table,0x12345678);m.write(table+4,m.stop+0x100)
    m.cpu.mem_write(m.stop+0x100,bytes.fromhex('c20400'))
    m.cpu.mem_write(0xBC3B90,bytes.fromhex('8b4104c3'))
    m.write(0x10DD95C,1)
    messages=[]
    def record(cpu,address,size,data):
        """对象管理器实际找到登记对象才进入 +4，注销后的到期项仍由原队列消费。"""
        stack=cpu.reg_read(UC_X86_REG_ESP);pointer=m.read(stack+4)
        messages.append([m.read(pointer+4*i) for i in range(5)])
    m.cpu.hook_add(UC_HOOK_CODE,record,begin=m.stop+0x100,end=m.stop+0x100)
    rows=[]
    schedules=(((-1,1,0,0),),((0,14,1,2),),((400,14,3,4),(100,15,5,6),(400,14,7,8)),
        ((500,15,0,0),(400,14,0,0),(500,15,0,0)))
    for active in (False,True):
        for declared in schedules:
            for now in (999,1000,1099,1100,1399,1400,1499,1500,1501):
                messages.clear();m.write(0x1164F10,head,int(active))
                m.write(head,node,node);m.write(node,head,head,obj)
                m.write(queue,buffer,1000,0,0,0);m.write(queue+0x18,1000)
                for duration,command,a,b in declared:
                    m.call(0xB48B70,obj,command,a,b,duration)
                before=[m.read(buffer+i*4) for i in range(m.read(queue+8))]
                m.write(queue+0x18,now)
                m.call(0xB48940,queue)
                after=[m.read(buffer+i*4) for i in range(m.read(queue+8))]
                rows.append(dict(active=active,declared=declared,now=now,before=before,after=after,
                                 messages=[v.copy() for v in messages]))
    return rows


def sound_sample_failure():
    """执行 BEA000→BEBE50→BEAD70；资源缓存仅提供空/非空样本句柄，原失败清理和播放门保留。"""
    m=OriginalGameWindows()
    table,tag,manager,cache=(m.manager+n for n in (0,0x1000,0x4000,0x6000))
    m.write(tag,table);m.write(table+8,0xBEBE50);m.write(tag+0x40,7)
    m.cpu.mem_write(0xBEAE30,bytes.fromhex('8bc1c20400'))
    m.cpu.mem_write(0xBE8200,b'\xb8'+cache.to_bytes(4,'little')+bytes.fromhex('c20800'))
    m.cpu.mem_write(0xBEB050,bytes.fromhex('8b8100050000c3'))
    m.cpu.mem_write(0xB8D0D0,bytes.fromhex('c20400'))
    m.cpu.mem_write(0xBE8A90,bytes.fromhex('c21400'))
    m.write(0xEF17A4,m.stop+0x100)
    m.cpu.mem_write(m.stop+0x100,bytes.fromhex('c20400'))
    calls=[]
    def record(cpu,address,size,data):
        """返回空样本不会建立播放槽或延迟循环；构造器与缓存由本夹具显式代替。"""
        calls.append({0xBEB050:'sample',m.stop+0x100:'destroy',0xBE8A90:'play'}[address])
    for address in (0xBEB050,m.stop+0x100,0xBE8A90):
        m.cpu.hook_add(UC_HOOK_CODE,record,begin=address,end=address)
    rows=[]
    for handle in (0,0x12345678):
        for group in (-1,16):
            m.cursor=0x2080000;calls.clear();m.write(cache+0x500,handle)
            m.call(0xBEA000,manager,tag,0,group,0,0,0,0,0)
            rows.append(dict(handle=handle,group=group,calls=list(calls)))
    return rows


if __name__=='__main__':
    import json
    print(json.dumps(dict(ai=ai_modes(),updates=updates(),contacts=contacts(),birth=birth_equipment(),timed=timed_events(),audio=sound_sample_failure()),ensure_ascii=False,indent=2))


def fireball_targets():
    """执行872060，保留世界遍历、前方比较、既有目标回退与完整+2CC实参。"""
    m=OriginalGameWindows()
    table,obj,world,array,seen,ptl=(m.manager+n for n in (0,0x1000,0x5000,0x6000,0x7000,0x8000))
    m.write(obj,table);m.write(obj+0xd4,world);m.write(obj+0x301c,seen)
    actors=[m.manager+0x9000+i*0x1000 for i in range(4)]
    m.write(array,*actors)
    for slot,field in [(0x40,0x500),(0x44,0x504),(0x1d0,0x508),(0x98,0x50c),(0x9c,0x510),(0xcc,0x514)]:
        stub=m.stop+slot*2
        m.write(table+slot,stub)
        m.cpu.mem_write(stub,b'\x8b\x81'+field.to_bytes(4,'little')+b'\xc3')
    shot=m.stop+0x700
    m.write(table+0x2cc,shot);m.write(table+0x2d4,shot+0x10)
    m.cpu.mem_write(shot,b'\xc2\x34\0');m.cpu.mem_write(shot+0x10,b'\xb8'+ptl.to_bytes(4,'little')+b'\xc2\4\0')
    for address,code in [(0xC5BA03,'8b442404c3'),(0x51cc50,'8b442404c20800'),(0x4070C0,'c20400')]:
        m.cpu.mem_write(address,bytes.fromhex(code))
    events=[]
    def record(cpu,address,size,data):
        """仅读取原调用栈，容器尾插用观测端保存，避免重写选敌分支。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==shot:
            args=[m.read(sp+4+i*4) for i in range(13)]
            assert args[2]==ptl
            args[2]=[m.read(ptl+14)&65535,m.read(ptl+26),m.read(ptl+30)]
            events.append(['shot',*args])
        else:
            v=m.read(sp+4)
            events.append(['remember',m.read(v),m.read(v+4)])
    for a in [shot,0x4070C0]:m.cpu.hook_add(UC_HOOK_CODE,record,begin=a,end=a)
    rows=[]
    for right in (False,True):
        m.write(obj+0x500,0x211,10000,2,500,300,int(right))
        for i,(x,y,team) in enumerate([(600,260,2),(500,330,1),(425,235,1),(625,385,1)]):
            m.write(actors[i],table);m.write(actors[i]+0x500,0x111,11+i,team,x,y)
        for count in range(5):
            m.write(world+0x90,array,array+4*count)
            for mask in range(16):
                previous=[i for i in range(4) if mask>>i&1]
                for j,i in enumerate(previous):m.write(seen+8*j,0x111,11+i)
                m.write(obj+0x3020,seen+len(previous)*8)
                events.clear();m.cpu.mem_write(ptl,bytes(103))
                m.call(0x872060,obj,0)
                rows.append(dict(right=right,count=count,previous=previous,events=events.copy()))
    return rows


def meteor_chain():
    """原6C3FD0、6C4130、6C2370和6C1360。替换粒子、时钟、受控端及工厂出口，保留分支与实参。"""
    from unicorn.x86_const import UC_X86_REG_EIP
    m=OriginalGameWindows()
    table,obj,particle,body=(m.manager+n for n in (0,0x1000,0x3000,0x4000))
    m.write(obj,table);m.write(obj+0xd8,body);m.write(particle,table)
    fields={0x174:0,0x68:1,0x98:400,0x9c:300,0xa0:0,0x1d0:2,0xcc:1,0x240:0}
    calls={0x4fab70:('summon',16),0x548e20:('shake',2),0xbc3bf0:('timer',2)}
    for slot,name,n in ((0x118,'sound',4),(0x170,'destroy',1),(0x2cc,'create',13),
                         (0x28,'anchor',3),(0x5c,'particle',1),(0x1d8,'int',1)):
        address=m.stop+slot*4
        m.write(table+slot,address)
        calls[address]=(name,n)
    for slot in fields:
        address=m.stop+slot*4
        m.write(table+slot,address)
        calls[address]=(slot,0)
    m.write(table+0x2cc,0x4fa8f0)
    calls.pop(m.stop+0x2cc*4)
    calls[0x4fa3a0]=('stationary',0)
    for address,name in ((0x4a8e70,'control'),(0x402180,'interval'),(0xbc3b90,'elapsed'),(0x92b830,'random')):
        calls[address]=(name,0)
    for address,(_,n) in calls.items():
        m.cpu.mem_write(address,bytes([0xc2,n*4,0]))
    for address,code in ((0x4aae90,'c3'),(0xbc3c70,'c3'),(0x520160,'c21400')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    events=[]
    def record(cpu,pc,size,data):
        """只在原函数调用外部接口时给出固定观察输入；返回栈由对应原签名决定。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        name,n=calls[pc]
        args=[m.read(sp+4+4*i) for i in range(n)]
        if name=='stationary':
            assert m.read(sp+4)==obj
            events.append([name,*[m.read(sp+8+i*4) for i in range(11)]])
            value=1
        elif name=='int':
            value={1:2000,2:20}[args[0]]
        elif name=='particle':
            m.write(args[0],0,0,0,0);value=args[0]
        elif name=='random':
            value=sample
        elif name in fields:
            value=fields[name]
        else:
            value=0
            events.append([name,*args])
        cpu.reg_write(UC_X86_REG_EAX,value)
    for pc in calls:m.cpu.hook_add(UC_HOOK_CODE,record,begin=pc,end=pc)
    rows=[]
    def run(entry,**inputs):
        """保留原始无符号栈字、边界值及控制席和注销位。"""
        events.clear()
        m.write(obj+0x1bc,dead)
        m.call(entry,obj,0,0,0,0,0)
        assert m.cpu.reg_read(UC_X86_REG_EIP)==m.stop
        rows.append(dict(entry=f'{entry:X}',dead=dead,controller=controller,**inputs,events=events.copy(),remaining=m.read(obj+0x888)))
    for controller in (0,1):
        fields.update(control=controller,interval=2000)
        for dead in (0,1):
            for count in (0,1,8):
                for elapsed in (1999,2000,2001):
                    fields['elapsed']=elapsed
                    m.write(obj+0x888,count)
                    run(0x6c2370,count=count,elapsed=elapsed)
            m.write(obj+0x888,0)
            for hp in (0,1,0xffffffff):
                fields[0x240]=hp
                run(0x6c1360,hp=hp)
            for height in (0,30,31,400):
                fields[0xa0]=height
                m.write(obj+0x1d8,30500)
                for level in (0xffffffff,9):
                    m.write(obj+0x87c,1,level,particle)
                    run(0x6c3fd0,z=height,override=level)
            m.write(obj+0x1d8,30501)
            for right in (0,1):
                fields[0xcc]=right
                for finished in (False,True):
                    m.write(body+0x168,0x20 if finished else 0)
                    for sample in (0,1,2,3,99,150):
                        for started in (0,1):
                            fields[0xa0]=17 if sample==150 else 0
                            m.write(obj+0x87c,started,1,1,0,particle,particle,particle)
                            run(0x6c4130,sample=sample,started=started,finished=finished,right=right,z=fields[0xa0])
            fields[0xa0]=0
    return rows


def revenge_attacks():
    """执行946C70→6C1FD0。保留附加遍历、+1A0、时间、STUCK、坐标和4FA3A0参数。"""
    from unicorn.x86_const import UC_X86_REG_ECX,UC_X86_REG_EIP
    m=OriginalGameWindows()
    tab,append,owner,victim,group,vec,contact=(m.manager+i*4096 for i in range(7))
    m.write(group+4,vec,vec+4);m.write(vec,append)
    m.write(append,tab,owner);m.write(owner,tab);m.write(victim,tab)
    m.write(tab+0x3c,0x6c1fd0);m.write(tab+0x1a0,0x408fe0)
    for slot,value in [(0x98,371),(0x9c,278),(0xa0,14),(0xf0,81)]:
        address=m.stop+slot*4;m.write(tab+slot,address)
        m.cpu.mem_write(address,b'\xb8'+value.to_bytes(4,'little')+b'\xc3')
    preview=m.stop+0x900
    m.write(tab+0x314,preview);m.write(tab+0x68,m.stop+0x920)
    events=[]
    def tap(cpu,pc,size,data):
        """替换伤害计算、坐标容器和网络接口，保留附加调度器传入的双方地址。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        receiver=cpu.reg_read(UC_X86_REG_ECX)
        if pc==preview:
            assert receiver==victim and m.read(sp+16)==owner and m.read(sp+20)==contact
            events.append(['preview',m.read(sp+12),m.read(sp+24)])
        elif pc==0x404540:
            import struct
            events.append(['float',int(struct.unpack('<f',bytes(cpu.mem_read(m.read(sp+4),4)))[0])])
        elif pc==0x6be920:
            assert m.read(sp+8)==victim
            events.append(['reaction',m.read(sp+16)])
            m.write(m.read(sp+4),18)
        elif pc==0x4fa3a0:
            assert m.read(sp+4)==owner
            events.append(['stationary',*[m.read(sp+4+i*4) for i in range(1,10)]])
        elif pc==0x4a8e70:
            events.append(['control',receiver==owner])
            cpu.reg_write(UC_X86_REG_EAX,controller)
        elif pc==m.stop+0x920:cpu.reg_write(UC_X86_REG_EAX,active)
        elif pc==0xbc3b90:cpu.reg_write(UC_X86_REG_EAX,elapsed)
    for pc,code in [(preview,'b87b000000c21800'),(0x404540,'c20400'),(0x6be920,'b800000000c3'),
                    (0x4fa3a0,'c3'),(0x4a8e70,'c3'),(0xbc3b90,'c3'),(m.stop+0x920,'c3')]:
        m.cpu.mem_write(pc,bytes.fromhex(code))
        m.cpu.hook_add(UC_HOOK_CODE,tap,begin=pc,end=pc)
    for pc in (0x46ff00,0x470250):m.cpu.mem_write(pc,b'\xc3')
    rows=[]
    for controller in (0,1):
        for active in (0,1):
            for stuck in (0,1):
                for index in (1050,61425,1051):
                    m.write(victim+0x1d8,index)
                    for elapsed in (1000,1001,2000,2001):
                        m.write(append+0xa0,0 if elapsed<=1001 else 1000)
                        events.clear()
                        m.call(0x946c70,group,owner,victim,contact,stuck)
                        assert m.cpu.reg_read(UC_X86_REG_EIP)==m.stop
                        rows.append(dict(active=active,controller=controller,stuck=stuck,index=index,
                            elapsed=elapsed,events=events.copy(),last=m.read(append+0xa0)))
    return rows


def frenzy_drawing():
    """执行完整826E00与原BC7400，在基类绘制、主动画查询、对象时钟和AD7F30取参处隔离外设。"""
    m = OriginalGameWindows()
    obj, table, animation = m.manager, m.manager + 0x4000, m.manager + 0x6000
    m.write(obj, table)
    m.write(obj + 0xd8, animation)
    m.write(table + 0x100, m.stop + 16)
    m.write(obj + 0x30ac, 3000)
    events = []
    rows = []

    def capture(cpu, pc, size, data):
        """只记录绘制顺序和实参，颜色与透明度由原指令计算。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if pc == 0xbc3b90:
            cpu.reg_write(UC_X86_REG_EAX, 3000 + age)
        elif pc == m.stop + 16:
            cpu.reg_write(UC_X86_REG_EAX, animation if present else 0)
        elif pc == 0x826cd0:
            events.append(['base', m.read(sp + 4)])
        elif pc == 0xad7f30:
            events.append(['color'] + [m.read(sp + i * 4) for i in range(1, 8)])

    for address, count in ((0x826cd0, 16), (0xad7f30, 28), (0xbc3b90, 0), (m.stop + 16, 0)):
        m.cpu.mem_write(address, bytes((0xc2, count, 0)))
        m.cpu.hook_add(UC_HOOK_CODE, capture, begin=address, end=address)
    for mode in (4, 7, 25):
        m.write(obj + 0x22dc, mode)
        for layer in (0, 1):
            for present in (False, True):
                for age in (0, 1, 173, 350, 699, 700, 701):
                    events.clear()
                    m.call(0x826e00, obj, layer, 0, 0, 0)
                    rows.append(dict(mode=mode, layer=layer, present=present, age=age, events=events.copy()))
    return rows


def cooldown_after_mode_change():
    """原 50D820 至 50D911 遍历一个实际关闭的攻击槽。仅将 BC3B90/BC3C70 作为时钟边界。"""
    from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_EBX
    m = OriginalGameWindows()
    obj, manager, pool_a, pool_b, attacks, timers, cooldown, active = (
        m.manager + n for n in (0, 0x6000, 0x7000, 0x8000, 0x9000, 0xa000, 0xb000, 0xc000))
    m.write(0x1298BC8, manager)
    m.write(0x1298BCC, 0x13579246)
    m.write(manager + 0x44, pool_a, pool_b)
    m.write(obj + 0x2610, attacks)
    m.write(attacks + 4, 0)
    m.write(obj + 0x2c3c, timers, timers + 0x30)
    m.write(obj + 0x2bc8, cooldown)
    m.write(obj + 0x2c58, active)
    m.cpu.mem_write(0xbc3c70, b'\xc3')
    m.cpu.mem_write(0xbc3b90, b'\x8b\x01\xc3')
    rows = []
    for limit in (-1, 0, 2000):
        for elapsed in (0, 1, 1999, 2000, 2001, 2099):
            for pool in (pool_a, pool_b):
                m.write(pool, pool ^ 0x13579246)
            m.write(active, int(elapsed != 0))
            m.write(cooldown, limit)
            m.write(timers, elapsed)
            for reg, value in ((UC_X86_REG_ESP, m.stack-0x200), (UC_X86_REG_EBP, m.stack),
                               (UC_X86_REG_ESI, obj), (UC_X86_REG_EDI, 0), (UC_X86_REG_EBX, 0)):
                m.cpu.reg_write(reg, value)
            m.write(m.stack-12, 0)
            m.cpu.emu_start(0x50d820, 0x50d911, count=1000)
            values = [m.read(pool) ^ pool ^ 0x13579246 for pool in (pool_a, pool_b)]
            assert values[0] == values[1]
            rows.append(dict(limit=limit, elapsed=elapsed, enabled=values[0], active=m.read(active)))
    return rows
