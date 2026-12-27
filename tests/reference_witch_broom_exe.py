"""本版原指令的空中动作、受击框切换与击杀变异，用受控调用边界替代实际场景。"""
from itertools import product
from pathlib import Path
import hashlib
import json
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_game_windows_exe import OriginalGameWindows
from reference_mage_exe import Archive, level_columns, static_columns

ROOT = Path(__file__).resolve().parents[1]
PVF = ROOT / "dnf-client/Script.pvf"
PROOF = ROOT / "docs/pvf-script/evidence/witch-broom.json"


def native_delivery(pvf):
    """在 72C573…72C821 保留控制席、死亡、档位、随机余数和 +2DC 全部十六个实参。"""
    m = OriginalGameWindows()
    vt, actor, target, skill = [m.manager + n for n in (0, 0x1000, 0x6000, 0xb000)]
    m.write(actor, vt)
    m.write(target, vt)
    for off, pop in [(0x2c,4),(0x400,0),(0x6a0,4),(0x670,4),(0x1dc,0),(0x1d0,0),
                     (0xa0,0),(0x9c,0),(0x98,0),(0xcc,0),(0x2dc,64)]:
        ip = m.stop + off
        m.write(vt + off, ip)
        m.cpu.mem_write(ip, bytes([0xc2, pop, 0]))
    for ip, stub in ((0x402180,"8b01c3"),(0x4a8e70,"c3"),(0x562690,"c22000"),
                     (0x562570,"c20800"),(0x92b830,"c3")):
        m.cpu.mem_write(ip, bytes.fromhex(stub))
    path = "skill/mage/transformflapper.skl"
    lv = level_columns(pvf, path, 1)
    static = static_columns(pvf,path)
    rows = []

    def boundary(cpu,ip,size,user):
        """仅桩化虚表查询、本版 SKL 读取、随机输入和最后的交付函数。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        role = cpu.reg_read(UC_X86_REG_ECX)
        lookup = {0x2c:1,0x400:dead,0x6a0:skill,0x670:1,0x1dc:0,0x1d0:team,0xa0:z,0x9c:230,0x98:360,0xcc:1}
        if ip-m.stop in lookup:
            cpu.reg_write(UC_X86_REG_EAX, lookup[ip-m.stop])
        elif ip == 0x4a8e70:
            cpu.reg_write(UC_X86_REG_EAX, own_actor if role == actor else own_target)
        elif ip in (0x562690,0x562570):
            columns = lv if ip == 0x562690 else static
            cpu.reg_write(UC_X86_REG_EAX, columns[m.read(sp+4)])
        elif ip == 0x92b830:
            samples.append(next(stream))
            cpu.reg_write(UC_X86_REG_EAX, samples[-1])
        elif ip == m.stop+0x2dc:
            args = [m.read(sp+4+4*i) for i in range(16)]
            args[8] = list(cpu.mem_read(args[8],args[9]))
            args[13] = list(cpu.mem_read(args[13],7))
            packets.append(args)

    m.cpu.hook_add(UC_HOOK_CODE,boundary)
    base=[(1,1,0,1,0)]
    base.extend(tuple(1-v if i==slot else v for i,v in enumerate(base[0])) for slot in range(5))
    for grade,team,z in product(range(3),(0,1),(0,36)):
        for (own_actor,own_target,already,dead,miss),roll in product(base,(lv[5],lv[5]+1)):
            m.write(actor+0x1e20,36)
            m.write(actor+0x3b4c,already)
            m.write(actor+0x3970,grade)
            m.write(m.stack+8,target,0,miss)
            m.cpu.reg_write(UC_X86_REG_EBP,m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP,m.stack-0x100)
            m.cpu.reg_write(UC_X86_REG_ESI,actor)
            stream = iter([roll,149,50,8,7,119])
            packets,samples = [],[]
            m.cpu.emu_start(0x72c573,0x72c821,count=600)
            if packets or (grade,team,z)==(0,0,0):
                rows.append(dict(grade=grade,team=team,height=z,controls=[own_actor,own_target],
                                 death=[already,dead],stuck=miss,roll=roll,samples=samples,packets=packets))
    assert sum(bool(row["packets"]) for row in rows)==12
    return rows


def gates(pvf):
    """73DDF3 验证 S4 的闭区间和 S5 的受击类型，738DE3 验证漂浮重新计时的门。"""
    m=OriginalGameWindows()
    vt,actor,ani=[m.manager+n for n in (0,0x1000,0x6000)]
    m.write(actor,vt)
    m.write(actor+0xd8,ani)
    for offset,n in ((0x2fc,8),(0x2f4,4)):
        m.write(vt+offset,m.stop+offset)
        m.cpu.mem_write(m.stop+offset,bytes([0xc2,n,0]))
    m.cpu.mem_write(0xbc3b90,bytes.fromhex("b8bc020000c3"))
    duration=static_columns(pvf,"skill/mage/equipbroom.skl")[2]
    m.cpu.mem_write(0x562570,b"\xb8"+struct.pack("<I",duration)+bytes.fromhex("c20800"))
    m.cpu.reg_write(UC_X86_REG_EBP,m.stack)
    m.cpu.reg_write(UC_X86_REG_ESI,actor)
    m.cpu.reg_write(UC_X86_REG_ESP,m.stack-0x100)
    frames,starts=[],[]

    def trace(cpu,ip,size,user):
        """记录实际分派的虚表槽和参数。"""
        if ip-m.stop in (0x2fc,0x2f4):
            sp=cpu.reg_read(UC_X86_REG_ESP)
            calls.append([hex(ip-m.stop),m.read(sp+4)])

    m.cpu.hook_add(UC_HOOK_CODE,trace)
    for flag,frame in product((0,1),(5,6,7)):
        calls=[]
        m.write(ani+0xf8,frame)
        m.write(actor+0x39b4,6,flag)
        m.cpu.emu_start(0x73ddf3,0x73ea9a,count=50)
        frames.append(dict(flag=flag,frame=frame,calls=calls))
    for new in (0,1):
        m.write(m.stack+12,new)
        m.write(actor+0x338c,900,1,0,0)
        m.cpu.emu_start(0x738de3,0x739453,count=50)
        starts.append(dict(begin=new,deadline=m.read(actor+0x338c),count=m.read(actor+0x3390),
                           release=m.read(actor+0x3398)))
    return dict(mantle=frames,flight=starts)


def capture():
    """固定输入散列后提取可直接对照 Rust 的原始参数。"""
    pvf=Archive.open(PVF)
    output=dict(exe=hashlib.sha256((ROOT/"raw-exe/DNF.exe").read_bytes()).hexdigest(),
                pvf=hashlib.sha256(PVF.read_bytes()).hexdigest(),delivery=native_delivery(pvf),**gates(pvf))
    assert output["pvf"]=="a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697"
    return output


if __name__=="__main__":
    PROOF.write_text(json.dumps(capture(),indent=2)+"\n",encoding="utf-8")
