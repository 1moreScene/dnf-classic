"""只读检查本地 Citris-60 的技能说明材料行与技能执行所用的物品号。"""
from pathlib import Path
import sys, hashlib
import capstone
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ESP
root=Path(__file__).resolve().parents[3]
sys.path.insert(0,str(root/'tests'))
from reference_physics_exe import OriginalPhysics

def calls(machine):
    """确认技能材料求值、详情的物品号消费者、使用时的替换与查询地址。"""
    md=capstone.Cs(capstone.CS_ARCH_X86,capstone.CS_MODE_32)
    for label,a,b in [
        ('求值时的编号和数量',0x5636d0,0x563834),
        ('技能详情',0x9d9d3b,0x9d9e44),
        ('首堆匹配',0x4863ed,0x486416),
        ('非零物品名',0x48384b,0x48388a),
        ('使用时求值',0x4eecd8,0x4eecdd),
        ('使用时查询',0x4eed0a,0x4eed39),
        ('塔内物品替换',0xb081a0,0xb081ee),
    ]:
        print(label)
        ops=list(md.disasm(bytes(machine.cpu.mem_read(a,b-a)),a))
        assert ops[-1].address+ops[-1].size==b
        if a==0x9d9d3b:
            assert all(i.op_str!='0xb081a0' for i in ops)
        if a==0x4eed0a:
            assert [i.op_str for i in ops if i.mnemonic=='call']==['0xb081a0','0x486370']
        for i in ops:
            if a==0x5636d0 and i.address not in (0x563755,0x56375d,0x56379b,0x5637b1,0x5637b9,0x5637e7,0x5637ee,0x563801,0x56380a):continue
            print(f'{i.address:08X} {i.mnemonic} {i.op_str}')

def material_line(m,item,quantity):
    """以给定的求值结果开始，在背包查询和取名两个调用前读取实参。背包返回未找到。"""
    c=m.cpu
    fp,stack,buf=m.obj+0x3000,m.obj+0x6000,m.obj+0x8000
    c.reg_write(UC_X86_REG_EBP,fp)
    c.reg_write(UC_X86_REG_ESP,stack)
    for p,value in [(buf,item),(buf+4,quantity),(fp-0x20,buf),(fp-0x1c,buf+8)]:
        c.mem_write(p,value.to_bytes(4,'little'))
    c.emu_start(0x9d9d7d,0x9d9db6,count=50)
    looked_up=m.read_i(c.reg_read(UC_X86_REG_ESP))
    c.reg_write(UC_X86_REG_EAX,0xffffffff)
    c.reg_write(UC_X86_REG_ESP,stack)
    c.emu_start(0x9d9dbb,0x9d9de7,count=50)
    named=m.read_i(c.reg_read(UC_X86_REG_ESP))
    print('输入',item,quantity,'背包查找',looked_up,'物品名称',named)
    assert looked_up==named==item

print('Citris-60 raw-exe/DNF.exe SHA256',hashlib.sha256((root/'raw-exe/DNF.exe').read_bytes()).hexdigest())
m=OriginalPhysics()
calls(m)
for item in [3037,6515]:
    material_line(m,item,5)
