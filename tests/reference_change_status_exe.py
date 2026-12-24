"""原 CNChangeStatus 类别三十和 ATK 命中停顿安装消费者，安全字段以显式数值边界提供。"""
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX,UC_X86_REG_EBP,UC_X86_REG_EBX,UC_X86_REG_ECX,
    UC_X86_REG_EDI,UC_X86_REG_EIP,UC_X86_REG_ESI,UC_X86_REG_ESP,
)
from reference_game_windows_exe import OriginalGameWindows


def attribute_358_reset():
    """通过既有属性对象验证器执行完整 7A3330，读取公开字段 getter 的默认值。"""
    from reference_attributes_exe import OriginalAttributes
    m=OriginalAttributes()
    m.reset_values()
    result=m.call(0x402180,[],receiver=m.actor+0x524+0x358)
    assert result==0x3F800000
    return dict(entry='7A3330',offset='358',bits=result,value=struct.unpack('<f',struct.pack('<I',result))[0])


def equipment_hit_pause():
    """复用装备完整倍率段，验证原部位九的额外旁路而非从 Rust 规则倒推。"""
    from reference_attributes_exe import OriginalAttributes
    m=OriginalAttributes()
    rows=[]
    for slot in (0,3,9,11,18):
        for amount in (-200,0,50,200):
            m.equipment_rates([1.]*4,[[0,0,amount,0]],slot,1.)
            bits=m.call(0x402180,[],receiver=m.attributes+0x358)
            rows.append(dict(slot=slot,amount=amount,result=struct.unpack('<f',struct.pack('<I',bits&0xFFFFFFFF))[0]))
    assert all(r['result']==1 for r in rows if r['slot']==9)
    assert any(r['result']>1 for r in rows)
    return rows


def change_status_30():
    """执行 5B10C2 原运算分支；不经过 Python 预算的枚举映射或浮点公式。"""
    m=OriginalGameWindows()
    app,attributes,row=(m.manager+n for n in (0,0x1000,0x3000))
    m.write(app+0x74,row)
    m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0x438B60,bytes.fromhex('d901c3'))
    # 外部字段相加接口只处理明文测试值，原类别三十的分支和中间精度不作替换。
    for entry in (0x46F370,0x46F2F0):
        m.cpu.mem_write(entry,bytes.fromhex('8b442404d900d801d919c20400'))
    rows=[]
    for percent in (False,True):
        for initial in (-0.5,0.,0.25):
            for value in (-0.2,0.,20.,100.):
                m.write(row+8,int(percent))
                m.cpu.mem_write(row+0x10,struct.pack('<f',value))
                m.cpu.mem_write(attributes+0x358,struct.pack('<f',initial))
                for register,number in [(UC_X86_REG_ESI,app),(UC_X86_REG_EBX,attributes),
                        (UC_X86_REG_EDI,0),(UC_X86_REG_EBP,m.stack+0x100),(UC_X86_REG_ESP,m.stack)]:
                    m.cpu.reg_write(register,number)
                m.cpu.emu_start(0x5B10C2,0x5B0495,count=1000)
                actual=struct.unpack('<f',m.cpu.mem_read(attributes+0x358,4))[0]
                rows.append(dict(percent=percent,initial=initial,value=value,result=actual))
    assert any(row['result']<0 for row in rows)
    assert len({row['result'] for row in rows})>5
    return rows


def attack_hit_pause():
    """执行 4DEE82 的正停顿门及 2-attribute 乘法，写回整数仍作为外部边界记录。"""
    m=OriginalGameWindows()
    table,actor,attributes=(m.manager+n for n in (0,0x1000,0x6000))
    m.write(actor,table);m.write(table+0x368,m.stop+0x100)
    m.cpu.mem_write(m.stop+0x100,b'\xb8'+attributes.to_bytes(4,'little')+bytes.fromhex('c20400'))
    m.cpu.mem_write(0x402180,bytes.fromhex('8b01c3'))
    m.cpu.mem_write(0x438B60,bytes.fromhex('d901c3'))
    assert struct.unpack('<f',m.cpu.mem_read(0xD28314,4))[0]==2.
    written=[]

    def record(cpu,address,size,user):
        """只截住最终安全容器写回，不替换原 f32 中间值、FILD、FMUL 或 CRT 截断。"""
        value=cpu.reg_read(UC_X86_REG_EAX)
        written.append(value if value<0x80000000 else value-0x100000000)
        cpu.reg_write(UC_X86_REG_EIP,0x4DEF06)

    m.cpu.hook_add(UC_HOOK_CODE,record,begin=0x4DEECC,end=0x4DEECC)
    rows=[]
    for pause in (-1,0,1,20,100,333):
        for reduction in (0.5,0.8,1.,1.25,2.,2.5):
            m.write(actor+0x3B4,pause)
            m.cpu.mem_write(attributes+0x358,struct.pack('<f',reduction))
            for register,number in [(UC_X86_REG_EDI,actor),(UC_X86_REG_EAX,m.manager+0x8000),
                    (UC_X86_REG_EBP,m.stack+0x100),(UC_X86_REG_ESP,m.stack)]:
                m.cpu.reg_write(register,number)
            written.clear();m.cpu.emu_start(0x4DEE82,0x4DEF06,count=1000)
            rows.append(dict(pause=pause,attribute_358=reduction,result=written[0] if written else pause,written=bool(written)))
    assert any(row['written'] and row['result']>row['pause'] for row in rows)
    return rows
