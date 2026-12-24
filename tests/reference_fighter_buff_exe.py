"""执行原6F8F10强拳缓存分支；技能值、资源管理器、附加对象容器及安全字段为外部边界。"""
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ECX,UC_X86_REG_ESP,UC_X86_REG_EBP,UC_X86_REG_EIP
from reference_game_windows_exe import OriginalGameWindows


class StrongFistOracle:
    """不替换强拳的参数运算、类别/图标实参顺序或动作接口调用。"""

    def __init__(self):
        """固定替身全部一次安装；循环只更新技能行、实例数据和返回值。"""
        m=self.m=OriginalGameWindows()
        self.table,self.actor,self.skill,self.app,self.app_table,self.manager,self.manager_table=(m.manager+n for n in (0,0x1000,0x6000,0x8000,0xB000,0x9000,0xC000))
        m.write(self.actor,self.table);m.write(self.skill+8,37)
        m.write(self.actor+0x35FC,m.manager+0xD000);m.write(self.actor+0x3600,m.manager+0xE000)
        m.write(self.actor+0x3628,self.app);m.write(self.app,self.app_table)
        m.write(0x108C65C,self.manager);m.write(self.manager,self.manager_table)
        self.level=1;self.row=[];self.static=[200,130];self.calls=[];self.virtual={};self.duration=None
        for i,(table,slot,count) in enumerate([(self.table,0x448,1),(self.table,0x630,1),(self.table,0x440,1),(self.table,0x62C,1),
                (self.table,0x104,10),(self.table,0x118,4),(self.app_table,0x9C,0),(self.app_table,0x98,3),
                (self.app_table,0x50,7),(self.manager_table,0x10,2)]):
            stub=m.stop+0x100+i*0x20;m.write(table+slot,stub)
            m.cpu.mem_write(stub,b'\xC2'+struct.pack('<H',count*4));self.virtual[stub]=(slot,count)
        for a,b in [(0x4E7290,'c20800'),(0x402180,'8b01c3'),(0x562690,'c22000'),(0x562570,'c20800'),(0xBAC6E0,'c3')]:
            m.cpu.mem_write(a,bytes.fromhex(b))
        m.cpu.hook_add(UC_HOOK_CODE,self.record)

    def record(self,cpu,address,size,user):
        """参数读取保留原列号；记录附加目标/类别与实际传入资源帧，不将图标实参错当类别。"""
        m=self.m;sp=cpu.reg_read(UC_X86_REG_ESP)
        if address in self.virtual:
            slot,count=self.virtual[address];args=[m.read(sp+4+4*i) for i in range(count)]
            self.calls.append(dict(slot=hex(slot),args=args))
            if slot==0x10:cpu.reg_write(UC_X86_REG_EAX,m.manager+0xF000)
        elif address==0xBAC6E0:cpu.reg_write(UC_X86_REG_EAX,0x1234)
        elif address==0x562690:cpu.reg_write(UC_X86_REG_EAX,self.row[m.read(sp+4)])
        elif address==0x562570:cpu.reg_write(UC_X86_REG_EAX,self.static[m.read(sp+4)])
        elif address==0x6F9810:self.duration=m.read(cpu.reg_read(UC_X86_REG_EBP)-0x10)

    def finish(self,level,row):
        """完整原入口执行到返回，必须实际安装EQU、三项能力及一份附加对象。"""
        self.level=level;self.row=row;self.calls.clear();self.duration=None
        self.m.call(0x6F8F10,self.actor,self.skill,level)
        assert self.m.cpu.reg_read(UC_X86_REG_EIP)==self.m.stop
        changes=[c['args'] for c in self.calls if c['slot']=='0x98']
        attach=[c['args'] for c in self.calls if c['slot']=='0x50']
        assert len(changes)==3 and len(attach)==1
        assert [c['slot'] for c in self.calls[:4]]==['0x448','0x630','0x440','0x62c']
        assert [a[0] for a in changes]==[10,0,30]
        assert attach[0][4:]==[5,0xFFFFFFFF,0]
        image=next(c['args'] for c in self.calls if c['slot']=='0x10')
        assert image==[0xD258F8,6]
        return dict(level=level,duration=self.duration,
            changes=[dict(kind=a[0],percent=bool(a[1]),value=struct.unpack('<f',struct.pack('<I',a[2]))[0]) for a in changes],
            multiplier=struct.unpack('<f',self.m.cpu.mem_read(self.actor+0x362C,4))[0],
            icon=image[1],category=attach[0][4],calls=list(self.calls))


def collect():
    """各级原SKL输入均走原强拳分支，不用Rust已投影的属性当期待。"""
    from pathlib import Path
    from reference_pvf import Archive
    from reference_fighter_skills_exe import dungeon_data
    pvf=Archive.open(Path(__file__).resolve().parents[1]/'dnf-client/Script.pvf')
    width,values,static=dungeon_data(pvf,'skill/fighter/slowdownpowerup.skl')
    oracle=StrongFistOracle();oracle.static=static
    return [oracle.finish(level,values[(level-1)*width:level*width]) for level in range(1,len(values)//width+1)]


def evidence():
    """记录固定原映像与PVF摘要，缓存分支的替身范围和真实资源验收分别说明。"""
    import hashlib
    from pathlib import Path
    root=Path(__file__).resolve().parents[1]
    return dict(exe_sha256=hashlib.sha256((root/'raw-exe/DNF.exe').read_bytes()).hexdigest(),
        pvf_sha256=hashlib.sha256((root/'dnf-client/Script.pvf').read_bytes()).hexdigest(),
        scope='原6F8F10强拳缓存成功分支；技能值、资源管理器、附加对象及安全字段存储为外部边界。实际EQU/绘制和状态收发另验。',
        strong_fist=collect())


if __name__=='__main__':
    import json
    print(json.dumps(evidence(),ensure_ascii=False,indent=2))
