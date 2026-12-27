"""从本地 60 版 EXE 和 PVF 核对魔道装置状态、动作、常量表和对象注册表。"""
from hashlib import sha256
import json
import re
import struct
import sys
from equipment_effect_evidence import Archive, EXE_HASH, ROOT, decode, load_pe, registry
sys.path.insert(0,str(ROOT/"tests"))
from reference_game_windows_exe import OriginalGameWindows
from reference_mage_exe import level_columns
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP

OUT = ROOT / "docs/pvf-script/evidence/witch-devices.json"
RANGES = {
    "experiment_input": (0x740B43, 0x740C80),
    "drill_cast": (0x740F21, 0x740F4F),
    "drill_create": (0x753312, 0x75345F),
    "drill_control": (0x73F4E8, 0x73F842),
    "drill_speed": (0x73A252, 0x73A58B),
    "drill_physics": (0x69D699, 0x69D8BB),
    "drill_hit_timer": (0x73E260, 0x73E300),
    "drill_ready": (0x69DB30, 0x69EAA0),
    "drill_ride": (0x74A1EC, 0x74ADFC),
    "drill_exit": (0x73A58B, 0x73A810),
    "input": (0x742520, 0x7430BF),
    "speed_reader": (0x73A8C9,0x73AAC3),
    "collider_targets": (0x690850,0x690F00),
    "collider_effects": (0x692480,0x6927D0),
    "collider_draw": (0x68F800,0x68FE40),
    "collider_audio_stop": (0x690027,0x690045),
    "collider_audio_unregister": (0x6927FF,0x692828),
    "collider_audio_start": (0x6904FE,0x69052C),
    "collider_warning": (0x6921C7,0x69235E),
    "collider_arcs": (0x5D6CB0,0x5D7469),
    "pull_filters": (0x5AC3D0,0x5AC54F),
    "collider_boxes": (0x6914F7,0x69189F),
    "volley_limit": (0x696450,0x69650D),
    "volley_attack": (0x696F70,0x697290),
    "control": (0x73E7DB, 0x73EA9A),
    "exit": (0x74444B, 0x74469A),
    "anti_gravity": (0x74B76A, 0x74BC90),
    "anti_gravity_object": (0x687FB0, 0x689140),
    "anti_gravity_landing": (0x5D5040, 0x5D51B0),
    "grab_gate": (0x72DB30, 0x72DBBB),
    "collider": (0x74BC90, 0x74C517),
    "collider_object": (0x6900E0, 0x692480),
    "furnace": (0x74C517, 0x74CE10),
    "furnace_object": (0x6956F0, 0x697D00),
    "fusion_cast": (0x74CE10, 0x74D24B),
    "fusion_stages": (0x72E900, 0x72F010),
    "fluore_rasa": (0x693340, 0x693E50),
    "lantern_factory": (0x698DD0, 0x699400),
    "lantern_runner": (0x7D3970, 0x7D3B90),
    "frost_spin": (0x694380, 0x694F70),
    "pluto_punch": (0x69EB00, 0x69F3C0),
    "stationary": (0x4FA3A0, 0x4FA610),
    "receive": (0x944F0D, 0x94500B),
}


