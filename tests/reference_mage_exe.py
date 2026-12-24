"""固定 Citris-60 EXE 的法师施放、粉末和独立动作原指令证据。"""
from pathlib import Path
import struct
import re

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP,
    UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI,
    UC_X86_REG_ESI, UC_X86_REG_ESP)

from reference_game_windows_exe import OriginalGameWindows
from reference_pvf import Archive


SPELLS = {11: 'magicmissile', 15: 'launchjol', 17: 'launchfluorescent',
          27: 'halloweenbuster', 43: 'provocationdoll', 57: 'flamestrike',
          100: 'enhancedmagicmissile'}


def static_columns(archive, path):
    """地下城块存在时优先取该块，否则取原通用静态列。"""
    raw = archive.read(path).decode('cp949')
    block = re.search(r'\[dungeon\](.*?)\[/dungeon\]', raw, re.S)
    if block:
        raw = block[1]
    block = re.search(r'\[static data\](.*?)\[/static data\]', raw, re.S)
    return [] if block is None else list(map(int, block[1].split()))


def level_columns(archive,path,level):
    """按原首项列宽定位 SKL 等级行，不把通用块误当成缺省零值。"""
    raw=archive.read(path).decode('cp949')
    block=re.search(r'\[dungeon\](.*?)\[/dungeon\]',raw,re.S)
    if block:raw=block[1]
    block=re.search(r'\[level info\](.*?)\[/level info\]',raw,re.S)
    values=list(map(int,block[1].split()));width=values.pop(0)
    return values[(level-1)*width:level*width]


