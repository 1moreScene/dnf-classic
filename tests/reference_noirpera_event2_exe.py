"""直接执行DGN两类事件的读取分支；词元读取为边界，原vector复制、空表判断和字段累加保留。"""
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_EBP,UC_X86_REG_EBX,UC_X86_REG_EDI,UC_X86_REG_EDX,UC_X86_REG_ESP
from reference_skill_exe import OriginalSkills


def event_readers(cases=None):
    """诺伊佩拉原行、空段、截断和重复段经过原8AF910/8AEAD0，不在Python重写存储与有效性门。"""
    m=OriginalSkills();obj=m.actor;data=m.actor+0x5000
    for address in (0x4048D0,0x899580):m.cpu.mem_write(address,b'\xc3')
    sequences=[];cursor=0;outcome=None

    def boundary(cpu,address,size,user):
        """替代脚本词元转换而非结构规则，结束和错误原分支只在到达时停止执行。"""
        nonlocal cursor,outcome
        if address==0x4048D0:cpu.reg_write(UC_X86_REG_EAX,1)
        elif address==0x899580:
            sp=cpu.reg_read(UC_X86_REG_ESP);flag=m.read_i(sp+4)
            valid=cursor<len(sequences)
            if flag:cpu.mem_write(flag,bytes([valid]))
            cpu.reg_write(UC_X86_REG_EAX,(sequences[cursor] if valid else 0)&0xFFFFFFFF);cursor+=1
        elif address in (0x8ADAC9,0x8ADDD0):outcome=address==0x8ADAC9;cpu.emu_stop()

    m.cpu.hook_add(UC_HOOK_CODE,boundary);rows=[]
    if cases is None:
        cases=[[[1,6000,61459,1,300,1,1]],[[0,6000]],[[1,6000]],[[-1,6000]],[[1]],
            [[1,6000,61459,1,300,1]],[[1,6000,61459,1,300,1,1],[2,5000,61459,2,100,3,4]],
            [[1,6000,61459,1,300,1,1],[1,6000]]]
    for kind,entry,header,vector in ((1,0x8AD0A8,0x418,0x424),(2,0x8ACF69,0x434,0x440)):
        for blocks in cases:
            m.reset();m.cpu.mem_write(obj,bytes(0x1000));m.write_i(obj+vector+4,data);m.write_i(obj+vector+8,data);m.write_i(obj+vector+12,data+200)
            stages=[]
            for block in blocks:
                sequences=block;cursor=0;outcome=None
                stack=0x200F000;m.cpu.reg_write(UC_X86_REG_EBP,stack);m.cpu.reg_write(UC_X86_REG_ESP,stack-0x1000)
                m.cpu.reg_write(UC_X86_REG_EBX,obj);m.cpu.reg_write(UC_X86_REG_EDI,0)
                m.cpu.reg_write(UC_X86_REG_EAX,0xE8D23C);m.cpu.reg_write(UC_X86_REG_EDX,0xE8D25C)
                m.cpu.emu_start(entry,m.stop,count=100000)
                assert outcome is not None,'DGN branch did not reach its original exit'
                begin,end=m.read_i(obj+vector+4),m.read_i(obj+vector+8)
                stages.append(dict(input=block,accepted=outcome,header=[m.read_i(obj+header+i*4) for i in range(2)],
                    total_weight=m.read_i(obj+header+8),entries=[list(struct.unpack('<5i',m.cpu.mem_read(p,20))) for p in range(begin,end,20)]))
                if not outcome:break
            rows.append(dict(kind=kind,stages=stages))
    return rows


if __name__=='__main__':
    import json
    print(json.dumps(event_readers(),ensure_ascii=False,indent=2))