def stones(pvf, path):
    """在隔离的 PE32 上运行八枚石块的构造区间。坐标、等级、随机余数由调用边界给定。"""
    native = OriginalGameWindows()
    vt, furnace, actor, skill, scratch = [native.manager + n for n in (0,0x1000,0x3000,0x8000,0x9000)]
    native.write(furnace,vt)
    native.write(actor,vt)
    native.write(furnace+0x888,actor)
    native.write(0xfc5cac,256,scratch,0)
    for slot, count in [(0x98,0),(0x9c,0),(0x6a0,1),(0x670,1),(0x1dc,0),(0x2cc,13)]:
        native.write(vt+slot,native.stop+slot)
        native.cpu.mem_write(native.stop+slot,bytes([0xc2,count*4,0]))
    native.cpu.mem_write(0x92b830,b"\xc3")
    native.cpu.mem_write(0x562760,b"\xc2\x18\x00")
    lv=level_columns(pvf,path,1)
    samples=[(n*71+5)%1024 for n in range(8*7)]
    rows=[]

    def boundary(cpu,ip,size,arg):
        """记录 +2CC 的完整字节。定伤沿用副本一级列，原函数的随机抽取次数不可变化。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        lookup={0x98:350,0x9c:230,0x670:1,0x6a0:skill,0x1dc:0}
        if ip-native.stop in lookup:
            cpu.reg_write(UC_X86_REG_EAX,lookup[ip-native.stop])
        elif ip==0x562760:
            cpu.reg_write(UC_X86_REG_EAX,lv[native.read(sp+4)])
        elif ip==0x92b830:
            cpu.reg_write(UC_X86_REG_EAX,next(stream))
        elif ip==native.stop+0x2cc:
            fields=[native.read(sp+4+4*i) for i in range(13)]
            assert fields[:9]==[23058,0,0,0,0,0,105,4,0]
            assert fields[9]==(23 if grade==0 else 21)
            payloads.append(bytes(cpu.mem_read(fields[10],fields[9])).hex())

    native.cpu.hook_add(UC_HOOK_CODE,boundary)
    for grade in range(3):
        for x,y in [(4,4),(0,2),(1,3)]:
            native.write(furnace+0x87c,grade)
            native.write(furnace+0x8a0,x,y)
            native.write(furnace+0x8d0,7)
            native.cpu.reg_write(UC_X86_REG_ESP,native.stack)
            native.cpu.reg_write(UC_X86_REG_ECX,furnace)
            stream=iter(samples)
            payloads=[]
            native.cpu.emu_start(0x695890,0x695d00,count=12000)
            assert len(payloads)==8 and next(stream,None) is None
            rows.append(dict(grade=grade,directions=[x,y],data=payloads))
    return dict(samples=samples,rows=rows)



def furnace_control(pvf, path):
    """执行 73E927 的两条效果通知，使用原 696510 读取对应字节并验证速度、计时与方向。"""
    from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_EDI, UC_X86_REG_EBP
    native = OriginalGameWindows()
    vt, furnace, actor, skill, scratch = [native.manager + n for n in (0,0x1000,0x3000,0x8000,0x9000)]
    native.write(furnace,vt)
    native.write(actor,vt)
    native.write(actor+0x3bf8,furnace)
    native.write(0xfc5cac,256,scratch,0)
    native.write(vt+0x668,native.stop+0x668)
    native.cpu.mem_write(native.stop+0x668,b"\xc2\x04\x00")
    native.cpu.mem_write(0x562570,b"\xc2\x08\x00")
    native.cpu.mem_write(0x5c37c0,b"\xc2\x10\x00")
    native.cpu.mem_write(0xade170,b"\xc2\x04\x00")
    native.cpu.mem_write(0x4e4970,b"\xd9\x05"+struct.pack("<I",skill)+b"\xc3")
    static=list(map(int,decode(pvf.read(path))[1].split("[static data]")[1].split("[/static data]")[0].split()))

    def boundary(cpu,ip,size,arg):
        """只替换角色输入、技能读取和网络/绘制边界。原浮点插值与 B2FA40 在 PE32 内执行。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if ip==0x562570:
            cpu.reg_write(UC_X86_REG_EAX,static[native.read(sp+4)])
        elif ip==native.stop+0x668:
            cpu.reg_write(UC_X86_REG_EAX,dirs[native.read(sp+4)])
        elif ip==0x5c37c0:
            assert (native.read(sp+4),native.read(sp+12),native.read(sp+16))==(106,19,1)
            messages.append((cpu.reg_read(UC_X86_REG_ECX),bytes(cpu.mem_read(native.read(sp+8),19))))
        elif ip==0xade170:
            speeds.append(struct.unpack("<f",cpu.mem_read(sp+4,4))[0])

    native.cpu.hook_add(UC_HOOK_CODE,boundary)
    rows=[]
    for rate in [0.,1.,2.75,3.,5.9999,6.,8.25]:
        for dirs in [(4,4),(0,2),(1,3)]:
            messages,speeds=[],[]
            native.cpu.mem_write(skill,struct.pack("<f",rate))
            for reg,value in [(UC_X86_REG_EBP,native.stack),(UC_X86_REG_ESP,native.stack-0x100),
                              (UC_X86_REG_ESI,actor),(UC_X86_REG_EDI,skill)]:
                native.cpu.reg_write(reg,value)
            native.cpu.emu_start(0x73e927,0x73ea2b,count=1000)
            assert len(messages)==2 and [m[0] for m in messages]==[actor,furnace]
            assert messages[0][1]==messages[1][1]
            native.call(0x696510,furnace,106,scratch,19)
            assert len(speeds)==2 and speeds[0]==speeds[1]
            assert (native.read(furnace+0x8a0),native.read(furnace+0x8a4))==dirs
            rows.append(dict(rate=rate,directions=list(dirs),bytes=messages[0][1].hex(),
                             speed=int(speeds[0]),interval=native.read(furnace+0x88c)))
    return rows


