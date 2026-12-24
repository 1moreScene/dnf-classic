"""隔离执行固定 EXE 的独立枪弹技能安装，公共查询接口明确以原 SKL 列提供。"""
import struct
from pathlib import Path
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_EBP,UC_X86_REG_EBX,UC_X86_REG_EDI,UC_X86_REG_ESI,UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows
from reference_gunner_melee_exe import skill_data
from reference_pvf import Archive


def headshot_inputs():
    """721E05…721ED4 保留原状态门、匹配失败、使用结果与实际二元素状态参数。"""
    m=OriginalGameWindows()
    table,actor=m.manager,m.manager+0x1000
    m.write(actor,table)
    m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0x56B360,b'\xC3')
    for offset,stub,code in ((0x760,0x100,'33c0c20800'),(0x78C,0x200,'c21000'),(0x2A0,0x300,'c21400')):
        m.write(table+offset,m.stop+stub);m.cpu.mem_write(m.stop+stub,bytes.fromhex(code))
    uses,requests=[],[]

    def record(cpu,address,size,user):
        """仅在公共使用边界提供结果，状态号、向量实参和三个消耗标志仍由真实指令给出。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if address==0x56B360:cpu.reg_write(UC_X86_REG_EAX,0 if matched else 0xFFFFFFFF)
        elif address==m.stop+0x200:
            uses.append([m.read(sp+4+i*4) for i in range(4)])
            cpu.reg_write(UC_X86_REG_EAX,int(accepted))
        elif address==m.stop+0x300:
            args=[m.read(sp+4+i*4) for i in range(5)]
            first,last=m.read(args[1]+4),m.read(args[1]+8)
            requests.append(dict(state=args[0],arguments=[m.read(at) for at in range(first,last,4)],flags=args[2:]))

    m.cpu.hook_add(UC_HOOK_CODE,record)
    rows=[]
    for state in (0,3,4,6,8,11,19,23):
        for matched in (False,True):
            for accepted in (False,True):
                uses.clear();requests.clear();m.write(actor+0x1E20,state)
                for register,value in ((UC_X86_REG_ESI,actor),(UC_X86_REG_EBX,0),(UC_X86_REG_EBP,m.stack+512),(UC_X86_REG_ESP,m.stack)):
                    m.cpu.reg_write(register,value)
                m.cpu.emu_start(0x721E05,0x721ED4,count=10000)
                rows.append(dict(state=state,matched=matched,accepted=accepted,uses=list(uses),requests=list(requests)))
    return rows


def skill_shakes():
    """5609F0 保留地图与视口门，以及 -1 时读取原 SKL 时长的实际调用参数。"""
    m=OriginalGameWindows()
    table,actor,world,skill=m.manager,m.manager+0x1000,m.manager+0x3000,m.manager+0x6000
    m.write(actor,table);m.write(table+0x60,m.stop+0x100)
    m.cpu.mem_write(m.stop+0x100,b'\xC3');m.cpu.mem_write(0x548E20,bytes.fromhex('c20800'))
    m.write(skill+0x26C,2,200)
    calls=[]

    def record(cpu,address,size,user):
        """只替换对象查询与视口边界，参数选择和所有空指针分支保留原指令。"""
        if address==m.stop+0x100:cpu.reg_write(UC_X86_REG_EAX,world if has_world else 0)
        elif address==0x548E20:
            sp=cpu.reg_read(UC_X86_REG_ESP)
            calls.append([struct.unpack('<i',cpu.mem_read(sp+4+i*4,4))[0] for i in range(2)])

    m.cpu.hook_add(UC_HOOK_CODE,record)
    rows=[]
    for has_world in (False,True):
        for has_view in (False,True):
            m.write(world+0x114,int(has_view))
            for duration in (-2,-1,0,125):
                calls.clear();m.call(0x5609F0,skill,actor,duration)
                rows.append(dict(world=has_world,view=has_view,duration=duration,calls=list(calls)))
    return rows


def bullet_rotations():
    """676060 按实际 PTL 运动块的 yaw/pitch 反算画面弧度，真实执行两次 93CCC0 和 fpatan。"""
    m=OriginalGameWindows();output=m.manager+0x1000
    m.cpu.mem_write(m.stop,bytes.fromhex('d91d')+output.to_bytes(4,'little'))
    rows=[]
    for yaw in (-180,-90,-10,0,10,90,180):
        for pitch in (-90,-45,-23,0,23,45,90):
            m.call(0x676060,0,yaw,pitch)
            m.cpu.emu_start(m.stop,m.stop+6,count=1)
            rows.append(dict(yaw=yaw,pitch=pitch,rotation=struct.unpack('<f',m.cpu.mem_read(output,4))[0]))
    return rows


def headshot_parameters():
    """677567…677A6A 执行爆头一击本体分支，未学反向爆头20，不混入其额外倍率。"""
    m=OriginalGameWindows()
    table,actor,bullet,skill=m.manager,m.manager+0x1000,m.manager+0x6000,m.manager+0x8000
    m.write(actor,table);m.write(table+0x6A0,m.stop+0x100)
    m.cpu.mem_write(m.stop+0x100,b'\xB8'+skill.to_bytes(4,'little')+bytes.fromhex('c20400'))
    for address,code in ((0x404540,'8b4424048b108911c20400'),
            (0x40FF90,'8b4424048b100111c20400'),(0x46F2F0,'8b442404d901d800d919c20400'),
            (0x562760,'c21800'),(0x562690,'c22000')):
        m.cpu.mem_write(address,bytes.fromhex(code))
    columns=[]

    def record(cpu,address,size,user):
        """只提供两种查询的原始列值，叠加和字段写入由真实指令完成。"""
        if address in (0x562760,0x562690):
            column=m.read(cpu.reg_read(UC_X86_REG_ESP)+4)
            columns.append([f'{address:X}',column])
            cpu.reg_write(UC_X86_REG_EAX,values[column])

    m.cpu.hook_add(UC_HOOK_CODE,record)
    pvf=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf')
    rows=[]
    for female in (False,True):
        width,data,_=skill_data(pvf,f'skill/{"atgunner" if female else "gunner"}/headshot.skl')
        for level in (1,16,30):
            values=data[(level-1)*width:level*width]
            for bonus,piercing in ((0,0),(20,50),(200,100)):
                columns.clear();m.write(bullet+0x884,60);m.write(bullet+0x88C,level);m.write(bullet+0x888,5)
                m.cpu.mem_write(actor+0x3484,b'\0')
                m.write(bullet+0x244,bonus);m.write(bullet+0x530,piercing)
                m.cpu.mem_write(bullet+0x234,struct.pack('<f',42.25))
                m.cpu.mem_write(bullet+0x334,struct.pack('<f',3.5))
                for register,value in ((UC_X86_REG_EDI,actor),(UC_X86_REG_ESI,bullet),
                        (UC_X86_REG_EBP,m.stack+256),(UC_X86_REG_ESP,m.stack)):
                    m.cpu.reg_write(register,value)
                m.cpu.emu_start(0x677567,0x677A6A,count=2000)
                rows.append(dict(female=female,level=level,values=values,initial_bonus=bonus,
                    initial_piercing=piercing,initial_critical=3.5,columns=list(columns),
                    damage_bonus=struct.unpack('<i',m.cpu.mem_read(bullet+0x244,4))[0],
                    initial_fixed=42.25,fixed=struct.unpack('<f',m.cpu.mem_read(bullet+0x234,4))[0],
                    piercing=m.read(bullet+0x530),critical=struct.unpack('<f',m.cpu.mem_read(bullet+0x334,4))[0],
                    stuck=struct.unpack('<f',m.cpu.mem_read(bullet+0x33C,4))[0]))
    return rows


if __name__=='__main__':
    import json
    print(json.dumps(headshot_parameters(),indent=2))