def casting_arguments():
    """执行 7407DD…740CB5 的真实参数生产，查询边界只提供同版 SKL 原列。"""
    m = OriginalGameWindows()
    table, actor, skill, index, mastery = (m.manager + n for n in (0, 0x1000, 0x6000, 0x7000, 0x8000))
    m.write(actor, table)
    for offset, stub, code in ((0x6A0, 0x100, 'c20400'),
                               (0x670, 0x200, 'c20400'),
                               (0x2A0, 0x300, 'c21400')):
        m.write(table + offset, m.stop + stub)
        m.cpu.mem_write(m.stop + stub, bytes.fromhex(code))
    for address, code in ((0x402180, '8b01c3'), (0x562520, 'c20800'),
                          (0x562570, 'c20800')):
        m.cpu.mem_write(address, bytes.fromhex(code))
    outputs = []

    def boundary(cpu, address, size, user):
        """记录原状态向量，不替换向量追加、分支、乘除和阶段选择。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == m.stop + 0x100:
            cpu.reg_write(UC_X86_REG_EAX, mastery if m.read(sp + 4) == 42 else skill)
        elif address == m.stop + 0x200:
            cpu.reg_write(UC_X86_REG_EAX, 0 if m.read(sp + 4) == 93 else level)
        elif address == 0x562520:
            cpu.reg_write(UC_X86_REG_EAX, prepare)
        elif address == 0x562570:
            columns = mastery_static if cpu.reg_read(UC_X86_REG_ECX) == mastery else static
            cpu.reg_write(UC_X86_REG_EAX, columns[m.read(sp + 4)])
        elif address == m.stop + 0x300:
            vector = m.read(sp + 8)
            start, end = m.read(vector + 4), m.read(vector + 8)
            arguments = list(struct.unpack('<' + 'i' * ((end - start) // 4), cpu.mem_read(start, end - start)))
            outputs.append(dict(state=m.read(sp + 4), arguments=arguments,
                                priority=m.read(sp + 12), force=m.read(sp + 16), diagnostic=m.read(sp + 20)))

    m.cpu.hook_add(UC_HOOK_CODE, boundary)
    archive = Archive.open(Path(__file__).resolve().parents[1] / 'dnf-client/Script.pvf')
    mastery_static = static_columns(archive, 'skill/mage/launchjolonjump.skl')
    rows = []
    for selected, path in SPELLS.items():
        static = static_columns(archive, f'skill/mage/{path}.skl')
        for level in (1, 10):
            for prepare in (0, 431):
                for state in (0, 6):
                    outputs.clear()
                    m.write(actor + 0x1E20, state)
                    m.write(index, selected)
                    m.cpu.mem_write(m.stack - 0x2000, bytes(0x2000))
                    for register, value in ((UC_X86_REG_ESI, actor), (UC_X86_REG_EBX, index),
                            (UC_X86_REG_EBP, m.stack - 0x100), (UC_X86_REG_ESP, m.stack - 0x1000)):
                        m.cpu.reg_write(register, value)
                    m.write(m.stack - 0x100 - 0x3C, index)
                    m.cpu.emu_start(0x7407DD, 0x740CB5, count=10000)
                    assert len(outputs) == 1
                    rows.append(dict(skill=selected, level=level, prepare=prepare,
                                     state=state, static=static, output=outputs[0]))
    return rows


def charge_update():
    """执行 73ABBA…73AE36，验证松键、满蓄不强制出手和两阶段动画/颜色门。"""
    m=OriginalGameWindows()
    table,actor,keys,ktable=(m.manager+n for n in (0,0x1000,0x6000,0x7000))
    m.write(actor,table);m.write(keys,ktable)
    for receiver,offset,stub,code in ((table,0x75C,0x100,'c3'),
            (ktable,0x38,0x200,'c20400'),(table,0x2A0,0x300,'c21400')):
        m.write(receiver+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x402180,'8b01c3'),(0x404540,'8b4424048b108911c20400'),
            (0xBC3B90,'c3'),(0x4A8E70,'c3'),(0x72B8B0,'b803000000c3'),
            (0x4DFD50,'c21000'),(0x4A4B30,'c20800')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    outputs=[]

    def boundary(cpu,address,size,user):
        """输入仅提供控制权、时钟和按键，原比较、累计与颜色插值仍由 EXE 执行。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x100:cpu.reg_write(UC_X86_REG_EAX,keys)
        elif address==m.stop+0x200:cpu.reg_write(UC_X86_REG_EAX,int(held))
        elif address==0xBC3B90:cpu.reg_write(UC_X86_REG_EAX,now)
        elif address==0x4A8E70:cpu.reg_write(UC_X86_REG_EAX,int(controls))
        elif address==m.stop+0x300:
            vector=m.read(sp+8);start,end=m.read(vector+4),m.read(vector+8)
            outputs.append(dict(kind='state',state=m.read(sp+4),arguments=list(struct.unpack('<'+'i'*((end-start)//4),cpu.mem_read(start,end-start)))))
        elif address in (0x4DFD50,0x4A4B30):
            outputs.append(dict(kind='effect' if address==0x4DFD50 else 'color',
                                arguments=[m.read(sp+4+i*4) for i in range(4 if address==0x4DFD50 else 2)]))

    m.cpu.hook_add(UC_HOOK_CODE,boundary)
    rows=[]
    for controls in (False,True):
        for held in (False,True):
            for paused in (False,True):
                for phase in (0,1,2):
                    for now in (499,500,501,1499,1500,1699,1700,1750):
                        outputs.clear();m.write(actor+0x3920,17);m.write(actor+0x3928,500)
                        m.write(actor+0x3930,1000);m.write(actor+0x3938,phase)
                        m.write(actor+0x484,10 if paused else -1);m.write(actor+0x15C,60)
                        m.cpu.mem_write(m.stack-0x2000,bytes(0x2000))
                        for register,value in ((UC_X86_REG_ESI,actor),(UC_X86_REG_EBP,m.stack-0x100),
                                (UC_X86_REG_ESP,m.stack-0x1000)):
                            m.cpu.reg_write(register,value)
                        m.cpu.emu_start(0x73ABBA,0x73AE36,count=10000)
                        rows.append(dict(controls=controls,held=held,paused=paused,phase=phase,now=now,
                            next_phase=m.read(actor+0x3938),outputs=list(outputs)))
    return rows


def powder_buff():
    """执行原 737EF9…738154，捕获持续时间修正、两阶段颜色及 appendage 挂接实参。"""
    m=OriginalGameWindows()
    table,actor,appendage,atable,info,skill,friendly=(m.manager+n for n in (0,0x1000,0x6000,0x7000,0x8000,0x9000,0xA000))
    m.write(actor,table);m.write(appendage,atable);m.write(actor+0x3450,appendage)
    for receiver,offset,stub,code in ((table,0x670,0x100,'c20400'),(table,0x6A0,0x200,'c20400'),
            (atable,0x58,0x300,'c3'),(atable,0x50,0x400,'c21c00')):
        m.write(receiver+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x402180,'8b01c3'),(0x404540,'8b4424048b108911c20400'),
            (0x40FF90,'8b4424048b100111c20400'),(0x562690,'c22000'),(0x72E130,'c20400')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    outputs=[]

    def boundary(cpu,address,size,user):
        """等级列只从原 PVF 返回，EXE 自行选择友好技能、相加并写入颜色数据。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x100:cpu.reg_write(UC_X86_REG_EAX,friendly_level)
        elif address==m.stop+0x200:cpu.reg_write(UC_X86_REG_EAX,friendly)
        elif address==m.stop+0x300:cpu.reg_write(UC_X86_REG_EAX,info)
        elif address==0x562690:
            values=friendly_values if cpu.reg_read(UC_X86_REG_ECX)==friendly else skill_values
            cpu.reg_write(UC_X86_REG_EAX,values[m.read(sp+4)])
        elif address==m.stop+0x400:outputs.append([m.read(sp+4+i*4) for i in range(7)])

    m.cpu.hook_add(UC_HOOK_CODE,boundary)
    archive=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf')
    rows=[]
    for selected,path,friend in ((89,'chillingpowder','friendlyjackfrost'),(90,'deathpowder','friendlyblackcat')):
        for level in (1,15,20):
            skill_values=level_columns(archive,f'skill/mage/{path}.skl',level)
            for friendly_level in (0,1,10):
                friendly_values=level_columns(archive,f'skill/mage/{friend}.skl',max(1,friendly_level))
                outputs.clear();m.cpu.mem_write(appendage+0x70,bytes(0x34))
                m.cpu.mem_write(m.stack-0x2000,bytes(0x2000))
                for register,value in ((UC_X86_REG_ESI,actor),(UC_X86_REG_EDI,skill),(UC_X86_REG_EBX,level),
                        (UC_X86_REG_EBP,m.stack-0x100),(UC_X86_REG_ESP,m.stack-0x1000)):
                    m.cpu.reg_write(register,value)
                m.write(m.stack-0x100+8,selected)
                m.cpu.emu_start(0x737EF9,0x738154,count=10000)
                assert len(outputs)==1
                outputs[0][:2]=[0,0]
                rows.append(dict(skill=selected,level=level,friendly=friendly_level,duration=m.read(info+0x3C),
                    fields=[m.read(appendage+0x70+i*4) for i in range(13)],attach=outputs[0]))
    return rows


def powder_attack():
    """完整执行原 7342B0，保留保护浮点相加、百分比归一、元素树和异常参数向量。"""
    from reference_attack_info_exe import OriginalAttackInfo
    m=OriginalAttackInfo()
    app,atable=0x20C7800,0x20D2000
    for receiver,offset,stub,code in ((m.actor_table,0x6A0,0xE80,'c20400'),
            (m.actor_table,0x670,0xEC0,'c20400'),(m.actor_table,0x644,0xF00,'c3'),
            (m.actor_table,0x1DC,0xF40,'33c0c3'),(atable,0x68,0xF80,'b801000000c3')):
        m.write_i(receiver+offset,m.code+stub);m.cpu.mem_write(m.code+stub,bytes.fromhex(code))
    for address,code in ((0x562760,'c21800'),(0x562690,'c22000'),(0x562570,'c20800')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    queries=[]

    def boundary(cpu,address,size,user):
        """仅替代技能资料读取；实际安装位置、数据类型及原加值/乘值操作不替换。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.code+0xE80:cpu.reg_write(UC_X86_REG_EAX,m.skill)
        elif address==m.code+0xEC0:cpu.reg_write(UC_X86_REG_EAX,level)
        elif address==m.code+0xF00:cpu.reg_write(UC_X86_REG_EAX,weapon)
        elif address in (0x562760,0x562690,0x562570):
            column=m.read_i(sp+4);queries.append([hex(address),column])
            cpu.reg_write(UC_X86_REG_EAX,(static if address==0x562570 else values)[column])

    m.cpu.hook_add(UC_HOOK_CODE,boundary)
    archive=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf')
    rows=[]
    for selected,path in ((89,'chillingpowder'),(90,'deathpowder')):
        static=static_columns(archive,f'skill/mage/{path}.skl')
        for level in (1,15,20):
            values=level_columns(archive,f'skill/mage/{path}.skl',level)
            for state,index in ((8,0),(8,1),(8,2),(7,0),(7,1),(12,0),(23,0),(22,0)):
                for bonus in (0,250):
                    weapon=4;m.install([]);m.write_i(app,atable);m.write_i(m.actor+0x3450,app);m.write_i(m.actor+0x3454,selected)
                    m.protect(m.attack,struct.unpack('<I',struct.pack('<f',100.))[0]);m.protect(m.attack+0x10,bonus)
                    queries.clear();result=m.call(0x7342B0,[m.attack,state,index],m.actor)
                    snapshot=m.snapshot();assert result==selected and queries
                    rows.append(dict(skill=selected,level=level,state=state,index=index,bonus=bonus,
                        queries=list(queries),attack=snapshot))
    return rows


def repeat_input():
    """完整执行原 4E4970 的 deque 淘汰、初期每秒换算和实际 C5C294 调用。"""
    m=OriginalGameWindows()
    actor,blocks,values,save,output=(m.manager+n for n in (0x1000,0x7000,0x8000,0xA000,0xB000))
    m.cpu.mem_write(0xBC3B90,b'\xc3')
    # 原浮点结果先保留一份，再经原 C5C294 转换；此返回壳不代替任何计算。
    code=b'\xd9\xc0\xdd\x1d'+struct.pack('<I',output)
    code+=b'\xe8'+struct.pack('<i',0xC5C294-(save+len(code)+5))
    code+=b'\xa3'+struct.pack('<I',output+8)+b'\xe9'
    code+=struct.pack('<i',m.stop-(save+len(code)+4))
    m.cpu.mem_write(save,code)
    m.cpu.hook_add(UC_HOOK_CODE,lambda cpu,address,size,user:cpu.reg_write(UC_X86_REG_EAX,now),begin=0xBC3B90,end=0xBC3B90)
    rows=[]
    for presses in ([],[0],[0,250,500,750],[0,500,1000],[10,20,30,40,50,60,70,80,90,100]):
        for now in (0,1,500,999,1000,1001,1499,1500,1501,2000):
            m.write(actor+0x2F04,1,blocks,len(presses),0,0)
            m.write(blocks,values);m.write(values,*presses)
            m.write(m.stack,save)
            m.cpu.reg_write(UC_X86_REG_ESP,m.stack);m.cpu.reg_write(UC_X86_REG_ECX,actor)
            m.cpu.emu_start(0x4E4970,m.stop,count=10000)
            raw=struct.unpack('<i',m.cpu.mem_read(output+8,4))[0]
            rows.append(dict(presses=presses,now=now,integer=raw,count=m.read(actor+0x2F0C)))
    assert any(row['integer']>0 for row in rows)
    return rows


def thrust_parameters():
    """执行原 744B7F…744CB3 的真实 ATK、两轴零值和速度，保留原已有伤害倍率。"""
    m=OriginalGameWindows()
    table,actor,skill=(m.manager+n for n in (0,0x1000,0x6000))
    m.write(actor,table)
    for offset,stub,code in ((0x6A0,0x100,'c20400'),(0x670,0x200,'c20400'),
            (0x1A4,0x300,'c20400'),(0x1DC,0x400,'33c0c3'),(0x4B0,0x500,'c21800'),(0x4BC,0x600,'c21800')):
        m.write(table+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x402180,'8b01c3'),(0x404540,'8b4424048b108911c20400'),
            (0x40FF90,'8b4424048b100111c20400'),(0x537A00,'33c0c20400'),
            (0x562760,'c21800'),(0x562690,'c22000')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    outputs=[]

    def boundary(cpu,address,size,user):
        """资料边界只提供原 SKL 列，攻击安装与比例除法照原指令执行。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x100:cpu.reg_write(UC_X86_REG_EAX,skill)
        elif address==m.stop+0x200:cpu.reg_write(UC_X86_REG_EAX,level)
        elif address==m.stop+0x300:m.write(actor+0x244,bonus)
        elif address in (0x562760,0x562690):cpu.reg_write(UC_X86_REG_EAX,values[m.read(sp+4)])
        elif address in (m.stop+0x500,m.stop+0x600):outputs.append([m.read(sp+4+i*4) for i in range(6)])

    m.cpu.hook_add(UC_HOOK_CODE,boundary)
    archive=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf')
    rows=[]
    for level in (1,5,20):
        values=level_columns(archive,'skill/mage/thrust.skl',level)
        for bonus in (0,250):
            outputs.clear();m.cpu.mem_write(m.stack-0x2000,bytes(0x2000))
            for register,value in ((UC_X86_REG_ESI,actor),(UC_X86_REG_EBP,m.stack-0x100),(UC_X86_REG_ESP,m.stack-0x1000)):
                m.cpu.reg_write(register,value)
            m.cpu.emu_start(0x744B7F,0x744CB3,count=10000)
            assert len(outputs)==3
            rows.append(dict(level=level,bonus=bonus,damage=struct.unpack('<f',m.cpu.mem_read(actor+0x234,4))[0],
                damage_bonus=struct.unpack('<i',m.cpu.mem_read(actor+0x244,4))[0],
                axes=outputs[:2],rates=outputs[2][:4],speed=struct.unpack('<f',struct.pack('<I',outputs[2][4]))[0]))
    return rows


def thrust_extent():
    """执行 744D92…744EAE 及真实 46EDF0/45E2F0/AD8030，区分装备层、动作和固定第五帧。"""
    m=OriginalGameWindows()
    table,actor,weapon,container=(m.manager+n for n in (0,0x1000,0x6000,0x7000))
    m.write(weapon,table);m.write(table+0x154,m.stop+0x100)
    m.cpu.mem_write(m.stop+0x100,b'\xb8'+struct.pack('<I',container)+b'\xc3')
    m.cpu.mem_write(0x4BE810,bytes.fromhex('c20800'))
    m.cpu.mem_write(0x72C2B0,b'\xc3');m.cpu.mem_write(0x438B60,bytes.fromhex('d901c3'))

    def boundary(cpu,address,size,user):
        """仅提供已核实的粉末类型，原层/动作/帧索引及所有大小比较不替换。"""
        cpu.reg_write(UC_X86_REG_EAX,90 if powder else 0xFFFFFFFF)

    m.cpu.hook_add(UC_HOOK_CODE,boundary,begin=0x72C2B0,end=0x72C2B0)

    def animation(frames):
        """创建原 ANI +60/+64 的 0x8C 帧记录和六个保护浮点坐标，getter 只读受控数据。"""
        ani=m.cursor;m.cursor+=0x200
        records=m.cursor;m.cursor+=len(frames)*0x8C
        m.write(ani+0x60,records,records+len(frames)*0x8C)
        for i,boxes in enumerate(frames):
            start=m.cursor;m.cursor+=len(boxes)*0x30
            m.write(records+i*0x8C+0x38,start,start+len(boxes)*0x30)
            for j,box in enumerate(boxes):
                m.cpu.mem_write(start+j*0x30,b''.join(struct.pack('<fI',value,0) for value in box))
        return ani

    rows=[]
    for has_weapon in (False,True):
        for count in (0,1,2):
            for body_extent in (0,180):
                for powder in (False,True):
                    m.cursor=0x2080000
                    body=[[[0,0,0,900,1,1]],[],[],[],[],[[0,0,0,body_extent,1,1]],[],[]]
                    weapons=[[[[0,0,0,999,1,1]],[],[],[],[],[[20+i*50,0,0,80,1,1]],[],[]] for i in range(count)]
                    m.write(actor+0xD8,animation(body));m.write(actor+0x1DD4,weapon if has_weapon else 0)
                    layers=m.cursor;m.cursor+=count*0x8C
                    m.write(container+4,layers,layers+count*0x8C)
                    for i,frames in enumerate(weapons):
                        ani=animation(frames);motions=m.cursor;m.cursor+=30*4
                        m.write(motions,*([ani]*30));m.write(layers+i*0x8C+0x3C,motions,motions+30*4)
                    m.cpu.mem_write(m.stack-0x2000,bytes(0x2000))
                    for register,value in ((UC_X86_REG_ESI,actor),(UC_X86_REG_EBP,m.stack-0x100),(UC_X86_REG_ESP,m.stack-0x1000)):
                        m.cpu.reg_write(register,value)
                    m.cpu.emu_start(0x744D92,0x744EAE,count=10000)
                    rows.append(dict(weapon=has_weapon,powder=powder,body=body,weapons=weapons,
                        maximum=m.read(m.stack-0x100-0x2C)))
    assert any(row['maximum']>0 for row in rows)
    assert all(row['maximum']<900 for row in rows)
    return rows


def enhanced_producer():
    """执行原 752A02…752C74 与真实 WORD/f32/BYTE 追加器，随机档位作为上游边界输入。"""
    m=OriginalGameWindows()
    table,actor,skill,friendly,buffer=(m.manager+n for n in (0,0x1000,0x6000,0x7000,0x8000))
    m.write(actor,table);m.write(0xFC5CAC,1024,buffer,0)
    for offset,stub,code in ((0x1DC,0x100,'33c0c3'),(0x670,0x200,'c20400'),
            (0x6A0,0x300,'c20400'),(0x2CC,0x400,'c23400')):
        m.write(table+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x733030,'c20400'),(0x562760,'c21800'),(0x562690,'c22000'),(0x562570,'c20800')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    outputs=[]

    def boundary(cpu,address,size,user):
        """参数读取保留实际级别和静态列，原参数顺序、短整数宽度及可选尾部全部执行机器码。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x733030:cpu.reg_write(UC_X86_REG_EAX,grade)
        elif address==m.stop+0x200:cpu.reg_write(UC_X86_REG_EAX,friendly_level if m.read(sp+4)==86 else level)
        elif address==m.stop+0x300:cpu.reg_write(UC_X86_REG_EAX,friendly if m.read(sp+4)==86 else skill)
        elif address in (0x562760,0x562690,0x562570):
            column=m.read(sp+4)
            selected=static if address==0x562570 else friendly_values if cpu.reg_read(UC_X86_REG_ECX)==friendly else values
            cpu.reg_write(UC_X86_REG_EAX,selected[column])
        elif address==m.stop+0x400:
            args=[m.read(sp+4+i*4) for i in range(13)]
            data=bytes(cpu.mem_read(args[10],args[9]));args[10]=0
            outputs.append(dict(arguments=args,data=data.hex()))

    m.cpu.hook_add(UC_HOOK_CODE,boundary)
    archive=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf')
    static=static_columns(archive,'skill/mage/enhancedmagicmissile.skl')
    rows=[]
    for level in (1,11):
        values=level_columns(archive,'skill/mage/enhancedmagicmissile.skl',level)
        for friendly_level in (0,8):
            friendly_values=level_columns(archive,'skill/mage/friendlyfluorescent.skl',max(1,friendly_level))
            for grade in (0,1,2):
                outputs.clear();m.cpu.mem_write(m.stack-0x2000,bytes(0x2000))
                for register,value in ((UC_X86_REG_ESI,actor),(UC_X86_REG_EDI,skill),(UC_X86_REG_EBX,level),
                        (UC_X86_REG_EBP,m.stack-0x100),(UC_X86_REG_ESP,m.stack-0x1000)):
                    m.cpu.reg_write(register,value)
                m.cpu.emu_start(0x752A02,0x752C74,count=10000)
                assert len(outputs)==1 and len(bytes.fromhex(outputs[0]['data']))==(52 if grade==2 else 39)
                rows.append(dict(level=level,friendly=friendly_level,grade=grade,output=outputs[0]))
    return rows


def warp_use():
    """执行73FC70..73FCA1及完整734690、4D12B0、4EE9E0；真实MP存储和两次提交均保留。"""
    from reference_skill_use_exe import OriginalSkillUse
    from test_character_skill_use import source as skill_use_source
    from reference_skill_exe import OriginalSkills
    from itertools import product
    m=OriginalSkillUse();outputs=[];visited=[]
    for offset,index,code in ((0x434,0,'33c0c20400'),(0x670,1,'c20400'),(0x668,2,'c20400'),
            (0xCC,3,'c3'),(0x98,4,'c3'),(0x9C,5,'c3'),(0xB8,6,'c20c00'),(0x2A0,7,'c21400')):
        at=m.code+0x9000+index*0x40;m.write_i(m.actor_table+offset,at);m.cpu.mem_write(at,bytes.fromhex(code))
    m.write_i(m.actor_table+0x78C,0x4D12B0)
    for address,code in ((0x545B50,'33c0c20400'),(0x4D0E50,'c20400'),(0x5619D0,'c20400'),(0x562570,'c20800'),(0x562690,'c22000')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    archive=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf')
    static=static_columns(archive,'skill/mage/warpondamage.skl');columns=level_columns(archive,'skill/mage/warpondamage.skl',10)
    raw=archive.read('skill/mage/warpondamage.skl').decode('cp949').split('[pvp]')[0]
    maximum=int(re.search(r'\[maximum level\]\s*(\d+)',raw)[1])
    endpoints=list(map(int,re.search(r'\[consume MP\]\s*([^\[]+)',raw)[1].split()))
    costs=OriginalSkills().level_table(dict(range=endpoints,maximum=maximum));cost=costs[9]
    def boundary(cpu,address,size,user):
        """技能数值、坐标和地图为查询边界；使用本体、保护MP、状态向量和求落点循环不替换。"""
        sp=cpu.reg_read(UC_X86_REG_ESP);argument=lambda i:m.read_i(sp+4+i*4)
        values={m.code+0x9040:10,m.code+0x90C0:int(right),m.code+0x9100:300,m.code+0x9140:230}
        if address in values:cpu.reg_write(UC_X86_REG_EAX,values[address])
        elif address==m.code+0x9080:cpu.reg_write(UC_X86_REG_EAX,direction[argument(0)])
        elif address==m.code+0x9180:
            x,y=argument(0),argument(1);visited.append([x,y]);cpu.reg_write(UC_X86_REG_EAX,int(blocked is None or x<=blocked))
        elif address==m.code+0x91C0:
            vector=argument(1);start,end=m.read_i(vector+4),m.read_i(vector+8)
            outputs.append(dict(state=argument(0),arguments=list(struct.unpack('<'+'i'*((end-start)//4),cpu.mem_read(start,end-start))),priority=argument(2)))
        elif address==0x562570:cpu.reg_write(UC_X86_REG_EAX,static[argument(0)])
        elif address==0x562690:cpu.reg_write(UC_X86_REG_EAX,columns[argument(0)])
    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for direction,right,blocked,initial_mp in product(((0,4),(1,4),(4,2),(4,3),(4,4),(1,3)),(False,True),(None,450),
            (0,cost-1,cost,cost*2-1,cost*2,1000)):
                case=skill_use_source();case['index']=3;case['skill']['level']=10;case['skill']['command_advantage']=False
                case['environment'].update(ai=True,local=False,job=3,costs=[cost,cost],requirements=[],event_slots=[],event_mp_delta=0,dead=False)
                case['skill']['data']['consume_mp']=costs
                case['state']['mp']['value']=1000;case['state']['has_inventory']=False
                m.run_use(case);m.protect(m.actor+0x1AEC,initial_mp);m.protect(m.actor+0x1E20,4);m.write_i(m.actor+0x3114,0x20B9000)
                m.calls.clear();m.cost_index=0;outputs.clear();visited.clear()
                for register,value in ((UC_X86_REG_ESI,m.actor),(UC_X86_REG_EBP,0x200E000),(UC_X86_REG_ESP,0x200D000)):
                    m.cpu.reg_write(register,value)
                m.cpu.emu_start(0x73FC70,0x73FCA1,count=1000000)
                mp=m.call(0x402180,[],receiver=m.actor+0x1AEC)
                peers=[c[1] for c in m.calls if c[0]=='peer']
                rows.append(dict(direction=direction,right=right,blocked=blocked,initial_mp=initial_mp,cost=cost,mp=mp,peers=peers,states=list(outputs),visited=list(visited)))
    assert any(r['states'] for r in rows) and any(len(r['peers'])==1 and not r['states'] for r in rows)
    return rows


def warp_cooldown():
    """两份19依次运行真实4E9CE0→72BCA0→4DB550→5635D0→5613A0，验证同帧起点和真实冷却字段。"""
    from reference_skill_exe import OriginalSkills
    from test_character_skills import skill_case
    m=OriginalSkills();archive=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf')
    raw=archive.read('skill/mage/warpondamage.skl').decode('cp949').split('[pvp]')[0]
    maximum=int(re.search(r'\[maximum level\]\s*(\d+)',raw)[1]);data=skill_case()['data']
    data.update(static_data=static_columns(archive,'skill/mage/warpondamage.skl'),
        level_info=list(map(list,zip(*(level_columns(archive,'skill/mage/warpondamage.skl',i) for i in range(1,maximum+1))))),consume_items=[],
        consume_mp=m.level_table(dict(range=list(map(int,re.search(r'\[consume MP\]\s*([^\[]+)',raw)[1].split())),maximum=maximum)),
        cool_time=m.level_table(dict(range=list(map(int,re.search(r'\[cool time\]\s*([^\[]+)',raw)[1].split())),maximum=maximum)))
    case=skill_case();case.update(index=3,level=10,data=data,reads=[],clocks=[],duration_ms=0)
    m.skill_case(case);m.protect(m.skill+0x20,maximum);m.protect(m.skill+0x200,1);m.write_i(m.actor+0x3000,1)
    m.cpu.mem_write(m.actor+0x1DB0,bytes(23*4))
    m.cpu.mem_write(0x4A8E70,bytes.fromhex('b801000000c3'));m.cpu.mem_write(0x4BBCA0,bytes.fromhex('c20400'))
    for offset,index,code in ((0x400,0,'33c0c3'),(0x23C,1,'33c0c3'),(0x6A0,2,'b8'+struct.pack('<I',m.skill).hex()+'c20400')):
        at=m.code+0x9000+index*0x40;m.write_i(m.actor_table+offset,at);m.cpu.mem_write(at,bytes.fromhex(code))
    m.write_i(m.actor_table+0x750,0x72BCA0);m.write_i(0x108C6BC,0x20B7000);m.write_i(0x20B702C,1)
    m.cpu.mem_write(0xC487D4,b'\xc3');m.cpu.mem_write(0xC5ABE3,b'\xc3')
    def allocation(cpu,address,size,user):
        """标准vector只替代CRT分配和释放，原回调中的组装、遍历及冷却字段均保持原指令。"""
        cpu.reg_write(UC_X86_REG_EAX,m.allocate(m.read_i(cpu.reg_read(UC_X86_REG_ESP)+4)))
    m.cpu.hook_add(UC_HOOK_CODE,allocation,begin=0xC487D4,end=0xC487D4)
    outputs=[]
    for now in (5000,5000):
        m.write_i(0x20C7020,now);m.call(0x4E9CE0,[3,10],receiver=m.actor)
        outputs.append(dict(duration=m.call(0x402180,[],receiver=m.skill+0x378),end=m.call(0x402180,[],receiver=m.skill+0x380)))
    assert outputs[0]==outputs[1] and outputs[0]['duration']>0
    return dict(outputs=outputs,scope='实际19角色回调至原Mage +750=72BCA0和冷却消费者；控制/死亡getter及空装备槽为输入边界。')


def skill_local_queue():
    """实际执行BDF380本机投递与BDF010收件，证明send本身不在原技能调用栈中回放19。"""
    m=OriginalGameWindows();manager,device,head,receiver,table,payload=(m.manager+n for n in (0,0x1000,0x2000,0x3000,0x4000,0x5000))
    m.write(manager+0x20,device,receiver,0);m.write(device+0x830,0);m.write(manager+0x34,head,0);m.write(head,head,head)
    m.write(receiver,table);m.write(table+4,m.stop+0x100);m.cpu.mem_write(m.stop+0x100,bytes.fromhex('c20c00'))
    m.cpu.mem_write(m.stop+0x200,bytes.fromhex('33c0c3'));m.write(0xD015F8,m.stop+0x200)
    body=bytes.fromhex('190211017b00c801030ae803000000');m.cpu.mem_write(payload,body);outputs=[]
    def boundary(cpu,address,size,user):
        """分配器仍只提供私有内存；应用回调仅记录收到的完整数据和原队列次序。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0xC487D4:m.cursor+=max(0,m.read(sp+4)-0x100)
        elif address==m.stop+0x100:
            outputs.append(bytes(cpu.mem_read(m.read(sp+8),m.read(sp+12))).hex())
    m.cpu.hook_add(UC_HOOK_CODE,boundary)
    m.call(0xBDF380,manager,payload,len(body),0,1,3)
    assert not outputs and m.read(manager+0x38)==1
    queued=m.read(manager+0x38)
    m.call(0xBDF010,manager)
    assert outputs==[body.hex()] and m.read(manager+0x38)==0
    return dict(entry='BDF380',pump='BDF010',queued_before_pump=queued,callbacks_before_pump=0,callbacks_after_pump=outputs,
        scope='真实本机队列插入/拷贝/移除；设备时钟、分配器和应用回调为边界，19角色消费者另验。')


def doll_aura_priority():
    """完整执行5D8360，附加信息和来源 getter 是边界，等级比较与空来源门保留原指令。"""
    m=OriginalGameWindows();table,aura,old,info,new_source,old_source=(m.manager+n for n in (0,0x1000,0x2000,0x3000,0x4000,0x5000))
    for obj in (old,new_source,old_source):m.write(obj,table)
    for offset,stub,code in ((0x58,0x100,'c3'),(0x1DC,0x200,'c3')):
        m.write(table+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.write(aura-0x6C,new_source)
    def boundary(cpu,address,size,user):
        """只提供原5D8360查询的两个来源等级，不用Python计算保留结果。"""
        if address==m.stop+0x100:cpu.reg_write(UC_X86_REG_EAX,info)
        elif address==m.stop+0x200:cpu.reg_write(UC_X86_REG_EAX,new_level if cpu.reg_read(UC_X86_REG_ECX)==new_source else old_level)
    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for present in (False,True):
        for new_level in (1,20,40):
            for old_level in (1,20,40):
                m.write(info+0x34,old_source if present else 0)
                rows.append(dict(present=present,new_level=new_level,old_level=old_level,keep=bool(m.call(0x5D8360,aura,old)&0xFF)))
    assert any(r['keep'] for r in rows) and any(not r['keep'] for r in rows)
    return rows


def doll_feedback():
    """完整执行7D49A0，三项真实ATK字段和STUCK门控制两份原声音，然后调用基类。"""
    m=OriginalGameWindows();table,obj,source,attack=(m.manager+n for n in (0,0x1000,0x5000,0x6000))
    for obj_at in (obj,source):m.write(obj_at,table)
    for offset,stub,code in ((0x1A8,0x100,'c3'),(0x118,0x200,'c21000')):
        m.write(table+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x402180,'8b01c3'),(0x438B60,'d901c3'),(0x50A220,'c20c00')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    outputs=[]
    def boundary(cpu,address,size,user):
        """记录原+118资源串和基类次序，不跳过任何伤害来源分支。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x100:cpu.reg_write(UC_X86_REG_EAX,attack)
        elif address==m.stop+0x200:
            pointer=m.read(sp+4);outputs.append(bytes(cpu.mem_read(pointer,64)).decode('utf-16le').split('\0')[0])
        elif address==0x50A220:outputs.append('base')
    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for stuck in (False,True):
        for weapon in (0,1):
            for damage in (0.,1.):
                for absolute in (0,1):
                    outputs.clear();m.write(attack+0x1C,weapon);m.write(attack+8,absolute);m.cpu.mem_write(attack,struct.pack('<f',damage))
                    m.call(0x7D49A0,obj,source,0,int(stuck))
                    rows.append(dict(stuck=stuck,weapon=bool(weapon),damage=damage,absolute=absolute,outputs=list(outputs)))
    assert any('SHU_DMG' in r['outputs'] for r in rows)
    return rows


def doll_target_enter():
    """执行5CD48E..5CD4D8的IRDMonster分支，图形构造和Fighter44分支明确不在本记录范围。"""
    m=OriginalGameWindows();table,target,appendage,source,protected=(m.manager+n for n in (0,0x1000,0x5000,0x6000,0x7000))
    m.write(target,table);m.write(appendage+0x38,source)
    for offset,stub,code in ((0x654,0x100,'c20400'),(0x5E0,0x200,'c3'),(0x618,0x300,'c20400')):
        m.write(table+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.cpu.mem_write(0x404540,b'\xc3');outputs=[]
    def boundary(cpu,address,size,user):
        """保护字段getter和原模式setter只记录参数；原块保留指针门与调用顺序。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x100:outputs.append(dict(kind='target',source=m.read(sp+4)==source))
        elif address==m.stop+0x200:
            value=m.read(m.read(sp+4));outputs.append(dict(kind='sight',value=value));cpu.reg_write(UC_X86_REG_EAX,protected)
        elif address==m.stop+0x300:outputs.append(dict(kind='mode',value=m.read(sp+4)))
    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for present in (False,True):
        for has_target in (False,True):
            outputs.clear();frame=m.stack-0x100
            m.write(frame-0x14,target if has_target else 0);m.write(frame-0x1C,source if present else 0);m.write(frame-0x10,appendage)
            m.cpu.reg_write(UC_X86_REG_EBP,frame);m.cpu.reg_write(UC_X86_REG_ESP,m.stack-0x1000)
            m.cpu.emu_start(0x5CD48E,0x5CD4D8,count=1000)
            rows.append(dict(source=present,target=has_target,outputs=list(outputs)))
    assert rows[-1]['outputs']==[dict(kind='target',source=True),dict(kind='sight',value=0),dict(kind='mode',value=9)]
    return rows


def doll_aura_defense():
    """从5D8A30完整入口执行到首次附加：原单精度保存、除以44ABC0目标倍率和截断均不替换。"""
    m=OriginalGameWindows();table,aura,target,appendage,scale_data=(m.manager+n for n in (0,0x1000,0x2000,0x3000,0x5000))
    m.write(target,table);m.write(appendage,table);m.write(table+0x50,m.stop+0x100)
    m.cpu.mem_write(m.stop+0x100,bytes.fromhex('c21c00'))
    for address,code in ((0x402180,'8b01c3'),(0x401E80,'c3'),(0x4770B0,'c21400')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    m.cpu.mem_write(0x44ABC0,b'\xd9\x05'+struct.pack('<I',scale_data)+b'\xc3');outputs=[]
    def boundary(cpu,address,size,user):
        """只替代分配和附加接口，原参数和受体身份由机器码直接产生。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address in (0x401E80,0x4770B0):
            if address==0x4770B0:outputs.append(dict(kind='change',type=m.read(sp+4),percent=m.read(sp+8),value=struct.unpack('<f',cpu.mem_read(sp+12,4))[0],tag=m.read(sp+20)))
            cpu.reg_write(UC_X86_REG_EAX,appendage)
        elif address==m.stop+0x100:outputs.append(dict(kind='attach',target=m.read(sp+4)==target,category=m.read(sp+20),duration=m.read(sp+24)))
    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for defense in (384,1096,2499,100000001):
        for scale in (0.5,1.,1.5):
            outputs.clear();m.write(aura+0xC,-defense);m.cpu.mem_write(scale_data,struct.pack('<f',scale))
            m.write(m.stack,m.stop,target);m.cpu.reg_write(UC_X86_REG_ESP,m.stack);m.cpu.reg_write(UC_X86_REG_ECX,aura)
            m.cpu.emu_start(0x5D8A30,0x5D8ACA,count=10000)
            rows.append(dict(defense=defense,scale=scale,outputs=list(outputs)))
    assert all(len(r['outputs'])==2 for r in rows)
    return rows


def doll_monster_init():
    """执行完整 7D4A30 的普通档位，观测来源43等级列、半径除二、附层与原标志变化。"""
    m=OriginalGameWindows();table,actor,parent,skill,ani=(m.manager+n for n in (0,0x1000,0x6000,0xA000,0xB000))
    m.write(actor,table);m.write(parent,table);m.write(actor+0x3014,3)
    for offset,stub,code in ((0x37C,0x100,'c3'),(0x6A0,0x200,'c20400'),(0x670,0x300,'c20400'),
            (0x3B0,0x400,'c20400'),(0x104,0x500,'c22800')):
        m.write(table+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x4A5FE0,'c20400'),(0xC5BA03,'c3'),(0x562690,'c22000'),(0xADE670,'c20400')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    outputs=[]

    def boundary(cpu,address,size,user):
        """保留普通档位的所有原分支，只提供源角色、同版技能行和已经装载的额外动画。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        values={m.stop+0x100:parent,0xC5BA03:parent,m.stop+0x200:skill,m.stop+0x300:level,m.stop+0x400:ani}
        if address in values:cpu.reg_write(UC_X86_REG_EAX,values[address])
        elif address==0x562690:cpu.reg_write(UC_X86_REG_EAX,columns[m.read(sp+4)])
        elif address==m.stop+0x500:outputs.append([m.read(sp+4+i*4) for i in range(10)])

    m.cpu.hook_add(UC_HOOK_CODE,boundary)
    archive=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf');rows=[]
    for level in (1,5,10):
        columns=level_columns(archive,'skill/mage/provocationdoll.skl',level)
        outputs.clear();m.write(actor+0x4A4,0xFFFFFFFF)
        m.call(0x7D4A30,actor,actor)
        rows.append(dict(level=level,lifetime=m.read(actor+0x3008),radius=m.read(actor+0x300C),defense=m.read(actor+0x3010),
            flags=m.read(actor+0x4A4),attached=[[v if v!=ani else 0 for v in row] for row in outputs]))
    assert all(r['attached'] for r in rows)
    return rows


def doll_landing():
    """执行完整 5F5F60，记录直接来源、落地门、原十六项召唤实参和七字节参数。"""
    m=OriginalGameWindows();table,obj,parent=(m.manager+n for n in (0,0x1000,0x6000))
    m.write(obj,table);m.write(parent,table);m.cpu.mem_write(0x4AAE90,b'\xc3');m.cpu.mem_write(0x4A8E70,b'\xc3')
    for offset,stub,code in ((0x198,0x100,'c3'),(0xA0,0x200,'c3'),(0xCC,0x300,'c3'),
            (0x98,0x400,'c3'),(0x9C,0x500,'c3'),(0x1D0,0x600,'c3'),(0x2DC,0x700,'c24000'),(0x170,0x800,'c20400')):
        m.write(table+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    outputs=[]

    def boundary(cpu,address,size,user):
        """原 getter 提供输入，落地分支、参数排列、构造七字节内容和移除次序都保留机器码。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        values={m.stop+0x100:parent if present else 0,m.stop+0x200:z,m.stop+0x300:int(right),
            m.stop+0x400:400,m.stop+0x500:230,m.stop+0x600:100,0x4A8E70:int(controls)}
        if address in values:cpu.reg_write(UC_X86_REG_EAX,values[address])
        elif address==m.stop+0x700:
            args=[m.read(sp+4+i*4) for i in range(16)]
            pointers=[i for i,v in enumerate(args) if m.stack-0x1000<=v<m.stack]
            assert len(pointers)==1,pointers
            at=pointers[0];data=bytes(cpu.mem_read(args[at],7));args[at]=0
            outputs.append(dict(kind='summon',arguments=args,parameter_index=at,data=data.hex()))
        elif address==m.stop+0x800:outputs.append(dict(kind='remove',flag=m.read(sp+4)))

    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for present in (False,True):
        for controls in (False,True):
            for z in (0,1):
                for right in (False,True):
                    outputs.clear();m.write(obj+0x53C,40);m.write(obj+0x87C,3);m.cpu.mem_write(obj+0x158,b'\x01')
                    m.call(0x5F5F60,obj)
                    rows.append(dict(source=present,controls=controls,z=z,right=right,outputs=list(outputs)))
    assert any(o['kind']=='summon' for r in rows for o in r['outputs'])
    return rows


def flame_producer():
    """执行 74F61C…74F6BF 与完整 4E48A0，区分 APC 当前目标和未选中时的原偏移。"""
    m=OriginalGameWindows();table,actor,target,skill=(m.manager+n for n in (0,0x1000,0x6000,0x7000))
    m.write(actor,table);m.write(target,table)
    for offset,stub,code in ((0x34,0x100,'b801000000c3'),(0xCC,0x200,'c3'),(0x98,0x300,'c3'),(0x9C,0x400,'c3'),(0x670,0x500,'c20400')):
        m.write(table+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x562570,'c20800'),(0x4CD6B0,'c3'),(0x4E47E0,'33c0c20400'),(0x4FA3A0,'c3')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    archive=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf')
    static=static_columns(archive,'skill/mage/flamestrike.skl');outputs=[]

    def boundary(cpu,address,size,user):
        """不替代目标辅助函数，角色和目标的原 getter 各自返回本帧坐标。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x200:cpu.reg_write(UC_X86_REG_EAX,int(right))
        elif address==m.stop+0x300:cpu.reg_write(UC_X86_REG_EAX,700 if cpu.reg_read(UC_X86_REG_ECX)==target else 300)
        elif address==m.stop+0x400:cpu.reg_write(UC_X86_REG_EAX,250 if cpu.reg_read(UC_X86_REG_ECX)==target else 230)
        elif address==m.stop+0x500:cpu.reg_write(UC_X86_REG_EAX,level)
        elif address==0x562570:cpu.reg_write(UC_X86_REG_EAX,static[m.read(sp+4)])
        elif address==0x4CD6B0:cpu.reg_write(UC_X86_REG_EAX,target if bound else 0)
        elif address==0x4FA3A0:
            args=[m.read(sp+4+i*4) for i in range(12)];args[0]=0;outputs.append(args)

    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for level in (1,5):
        for right in (False,True):
            for bound in (False,True):
                outputs.clear();m.cpu.mem_write(m.stack-0x2000,bytes(0x2000))
                for register,value in ((UC_X86_REG_ESI,actor),(UC_X86_REG_EDI,skill),(UC_X86_REG_EBP,m.stack-0x100),(UC_X86_REG_ESP,m.stack-0x1000)):
                    m.cpu.reg_write(register,value)
                m.cpu.emu_start(0x74F61C,0x74F6BF,count=10000)
                assert len(outputs)==1
                rows.append(dict(level=level,right=right,target=bound,arguments=outputs[0]))
    return rows


def pierce_loop():
    """执行 73FAC1…73FB1C 的两组真实整数插值，输入为原次数乘一千后的值。"""
    m=OriginalGameWindows();skill=m.manager
    m.cpu.mem_write(0x562570,bytes.fromhex('c20800'))
    archive=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf')
    static=static_columns(archive,'skill/mage/randompiercestrike.skl')

    def boundary(cpu,address,size,user):
        """只提供实际静态表，保留原栈上传入插值的次数、最大值与两端值。"""
        cpu.reg_write(UC_X86_REG_EAX,static[m.read(cpu.reg_read(UC_X86_REG_ESP)+4)])

    m.cpu.hook_add(UC_HOOK_CODE,boundary,begin=0x562570,end=0x562570);rows=[]
    for rate in [0,1,999,1000,2000,3999,4000,4001,6000,9999,10000]:
        m.cpu.mem_write(m.stack-0x2000,bytes(0x2000))
        for register,value in ((UC_X86_REG_EDI,skill),(UC_X86_REG_ESI,m.manager+0x1000),(UC_X86_REG_EAX,rate),
                (UC_X86_REG_EBP,m.stack-0x100),(UC_X86_REG_ESP,m.stack-0x1000)):
            m.cpu.reg_write(register,value)
        m.cpu.emu_start(0x73FAC1,0x73FB1C,count=10000)
        rows.append(dict(rate=rate,count=m.read(m.stack-0x100-0x1C),speed=m.read(m.stack-0x100-0x254)))
    return rows


def pierce_effect():
    """执行完整 7397B0 的 66 分派，观察历史重置、ANI 帧与速度、计数和发射标记。"""
    m=OriginalGameWindows();table,actor,ani,buffer=(m.manager+n for n in (0,0x1000,0x6000,0x7000))
    m.write(actor,table);m.write(actor+0xD8,ani);m.write(table+0x1AC,m.stop+0x100)
    m.cpu.mem_write(m.stop+0x100,b'\xc3');m.cpu.mem_write(0xAD9BC0,bytes.fromhex('c20400'));m.cpu.mem_write(0xADE170,bytes.fromhex('c20400'))
    outputs=[]

    def boundary(cpu,address,size,user):
        """动画消费者只记录调用，不替代原 66 分派、WORD 读取和计数写回。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x100:outputs.append(dict(kind='history'))
        elif address==0xAD9BC0:outputs.append(dict(kind='reset',clear_frame_marks=bool(m.read(sp+4))))
        elif address==0xADE170:outputs.append(dict(kind='speed',value=struct.unpack('<f',cpu.mem_read(sp+4,4))[0]))

    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for count in (1,3,6):
        for speed in (100,150,200):
            outputs.clear();m.write(actor+0x354C,count);m.write(actor+0x3550,0);m.write(buffer,speed)
            m.call(0x7397B0,actor,66,buffer,2)
            rows.append(dict(count=count,speed=speed,next_count=m.read(actor+0x354C),emit=bool(m.read(actor+0x3550)),outputs=list(outputs)))
    assert all(len(r['outputs'])==3 for r in rows)
    return rows


def halloween_producer():
    """执行 74F402…74F4DF 和完整 4FAA40，捕获预警位置、真实子物件位置及全部附加区。"""
    m=OriginalGameWindows()
    table,actor,skill,particle=(m.manager+n for n in (0,0x1000,0x6000,0x7000))
    m.write(actor,table)
    for offset,stub,code in ((0x2D4,0x100,'c20400'),(0xCC,0x200,'c3'),(0x98,0x300,'c3'),(0x9C,0x400,'c3'),(0xA0,0x500,'c3')):
        m.write(table+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.write(table+0x2D0,0x4FAA40)
    m.cpu.mem_write(0x562570,bytes.fromhex('c20800'));m.cpu.mem_write(0x4FA3A0,b'\xc3');outputs=[]
    raw=bytearray(103)
    struct.pack_into('<3H',raw,12,1,0,1)
    struct.pack_into('<12i',raw,18,500,1000,0,0,-400,-800,0,0,0,0,0,0)
    struct.pack_into('<H2i',raw,93,2,100,100)

    def boundary(cpu,address,size,user):
        """只提供角色坐标和原 PTL 模板，不替换 4FAA40 内的打包、长度或方向字段。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x100:cpu.reg_write(UC_X86_REG_EAX,particle)
        elif address==m.stop+0x200:cpu.reg_write(UC_X86_REG_EAX,int(right))
        elif address in (m.stop+0x300,m.stop+0x400,m.stop+0x500):
            cpu.reg_write(UC_X86_REG_EAX,[300,230,z][(address-m.stop-0x300)//0x100])
        elif address==0x562570:cpu.reg_write(UC_X86_REG_EAX,static[m.read(sp+4)])
        elif address==0x4FA3A0:
            args=[m.read(sp+4+i*4) for i in range(12)]
            payload=bytes(cpu.mem_read(args[9],args[8]));args[0]=args[9]=0
            outputs.append(dict(arguments=args,data=payload.hex()))

    m.cpu.hook_add(UC_HOOK_CODE,boundary)
    archive=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf')
    static=static_columns(archive,'skill/mage/halloweenbuster.skl');rows=[]
    for right in (False,True):
        for z in (0,37):
            for fraction in (0,500,1000):
                outputs.clear();m.cpu.mem_write(particle,bytes(raw));m.cpu.mem_write(m.stack-0x2000,bytes(0x2000));m.write(m.stack-0x100-0x28,fraction)
                for register,value in ((UC_X86_REG_ESI,actor),(UC_X86_REG_EDI,skill),(UC_X86_REG_EBX,16),
                        (UC_X86_REG_EBP,m.stack-0x100),(UC_X86_REG_ESP,m.stack-0x1000)):
                    m.cpu.reg_write(register,value)
                m.cpu.emu_start(0x74F402,0x74F4DF,count=10000)
                assert len(outputs)==1 and len(bytes.fromhex(outputs[0]['data']))==129
                rows.append(dict(right=right,z=z,fraction=fraction,output=outputs[0]))
    return rows


def jol_producer():
    """执行 74EBA9…74EC72 的真实创建序列，验证无外部 PTL 的六/十字节参数。"""
    m=OriginalGameWindows()
    table,actor,skill,mastery,buffer=(m.manager+n for n in (0,0x1000,0x6000,0x7000,0x8000))
    m.write(actor,table);m.write(0xFC5CAC,1024,buffer,0)
    for offset,stub,code in ((0x6A0,0x100,'c20400'),(0x670,0x200,'c20400'),(0x2CC,0x300,'c23400')):
        m.write(table+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.cpu.mem_write(0x562570,bytes.fromhex('c20800'));outputs=[]

    def boundary(cpu,address,size,user):
        """保留三种原数据追加器，只提供 SKL 静态列与已学等级。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x100:cpu.reg_write(UC_X86_REG_EAX,mastery)
        elif address==m.stop+0x200:cpu.reg_write(UC_X86_REG_EAX,level)
        elif address==0x562570:
            selected=mastery_static if cpu.reg_read(UC_X86_REG_ECX)==mastery else static
            cpu.reg_write(UC_X86_REG_EAX,selected[m.read(sp+4)])
        elif address==m.stop+0x300:
            args=[m.read(sp+4+i*4) for i in range(13)]
            data=bytes(cpu.mem_read(args[10],args[9]));args[10]=0
            outputs.append(dict(arguments=args,data=data.hex()))

    m.cpu.hook_add(UC_HOOK_CODE,boundary)
    archive=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf')
    static=static_columns(archive,'skill/mage/launchjol.skl');mastery_static=static_columns(archive,'skill/mage/launchjolonjump.skl');rows=[]
    for level in (1,20):
        for air in (False,True):
            for fraction in (0,500,1000):
                outputs.clear();m.cpu.mem_write(actor+0x3940,bytes([air]));m.cpu.mem_write(m.stack-0x2000,bytes(0x2000));m.write(m.stack-0x100-0x28,fraction)
                for register,value in ((UC_X86_REG_ESI,actor),(UC_X86_REG_EDI,skill),(UC_X86_REG_EBP,m.stack-0x100),(UC_X86_REG_ESP,m.stack-0x1000)):
                    m.cpu.reg_write(register,value)
                m.cpu.emu_start(0x74EBA9,0x74EC72,count=10000)
                assert len(outputs)==1 and outputs[0]['arguments'][2]==0
                rows.append(dict(level=level,air=air,fraction=fraction,output=outputs[0]))
    return rows


def fluorescent_producer():
    """执行 74EFA2…74F052，保留原整数插值、逐对象旋转和十三项创建实参。"""
    m=OriginalGameWindows()
    table,actor,skill,particle=(m.manager+n for n in (0,0x1000,0x6000,0x7000))
    m.write(actor,table)
    for offset,stub,code in ((0x2D4,0x100,'c20400'),(0x2CC,0x200,'c23400')):
        m.write(table+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.cpu.mem_write(0x562690,bytes.fromhex('c22000'));m.cpu.mem_write(0x562570,bytes.fromhex('c20800'))
    outputs=[]

    def boundary(cpu,address,size,user):
        """查询只提供同版资源列，发射次数、寿命和角度均由原指令决定。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x100:cpu.reg_write(UC_X86_REG_EAX,particle)
        elif address==0x562690:cpu.reg_write(UC_X86_REG_EAX,values[m.read(sp+4)])
        elif address==0x562570:cpu.reg_write(UC_X86_REG_EAX,static[m.read(sp+4)])
        elif address==m.stop+0x200:
            args=[m.read(sp+4+i*4) for i in range(13)]
            data=bytes(cpu.mem_read(args[10],args[9]));args[2]=args[10]=0
            outputs.append(dict(arguments=args,life=m.read(particle+0x59),yaw=m.read(particle+0x4C),data=data.hex()))

    m.cpu.hook_add(UC_HOOK_CODE,boundary)
    archive=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf')
    static=static_columns(archive,'skill/mage/launchfluorescent.skl');rows=[]
    for level in (1,18):
        values=level_columns(archive,'skill/mage/launchfluorescent.skl',level)
        for fraction in (0,1,500,999,1000):
            outputs.clear();m.cpu.mem_write(m.stack-0x2000,bytes(0x2000));m.write(m.stack-0x100-0x28,fraction)
            for register,value in ((UC_X86_REG_ESI,actor),(UC_X86_REG_EDI,skill),(UC_X86_REG_EBX,level),
                    (UC_X86_REG_EBP,m.stack-0x100),(UC_X86_REG_ESP,m.stack-0x1000)):
                m.cpu.reg_write(register,value)
            m.cpu.emu_start(0x74EFA2,0x74F052,count=10000)
            assert len(outputs)==static[1] and outputs
            rows.append(dict(level=level,fraction=fraction,outputs=list(outputs)))
    return rows


def experiment_grade():
    """执行完整 733030，保留原概率比较；只替代技能数据、映射查找和随机数边界。"""
    m=OriginalGameWindows()
    table,actor,skill,friendly,node,iterator=(m.manager+n for n in (0,0x1000,0x6000,0x7000,0x8000,0x9000))
    m.write(actor,table);m.write(actor+0x3978,node+0x100);m.write(node+0x10,86)
    for offset,stub,code in ((0x1DC,0x100,'33c0c3'),(0x670,0x200,'c20400'),(0x6A0,0x300,'c20400')):
        m.write(table+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x562570,'c20800'),(0x562690,'c22000'),(0x421300,'c20800'),(0x92B830,'c20400')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    archive=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf')
    static=static_columns(archive,'skill/mage/enhancedmagicmissile.skl')

    def boundary(cpu,address,size,user):
        """不替换随机档位函数自身，迭代器只给出原 753860 友好技能表的查找结果。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x200:
            selected=m.read(sp+4);cpu.reg_write(UC_X86_REG_EAX,0 if selected==110 else friend_level if selected==86 else 11)
        elif address==m.stop+0x300:cpu.reg_write(UC_X86_REG_EAX,friendly if m.read(sp+4)==86 else skill)
        elif address==0x562570:cpu.reg_write(UC_X86_REG_EAX,static[m.read(sp+4)])
        elif address==0x562690:cpu.reg_write(UC_X86_REG_EAX,friend_values[m.read(sp+4)])
        elif address==0x421300:
            m.write(iterator,node if friend_level else node+0x100);cpu.reg_write(UC_X86_REG_EAX,iterator)
        elif address==0x92B830:cpu.reg_write(UC_X86_REG_EAX,draw)

    m.cpu.hook_add(UC_HOOK_CODE,boundary)
    rows=[]
    for friend_level in (0,8):
        friend_values=level_columns(archive,'skill/mage/friendlyfluorescent.skl',max(1,friend_level))
        for draw in range(1000):
            result=m.call(0x733030,actor,100)
            rows.append(dict(friendly=friend_level,draw=draw,grade=result))
    assert {r['grade'] for r in rows}=={0,1,2}
    return rows


if __name__ == '__main__':
    import json
    print(json.dumps(dict(casting_arguments=casting_arguments(),charge_update=charge_update(),powder_buff=powder_buff(),powder_attack=powder_attack()), ensure_ascii=False, indent=2))


def decoy_contact():
    """完整执行68C620，保存队伍/角色类型/受体控制权三门、原技能列和Haste/强制17的顺序。"""
    m=OriginalGameWindows();table,obj,target,skill,info=(m.manager+n for n in (0,0x1000,0x3000,0x6000,0x7000))
    for at in (obj,target):m.write(at,table)
    for offset,stub,code in ((0x1D0,0x100,'c3'),(0x2C,0x200,'c20400'),(0x198,0x300,'c3'),(0x424,0x400,'c22000'),(0x170,0x500,'c20400')):
        m.write(table+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x4A8E70,'c3'),(0x5658E0,'b8'+struct.pack('<I',skill).hex()+'c3'),(0x562690,'c22000'),(0x4AA6D0,'c20c00')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    manager,pool_a,pool_b=0x20A0000,0x20A1000,0x20A4000
    secret=0x10203040;m.write(0x1298BC8,manager);m.write(0x1298BCC,secret);m.write(0x1298BD0,1);m.write(manager+0x44,pool_a,pool_b)
    m.cpu.mem_write(0xBD48B0,bytes.fromhex('c20800'));m.cpu.mem_write(0xBD4970,bytes.fromhex('c20400'))
    m.write(table+0x198,0x43ED20);m.write(obj+0x528,info)
    outputs=[];reads=[];protected_index=0
    def boundary(cpu,address,size,user):
        """外部技能定义、保护池登记及角色请求是边界，原函数完成条件、参数容器、分派及清理。"""
        sp=cpu.reg_read(UC_X86_REG_ESP);receiver=cpu.reg_read(UC_X86_REG_ECX)
        nonlocal protected_index
        if address==0xBD48B0:
            at=m.read(sp+4);index=protected_index;protected_index+=1
            m.write(at,(at+index)^secret,index)
            for pool in (pool_a,pool_b):m.write(pool+index*4,(pool+index*4)^secret)
        elif address==m.stop+0x100:cpu.reg_write(UC_X86_REG_EAX,1 if receiver==obj or same_team else 2)
        elif address==m.stop+0x200:cpu.reg_write(UC_X86_REG_EAX,int(character))
        elif address==0x4A8E70:
            assert receiver==target
            cpu.reg_write(UC_X86_REG_EAX,int(controls))
        elif address==0x562690:
            args=[m.read(sp+i*4) for i in range(1,9)];reads.append(args)
            cpu.reg_write(UC_X86_REG_EAX,columns[args[0]])
        elif address==m.stop+0x400:
            vector=m.read(sp+28);start,end=m.read(vector+4),m.read(vector+8)
            parameters=[m.read(pool_a+m.read(start+i+4)*4)^(pool_a+m.read(start+i+4)*4)^secret for i in range(0,end-start,8)]
            outputs.append(dict(kind='source',duration=m.read(sp+24),parameters=parameters))
            outputs.append(dict(kind='status',status=m.read(sp+4),probability=struct.unpack('<f',struct.pack('<I',m.read(sp+8)))[0],level=m.read(sp+12),info=m.read(sp+16)==info,force=m.read(sp+20),tail=m.read(sp+32)))
        elif address==m.stop+0x500:outputs.append(dict(kind='destroy',force=m.read(sp+4)))
        elif address==0x4AA6D0:outputs.append(dict(kind='base'))
    m.cpu.hook_add(UC_HOOK_CODE,boundary)
    archive=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf');rows=[]
    for level in (1,10,20):
        columns=level_columns(archive,'skill/mage/warpondamage.skl',level);m.write(obj+0x880,level)
        for same_team in (False,True):
            for character in (False,True):
                for controls in (False,True):
                    for stuck in (False,True):
                        outputs.clear();reads.clear();m.call(0x68C620,obj,target,int(stuck),0)
                        rows.append(dict(level=level,same_team=same_team,character=character,controls=controls,stuck=stuck,reads=list(reads),outputs=list(outputs)))
    assert sum(any(v['kind']=='status' for v in r['outputs']) for r in rows)==6
    return rows


def decoy_init():
    """完整68C590只替代外部随机、物理虚接口和字符串容器；保存帧取模、技能等级及普通轴参数。"""
    m=OriginalGameWindows();obj,binding,physics,table=(m.manager+n for n in (0,0x1000,0x2000,0x3000))
    m.write(obj+0xC8,binding);m.write(binding,physics);m.write(physics,table)
    m.write(table+0xC,m.stop+0x100);m.cpu.mem_write(m.stop+0x100,bytes.fromhex('c20800'))
    for address,code in ((0x92B830,'c3'),(0xC5ABCD,'b801000000c3'),(0x403410,'c20800')):m.cpu.mem_write(address,bytes.fromhex(code))
    outputs=[]
    def boundary(cpu,address,size,user):
        """记录原传入物理轴与单精度速度，随机返回只给取模输入。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x92B830:cpu.reg_write(UC_X86_REG_EAX,draw)
        elif address==m.stop+0x100:outputs.append([m.read(sp+4),struct.unpack('<f',struct.pack('<I',m.read(sp+8)))[0]])
    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for level in (1,10,20):
        for draw in (0,1,2,5,100):
            outputs.clear();m.cpu.mem_write(obj+0x538,b'\x01');m.call(0x68C590,obj,level)
            rows.append(dict(level=level,draw=draw,frame=m.read(obj+0x87C),stored_level=m.read(obj+0x880),velocity=list(outputs),acceleration=struct.unpack('<i',m.cpu.mem_read(physics+36,4))[0],flag538=m.cpu.mem_read(obj+0x538,1)[0]))
    assert all(r['velocity']==[[2,200.]] and r['acceleration']==-800 for r in rows)
    return rows


def graphic_depth():
    """真实4084D0→4084B0→51C210排序，+CC只影响节点Y排序，不改XYZ及同深度的登记次序。"""
    m=OriginalGameWindows();manager,table,vector=(m.manager+n for n in (0,0x1000,0x2000));objects=[m.manager+0x3000+i*0x200 for i in range(4)]
    for off,entry in ((0xA4,0x4084B0),(0x9C,0x408490),(0x94,m.stop+0x100)):m.write(table+off,entry)
    m.cpu.mem_write(m.stop+0x100,bytes.fromhex('8b8100010000c20400'))
    for address in (0xBC78A0,0xBC78E0,0xBC7A70):m.cpu.mem_write(address,b'\xc3')
    m.write(manager+0x30,vector,vector+16,vector+16);rows=[]
    for y in ([300,300,295,315],[300]*4,[300,295,305,300]):
        for offsets in ([5,15,-15,0],[0]*4,[15,-15,5,0]):
            m.write(vector,*objects)
            for obj,position,offset in zip(objects,y,offsets):m.write(obj,table);m.write(obj+0x100,position);m.call(0x4084D0,obj,offset)
            m.call(0x51C210,manager)
            order=[objects.index(m.read(vector+i*4)) for i in range(4)]
            rows.append(dict(y=y,offsets=offsets,order=order,stored_y=[m.read(o+0x100) for o in objects]))
    assert rows[0]['order']==[2,0,1,3] and rows[4]['order']==[0,1,2,3]
    return rows


def parameter_damage():
    """5EB930实际双副本浮点写入及FLIP三；其外部4BA080消费由公共动画证据覆盖。"""
    m=OriginalGameWindows();obj,manager,pool_a,pool_b=(m.manager+n for n in (0,0x1000,0x2000,0x3000));secret=0x10203040
    m.write(0x1298BC8,manager);m.write(0x1298BCC,secret);m.write(manager+0x44,pool_a,pool_b);m.write(obj+0x5DC,0)
    m.cpu.mem_write(0x4BA080,bytes.fromhex('c20400'));outputs=[]
    def boundary(cpu,address,size,user):
        """只记录公共动画设置接口的入参，不替代构造函数的整数转单精度与保护写入。"""
        if address==0x4BA080:outputs.append(m.read(cpu.reg_read(UC_X86_REG_ESP)+4))
    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for value in (0,100,4096,-2000,16777217):
        outputs.clear();m.cpu.mem_write(obj+0x214,b'\x01');m.call(0x5EB930,obj,value)
        stored=[struct.unpack('<f',struct.pack('<I',m.read(pool)^pool^secret))[0] for pool in (pool_a,pool_b)]
        rows.append(dict(parameter=value,damage=stored,flip=list(outputs),flag214=m.cpu.mem_read(obj+0x214,1)[0]))
    return rows


def broom_velocity():
    """执行749C75..749D68，原三角查表、单精度乘法和截断决定横轴与Z速度。"""
    m=OriginalGameWindows();table,actor,skill,frame=(m.manager+n for n in (0,0x1000,0x6000,0x7000))
    m.write(actor,table)
    for offset,stub,code in ((0xCC,0x100,'c3'),(0x668,0x200,'c20400'),(0x4B0,0x300,'c21800'),(0x4C4,0x400,'c20c00')):
        m.write(table+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x4A8E70,'c3'),(0x562570,'c20800'),(0x522130,'c20800')):m.cpu.mem_write(address,bytes.fromhex(code))
    m.cpu.mem_write(0xC487F8,b'\xc3')
    def allocate_trig(cpu,address,size,user):
        """仅替代六块CRT数组分配；BD2F20原FSIN/FCOS/FPTAN及常量生成完整查表。"""
        at=m.cursor;m.cursor+=(m.read(cpu.reg_read(UC_X86_REG_ESP)+4)+4095)&-4096;cpu.reg_write(UC_X86_REG_EAX,at)
    m.cpu.hook_add(UC_HOOK_CODE,allocate_trig,begin=0xC487F8,end=0xC487F8)
    assert m.call(0xBD2F20,0)==1
    archive=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf');static=static_columns(archive,'skill/mage/broomspin.skl');outputs=[];reads=[]
    def boundary(cpu,address,size,user):
        """只提供三个输入getter和原SKL列，轴、方向提交作为观测边界。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x4A8E70:cpu.reg_write(UC_X86_REG_EAX,int(controls))
        elif address==0x562570:
            column=m.read(sp+4);reads.append(column);cpu.reg_write(UC_X86_REG_EAX,static[column])
        elif address==m.stop+0x100:cpu.reg_write(UC_X86_REG_EAX,int(right))
        elif address==m.stop+0x200:cpu.reg_write(UC_X86_REG_EAX,direction)
        elif address==m.stop+0x300:outputs.append(dict(kind='axis',arguments=[struct.unpack('<i',m.cpu.mem_read(sp+4+i*4,4))[0] for i in range(6)]))
        elif address==0x522130:outputs.append(dict(kind='velocity',axis=m.read(sp+4),value=struct.unpack('<f',m.cpu.mem_read(sp+8,4))[0]))
        elif address==m.stop+0x400:outputs.append(dict(kind='direction',arguments=[m.read(sp+4+i*4) for i in range(3)]))
    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for previous in (6,37):
        for controls in (False,True):
            for right in (False,True):
                for direction in (0,1,4):
                    outputs.clear();reads.clear();m.write(frame-0x34,previous)
                    for reg,value in ((UC_X86_REG_ESI,actor),(UC_X86_REG_EDI,skill),(UC_X86_REG_EBP,frame),(UC_X86_REG_ESP,m.stack)):
                        m.cpu.reg_write(reg,value)
                    m.cpu.emu_start(0x749C75,0x749D68,count=10000)
                    rows.append(dict(previous=previous,controls=controls,right=right,direction=direction,reads=list(reads),outputs=list(outputs)))
    assert any(r['outputs'][0]['arguments'][1]>0 for r in rows)
    return rows


def broom_input():
    """执行73F2B1..73F4E1：原Broom武器门、一次费用、飞行阶段与三段状态/连按分派。"""
    from itertools import product
    m=OriginalGameWindows();table,actor,checker,checker_table,motion,frame=(m.manager+n for n in (0,0x1000,0x7000,0x8000,0x9000,0xA000))
    m.write(actor,table);m.write(checker,checker_table);m.write(actor+0xD8,motion)
    for offset,stub,code in ((0x644,0x100,'c3'),(0x760,0x200,'c20800'),(0x78C,0x300,'c21000'),(0x2A0,0x400,'c21400'),(0x75C,0x500,'c3'),(0xA0,0x600,'c3')):
        m.write(table+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    m.write(checker_table+0x48,m.stop+0x700);m.cpu.mem_write(m.stop+0x700,bytes.fromhex('c20800'))
    for address,code in ((0x402180,'8b01c3'),(0x56B360,'c3'),(0x6FB650,'c3')):m.cpu.mem_write(address,bytes.fromhex(code))
    outputs=[]
    def boundary(cpu,address,size,user):
        """外部匹配/费用结果为输入；状态参数vector和完成位/高度比较保持原指令。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        values={m.stop+0x100:weapon,m.stop+0x200:checker,m.stop+0x300:int(used),m.stop+0x500:checker,m.stop+0x600:z,m.stop+0x700:int(attack),0x56B360:0 if matched else -1}
        if address in values:cpu.reg_write(UC_X86_REG_EAX,values[address])
        if address==m.stop+0x300:outputs.append(dict(kind='use',arguments=[m.read(sp+4+i*4) for i in range(4)]))
        elif address==m.stop+0x400:
            vector=m.read(sp+8);start,end=(m.read(vector+4),m.read(vector+8)) if vector else (0,0)
            outputs.append(dict(kind='state',state=m.read(sp+4),arguments=list(struct.unpack('<'+'i'*((end-start)//4),cpu.mem_read(start,end-start))) if start else [],priority=m.read(sp+12)))
        elif address==0x6FB650:outputs.append(dict(kind='press'))
    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    scenarios=[(6,flight,weapon,matched,used,0,False,80,False) for flight,weapon,matched,used in product((0,1,2,3),(0,4),(False,True),(False,True))]
    scenarios += [(37,0,4,matched,True,stage,finished,z,attack) for stage,finished,z,attack,matched in product((0,1,2),(False,True),(15,16),(False,True),(False,True))]
    for state,flight,weapon,matched,used,stage,finished,z,attack in scenarios:
        outputs.clear();m.write(actor+0x1E20,state);m.write(actor+0x3370,flight);m.write(actor+0x39BC,stage);m.cpu.mem_write(motion+0x168,bytes([0x20 if finished else 0]))
        for reg,value in ((UC_X86_REG_ESI,actor),(UC_X86_REG_EBX,0),(UC_X86_REG_EBP,frame),(UC_X86_REG_ESP,m.stack)):
            m.cpu.reg_write(reg,value)
        m.cpu.emu_start(0x73F2B1,0x73F4E1,count=100000)
        rows.append(dict(state=state,flight=flight,weapon=weapon,matched=matched,used=used,stage=stage,finished=finished,z=z,attack=attack,outputs=list(outputs)))
    assert any(r['outputs'] for r in rows) and any(v.get('arguments')==[2] for r in rows for v in r['outputs'] if v['kind']=='state')
    return rows


def broom_interval():
    """原4E4970连按队列直接接73DE8E..73DEFE，实际43F720与WORD打包不以Python重写。"""
    m=OriginalGameWindows();actor,skill,blocks,values,buffer,frame=(m.manager+n for n in (0x1000,0x6000,0x7000,0x8000,0x9000,0xA000))
    m.write(0xFC5CAC,1024,buffer,0)
    m.cpu.mem_write(0xBC3B90,b'\xc3');m.cpu.mem_write(0x562570,bytes.fromhex('c20800'));m.cpu.mem_write(0x5C37C0,bytes.fromhex('c21000'))
    a=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf');static=static_columns(a,'skill/mage/broomspin.skl');outputs=[]
    def boundary(cpu,address,size,user):
        """时钟和原SKL只提供输入，完整原deque淘汰、次数倍率及两字节输出均保留。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0xBC3B90:cpu.reg_write(UC_X86_REG_EAX,now)
        elif address==0x562570:cpu.reg_write(UC_X86_REG_EAX,static[m.read(sp+4)])
        elif address==0x5C37C0:
            length=m.read(sp+12);outputs.append(dict(skill=m.read(sp+4),data=bytes(cpu.mem_read(m.read(sp+8),length)).hex(),flag=m.read(sp+16)))
    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for presses in ([],[0],[0,250,500,750],[0,500,1000],[10,20,30,40,50,60,70,80,90,100]):
        for now in (0,1,500,999,1000,1001,1499,1500,1501,2000):
            outputs.clear();m.write(actor+0x2F04,1,blocks,len(presses),0,0);m.write(blocks,values);m.write(values,*presses)
            for reg,value in ((UC_X86_REG_ESI,actor),(UC_X86_REG_EDI,skill),(UC_X86_REG_ECX,actor),(UC_X86_REG_EBP,frame),(UC_X86_REG_ESP,m.stack)):
                m.cpu.reg_write(reg,value)
            m.cpu.emu_start(0x73DE8E,0x73DEFE,count=100000)
            rows.append(dict(presses=presses,now=now,outputs=list(outputs)))
    assert all(len(r['outputs'][0]['data'])==4 for r in rows)
    return rows


def change_hp_progress():
    """真实5AEC60→4BC950→4BE060→4C3A30，HP缩放、累计交付、控制门与500ms末差额不替换。"""
    from reference_hp_request_exe import OriginalHpRequest
    original=OriginalGameWindows();m=OriginalHpRequest();m.cpu.mem_write(0x438B60,bytes(original.cpu.mem_read(0x438B60,0x160)))
    obj,table,scale_address=0x20A0000,0x20A1000,0x20A2000
    m.write_i(obj,table);m.write_i(obj+4,m.actor);m.write_i(obj+0x38,m.actor)
    m.cpu.mem_write(0x578EA0,b'\xc3');m.cpu.mem_write(0x44ABC0,b'\xd9\x05'+struct.pack('<I',scale_address)+b'\xc3')
    m.write_i(m.actor_table+0x360,0x4BC950);m.write_i(m.actor_table+0x40C,0x4BE060)
    m.write_i(table+0x64,m.code+0x9800);m.cpu.mem_write(m.code+0x9800,bytes.fromhex('c20400'))
    m.cpu.hook_add(UC_HOOK_CODE,lambda c,*args:removals.append(m.read_i(c.reg_read(UC_X86_REG_ESP)+4)),begin=m.code+0x9800,end=m.code+0x9800)
    rows=[];removals=[]
    for controls in (False,True):
        for amount in (0,273,-273):
            for scale in (0.5,1.,1.5):
                m.calls=[];m.request(dict(environment=dict(controlling=controls,maximum=[10000],overkill_eligible=False,now_ms=0),state=dict(value=1000,dead=False,synchronization_started_ms=-1),operations=[]))
                for field,value in ((0x70,struct.unpack('<I',struct.pack('<f',amount))[0]),(0x78,500),(0x84,0)):m.protect(obj+field,value)
                m.cpu.mem_write(obj+0x80,b'\x01');m.cpu.mem_write(obj+0x8C,b'\x00');m.write_i(obj+0x90,0);m.cpu.mem_write(obj+0x94,b'\x00');m.cpu.mem_write(scale_address,struct.pack('<f',scale))
                frames=[]
                for now in (0,1,125,250,499,500,501):
                    removals.clear();m.calls.clear();m.write_i(0x20C7020,now);m.call(0x5AEC60,[],receiver=obj)
                    frames.append(dict(now=now,hp=m.call(0x402180,[],receiver=m.actor+0x1AE4),applied=m.call(0x402180,[],receiver=obj+0x84),removed=list(removals)))
                rows.append(dict(controls=controls,amount=amount,scale=scale,frames=frames))
    assert any(r['frames'][-1]['hp']!=1000 for r in rows)
    return rows


def change_mp_progress():
    """真实5AFBC0→7A6DA0→4BEC30→4BF320，累计MP和末帧交付只受既有请求控制门结算。"""
    from reference_mp_exe import OriginalMp
    from test_character_mp import fixture
    obj,table=0x20A0000,0x20A1000;now=0
    class ResourceMp(OriginalMp):
        """为附加对象自身时钟补一个外部读数，原角色请求接口仍用原MP夹具。"""
        def external(self,cpu,address,size,data):
            """只在附加对象+8查询中提供本样本；角色时钟与全部请求/写入继续父夹具原流程。"""
            if address==0xBC3B90 and cpu.reg_read(UC_X86_REG_ECX)==obj+8:cpu.reg_write(UC_X86_REG_EAX,now)
            else:super().external(cpu,address,size,data)
    m=ResourceMp();m.cpu.mem_write(0x578EA0,b'\xc3');m.write_i(obj,table);m.write_i(obj+4,m.actor)
    m.write_i(table+0x64,m.code+0x9800);m.cpu.mem_write(m.code+0x9800,bytes.fromhex('c20400'));removals=[]
    m.cpu.hook_add(UC_HOOK_CODE,lambda c,*args:removals.append(m.read_i(c.reg_read(UC_X86_REG_ESP)+4)),begin=m.code+0x9800,end=m.code+0x9800)
    rows=[]
    for controls in (False,True):
        for amount in (-273,0,273):
            case=fixture();case['state']['value']=1000;case['environment'].update(controlled=controls,maximum_mp=[10000]);m.calls=[];m.run(case)
            for field,value in ((0x70,amount),(0x78,500),(0x80,0)):m.protect(obj+field,value)
            m.write_i(obj+0x88,0);m.write_i(obj+0x8C,0);m.cpu.mem_write(obj+0x90,b'\x00');frames=[]
            for now in (0,1,125,250,499,500,501):
                removals.clear();m.calls.clear();m.environment['actor_elapsed_ms']=now;m.call(0x5AFBC0,[],receiver=obj)
                frames.append(dict(now=now,mp=m.call(0x402180,[],receiver=m.actor+0x1AEC),applied=m.call(0x402180,[],receiver=obj+0x80),removed=list(removals)))
            rows.append(dict(controls=controls,amount=amount,frames=frames))
    assert rows[-1]['frames'][-1]['mp']==1273
    return rows


def broom_landing():
    """原74A03B..74A1C6保留普通轴减速、一次23040、八实参Confuse和共用周期计时器。"""
    m=OriginalGameWindows();table,actor,skill,binding,physics,physics_table,frame,velocity=(m.manager+n for n in (0,0x1000,0x6000,0x7000,0x8000,0x9000,0xA000,0xB000))
    m.write(actor,table);m.write(actor+0xC8,binding);m.write(binding,physics);m.write(physics,physics_table)
    m.write(physics_table+8,m.stop+0x100);m.cpu.mem_write(m.stop+0x100,b'\xd9\x05'+struct.pack('<I',velocity)+bytes.fromhex('c20400'))
    for off,stub,code in ((0x3B0,0x200,'c20400'),(0xFC,0x300,'c20400'),(0x4B0,0x400,'c21800'),(0xCC,0x500,'c3'),(0x4C4,0x600,'c20c00'),(0x88,0x700,'c20800'),(0x1DC,0x800,'c3'),(0x2CC,0x900,'c23400'),(0x424,0xA00,'c22000'),(0x118,0xB00,'c21000')):
        m.write(table+off,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    for address,code in ((0x4C9380,'c20800'),(0x4A8E70,'c3'),(0x4D9B00,'c21400'),(0x562570,'c20800'),(0x5609F0,'c20800')):m.cpu.mem_write(address,bytes.fromhex(code))
    archive=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf');static=static_columns(archive,'skill/mage/broomspin.skl');outputs=[]
    def boundary(cpu,address,size,user):
        """参数接口只返回同版SKL与角色等级，方向、减速度、完整创建和状态向量由原代码生成。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==m.stop+0x200:cpu.reg_write(UC_X86_REG_EAX,m.read(sp+4))
        elif address==m.stop+0x400:outputs.append(dict(kind='axis',arguments=[struct.unpack('<i',cpu.mem_read(sp+4+i*4,4))[0] for i in range(6)]))
        elif address==m.stop+0x500:cpu.reg_write(UC_X86_REG_EAX,int(right))
        elif address==m.stop+0x800:cpu.reg_write(UC_X86_REG_EAX,55)
        elif address==m.stop+0x900:outputs.append(dict(kind='object',arguments=[m.read(sp+4+i*4) for i in range(13)]))
        elif address==m.stop+0xA00:
            args=[m.read(sp+4+i*4) for i in range(8)];args[1]=struct.unpack('<f',struct.pack('<I',args[1]))[0];args[3]=args[3]==actor;outputs.append(dict(kind='status',arguments=args))
        elif address==0x4D9B00:cpu.reg_write(UC_X86_REG_EAX,columns[m.read(sp+4)])
        elif address==0x562570:cpu.reg_write(UC_X86_REG_EAX,static[m.read(sp+4)])
        elif address==0x4A8E70:cpu.reg_write(UC_X86_REG_EAX,int(controls))
        elif address==0x4C9380:outputs.append(dict(kind='gravity',arguments=[m.read(sp+4+i*4) for i in range(2)]))
        elif address==0x5609F0:outputs.append(dict(kind='shake',arguments=[m.read(sp+4)==actor,m.read(sp+8)]))
    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for rank in (1,13,20):
        columns=level_columns(archive,'skill/mage/broomspin.skl',rank);m.write(frame-0x2C,rank)
        for right in (False,True):
            for controls in (False,True):
                for speed in (-344.,0.,344.):
                    outputs.clear();m.cpu.mem_write(velocity,struct.pack('<f',speed))
                    for reg,value in ((UC_X86_REG_EAX,2),(UC_X86_REG_ESI,actor),(UC_X86_REG_EDI,skill),(UC_X86_REG_EBP,frame),(UC_X86_REG_ESP,m.stack)):m.cpu.reg_write(reg,value)
                    m.cpu.emu_start(0x74A03B,0x74A1C6,count=100000)
                    rows.append(dict(rank=rank,right=right,controls=controls,speed=speed,outputs=list(outputs)))
    assert any(v['kind']=='status' for r in rows for v in r['outputs'])
    return rows


def broom_crash_graphics():
    """完整5FEB60创建四ANI/三图形，4BA080及4084D0保留真实写入，第二次更新不得重复登记。"""
    m=OriginalGameWindows();table,obj=(m.manager+n for n in (0,0x1000));m.write(obj,table)
    for off,stub in ((0x98,0x100),(0x9C,0x200),(0xA0,0x300),(0xCC,0x400)):
        m.write(table+off,m.stop+stub);m.cpu.mem_write(m.stop+stub,b'\xc3')
    for address,code in ((0x4AAE90,'c3'),(0x401E80,'c3'),(0xADE330,'8bc1c21000'),(0x4A1690,'8bc1c20c00'),(0x4A8C30,'c22800'),(0x51F090,'c21c00')):m.cpu.mem_write(address,bytes.fromhex(code))
    position_entry=m.read(0xD248F4+0x8C);direction_entry=m.read(0xD248F4+0xC8)
    m.cpu.mem_write(position_entry,bytes.fromhex('c20c00'));m.cpu.mem_write(direction_entry,bytes.fromhex('c20400'))
    outputs=[];graphics=[];positions={};directions={};paths={}
    def text(address):
        """读取原UTF16路径常量，不按贴图名推造图层。"""
        out=[]
        for i in range(200):
            c=int.from_bytes(m.cpu.mem_read(address+i*2,2),'little')
            if c==0:break
            out.append(chr(c))
        return ''.join(out)
    def boundary(cpu,address,size,user):
        """替代资源/图形工厂及场景登记，原实例创建顺序、虚分派和深度/flip写入保留。"""
        sp=cpu.reg_read(UC_X86_REG_ESP);receiver=cpu.reg_read(UC_X86_REG_ECX)
        if address==0x401E80:
            at=m.cursor;m.cursor+=(m.read(sp+4)+0xFF)&-0x100;cpu.reg_write(UC_X86_REG_EAX,at)
        elif address==0xADE330:
            path=text(m.read(sp+8));paths[receiver]=path;m.write(receiver+0xF8,0);outputs.append(dict(kind='animation',path=path))
        elif address==0x4A1690:
            ani=m.read(sp+4);paths[receiver]=paths[ani];graphics.append(receiver)
        elif address==0x4A8C30:outputs.append(dict(kind='attach',parent=paths[receiver],layer=struct.unpack('<i',cpu.mem_read(sp+4,4))[0],child=paths[m.read(sp+8)]))
        elif address==0x51F090:outputs.append(dict(kind='register',path=paths[m.read(sp+16)]))
        elif address==position_entry:positions[receiver]=[m.read(sp+4+i*4) for i in range(3)]
        elif address==direction_entry:directions[receiver]=m.read(sp+4)
        elif address==m.stop+0x100:cpu.reg_write(UC_X86_REG_EAX,position[0])
        elif address==m.stop+0x200:cpu.reg_write(UC_X86_REG_EAX,position[1])
        elif address==m.stop+0x300:cpu.reg_write(UC_X86_REG_EAX,position[2])
        elif address==m.stop+0x400:cpu.reg_write(UC_X86_REG_EAX,int(right))
        elif address==0x4BA080:outputs.append(dict(kind='flip',path=paths[receiver],value=m.read(sp+4)))
    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    for position in ([321,230,0],[421,275,17]):
        for right in (False,True):
            outputs.clear();graphics.clear();positions.clear();directions.clear();m.cpu.mem_write(obj+0x87C,b'\x00');m.call(0x5FEB60,obj)
            first=list(outputs);objects=[dict(path=paths[g],depth=struct.unpack('<i',m.cpu.mem_read(g+0xCC,4))[0],position=positions[g],right=bool(directions[g])) for g in graphics]
            outputs.clear();m.call(0x5FEB60,obj)
            rows.append(dict(position=position,right=right,outputs=first,graphics=objects,second=list(outputs)))
    assert all(len(r['graphics'])==3 and not r['second'] for r in rows)
    return rows