def drill_control(pvf, path):
    """执行 73A252 的原始五字节消费。保留 B2FA40 和 5AC4A0 调用处十二个参数。"""
    from unicorn.x86_const import UC_X86_REG_ESI, UC_X86_REG_EBP
    native=OriginalGameWindows()
    vt, actor, scratch=[native.manager+n for n in (0,0x1000,0x9000)]
    native.write(actor,vt)
    native.write(vt+0x6a0,native.stop+0x6a0)
    native.cpu.mem_write(native.stop+0x6a0,b"\xc2\x04\x00")
    native.cpu.mem_write(0x562570,b"\xc2\x08\x00")
    native.cpu.mem_write(0xade170,b"\xc2\x04\x00")
    static=list(map(int,decode(pvf.read(path))[1].split("[static data]")[1].split("[/static data]")[0].split()))
    rows=[]

    def boundary(cpu,ip,size,arg):
        """只提供静态列和绘制接口，截获技能档位决定的范围、偏移与牵引速度。"""
        sp=cpu.reg_read(UC_X86_REG_ESP)
        if ip==0x562570:
            cpu.reg_write(UC_X86_REG_EAX,static[native.read(sp+4)])
        elif ip==0xade170:
            speeds.append(struct.unpack("<f",cpu.mem_read(sp+4,4))[0])
        elif ip==0x5ac4a0:
            fields=struct.unpack("<iIiiiffiiiii",cpu.mem_read(sp+4,48))
            assert fields[1:5]==(actor,1,70,0) and fields[7:]==(0,0,1,100,-1)
            pull.extend([fields[0],int(fields[5]),int(fields[6])])
            cpu.emu_stop()
        elif ip==0x73a529:
            cpu.emu_stop()

    native.cpu.hook_add(UC_HOOK_CODE,boundary)
    for grade in [1,2]:
        for rate in [0.,1.,2.9999,3.,3.125,4.75,5.,7.5]:
            speeds,pull=[],[]
            native.write(actor+0x3970,grade)
            native.write(native.stack+12,scratch)
            native.cpu.mem_write(scratch,struct.pack("<Bf",0,rate))
            for reg,value in [(UC_X86_REG_EBP,native.stack),(UC_X86_REG_ESP,native.stack-0x100),
                              (UC_X86_REG_ESI,actor),(UC_X86_REG_EAX,104)]:
                native.cpu.reg_write(reg,value)
            native.cpu.emu_start(0x73a252,0x73a58b,count=2000)
            assert len(speeds)==8 and len(set(speeds))==1
            rows.append(dict(grade=grade,rate=rate,speed=speeds[0],pull=pull,interval=native.read(actor+0x3a10)))
    return rows


def build():
    """逐段保存原始指令摘要和 PVF 路径，表内容由映像直接读取。"""
    raw, _, _, offset = load_pe(ROOT / "raw-exe/DNF.exe")
    assert sha256(raw).hexdigest() == EXE_HASH
    pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
    assert pvf.version == 50325
    paths = ["data/skill/mage.sd", "character/mage/mage.chr", "character/mage/particle/frostspin.ptl"]
    skills = registry(pvf, "skill/skilllist.lst")[3]["path"]
    selected={e["id"]:e["path"] for e in registry(pvf, skills) if e["id"] in (103, 104, 105, 106, 109)}
    paths.extend(["character/mage/effect/particle/megadrilldestroy.ptl",
                  "passiveobject/character/mage/particle/heatingfurnacedestroy.ptl",
                  "passiveobject/character/mage/particle/fluorecolliderdestroy.ptl"])
    paths.extend(selected.values())
    paths.extend(e["path"] for e in registry(pvf, "passiveobject/passiveobject.lst") if 23047 <= e["id"] <= 23067)
    chr_text = decode(pvf.read(paths[1]))[1]
    motions = re.findall(r"`([^`]+)`", chr_text.split("[etc motion]")[1].split("[/etc motion]")[0])
    assert len(motions) >= 54
    tables = {hex(va): list(struct.unpack_from(f"<{count}i", raw, offset(va)))
              for va, count in [(0xDDC104, 13), (0xDDC138, 13), (0xDDC16C, 4), (0xDDC17C, 8), (0xDDBF88, 42), (0xDC4A1C,10)]}
    return {
        "exe": EXE_HASH, "pvf": sha256(pvf.data).hexdigest(), "version": pvf.version,
        "ranges": {name: [hex(a), hex(b), sha256(raw[offset(a):offset(b)]).hexdigest()]
                   for name, (a, b) in RANGES.items()},
        "tables": tables, "motions": {str(i):name for i,name in enumerate(motions[40:54],40)},
        "control": furnace_control(pvf,selected[106]),
        "drill": drill_control(pvf,selected[104]),
        "stones": stones(pvf,selected[106]),
        "sources": {p: sha256(pvf.read(p)).hexdigest() for p in paths}
    }


if __name__ == "__main__":
    OUT.write_text(json.dumps(build(), ensure_ascii=False, indent=2) + "\n", encoding="utf8")
