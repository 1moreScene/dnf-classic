"""Citris-60 的 59、63、83。保留 PE32 写包和选择器，替换存档、计时和随机数边界。"""
from collections import Counter
from hashlib import sha256
import json
import re
import sys

from exe_disasm import ROOT, load_pe
from passive_lifecycle_evidence import original_pvf
from version_manifest import load_sources
from item_script_research import decode, registry

sys.path.insert(0, str(ROOT / "tests"))
from reference_game_windows_exe import OriginalGameWindows
from reference_pvf import Archive
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBX, UC_X86_REG_EDI, UC_X86_REG_ESI,
                              UC_X86_REG_ESP, UC_X86_REG_EIP, UC_X86_REG_FPCW)


OUTPUT = ROOT / "docs/pvf-script/evidence/gunner-mechanic-air.json"


def split(body, mode, level):
    """地下城与决斗场分别取行，未声明静态列时继承地下城原列。"""
    script = decode(body)[1]
    def part(tag, key):
        """只用目标区段，不对说明文字做数值匹配。"""
        chunk = script.split("[pvp]",1)[0] if tag=="dungeon" else script.split(f"[{tag}]", 1)[1].split(f"[/{tag}]", 1)[0]
        return [] if f"[{key}]" not in chunk else list(map(int, chunk.split(f"[{key}]")[1].split(f"[/{key}]")[0].split()))
    static = part(mode, "static data") or part("dungeon", "static data")
    width, *rows = part(mode, "level info")
    assert len(rows) % width == 0
    return static, rows[(level - 1) * width:level * width]


def record(skill, level, static, row, offset):
    """运行释放至 +2CC 前。5E0940 与 4F2E70 是原版真实字节写入，替换技能查询和角色等级。"""
    m = OriginalGameWindows()
    actor, table, data, s = (m.manager + i for i in (0, 0x4000, 0x6000, 0x8000))
    m.write(actor, table)
    m.write(table + 0x1DC, m.stop + 0x100)
    m.cpu.mem_write(m.stop + 0x100, bytes.fromhex("b83c000000c3"))
    m.write(0xFC5CAC, 128, data, 0)
    for addr, n in [(0x562570, 8), (0x562690, 32), (0x4D9B00, 20), (0x9292F0, 4)]:
        m.cpu.mem_write(addr, bytes([194, n, 0]))
    accesses = []

    def query(cpu, pc, size, user):
        """登记原列号、实参等级、持有者指针与调用顺序。"""
        if pc == 0x9292F0:
            cpu.reg_write(UC_X86_REG_EAX, offset)
        elif pc in (0x562570, 0x562690, 0x4D9B00):
            sp = cpu.reg_read(UC_X86_REG_ESP)
            col = m.read(sp + 4)
            which = {0x562570: "S", 0x562690: "L", 0x4D9B00: "%"}[pc]
            accesses.append(which + str(col))
            if which != "S":
                assert m.read(sp + 8) == level and m.read(sp + 12) == actor
            else:
                assert m.read(sp + 8) == actor
            cpu.reg_write(UC_X86_REG_EAX, (static if which == "S" else row)[col])

    m.cpu.hook_add(UC_HOOK_CODE, query)
    for reg, value in [(UC_X86_REG_ESI, actor), (UC_X86_REG_EDI, s), (UC_X86_REG_EBX, level),
                       (UC_X86_REG_ESP, m.stack)]:
        m.cpu.reg_write(reg, value)
    start, end = {59: (0x717ACA, 0x717C0F), 83: (0x718C0F, 0x718D2A)}[skill]
    m.cpu.emu_start(start, end, count=1500)
    assert m.cpu.reg_read(UC_X86_REG_EIP) == end
    sp = m.cpu.reg_read(UC_X86_REG_ESP)
    length = m.read(0xFC5CB4)
    assert m.read(sp + 9 * 4) == length and m.read(sp + 10 * 4) == data
    return dict(index=m.read(sp), parameter=m.read(sp + 4), x=m.read(sp + 16),
                data=m.cpu.mem_read(data, length).hex(), columns=accesses)


def choice(weights):
    """执行 67C280 的取模、四项扣减、DC2248 查表和末项返回，只给 92B830 提供可复查的抽数。"""
    m = OriginalGameWindows()
    m.write(m.manager + 0x880, *weights)
    m.cpu.mem_write(0x92B830, b"\xc3")
    def replace(cpu, pc, size, data):
        """固定本次外部随机输入。"""
        cpu.reg_write(UC_X86_REG_EAX, draw)
    m.cpu.hook_add(UC_HOOK_CODE, replace, begin=0x92B830, end=0x92B830)
    values = []
    for draw in range(sum(weights)):
        values.append(m.call(0x67C280, m.manager))
    return dict(sorted(Counter(values).items()))


def turn_table():
    """原 7CE2C0 转向，拦截 +C8 和 +3B0，仅替换面向写入与 ANI 查询边界。"""
    m = OriginalGameWindows()
    obj, vt = m.manager, m.manager+0x4000
    m.write(obj, vt)
    m.write(vt+0xc8,m.stop+0x100)
    m.write(vt+0x3b0,m.stop+0x200)
    m.cpu.mem_write(m.stop+0x100, bytes.fromhex("8b442404898144300000c20400"))
    m.cpu.mem_write(m.stop+0x200, bytes.fromhex("31c0c20400"))
    m.write(0x102a120, 29)
    m.cpu.reg_write(UC_X86_REG_FPCW,0x27f)
    sectors, bearings = [], []
    previous = None
    for angle in range(360):
        m.write(obj+0x303c,-1)
        m.call(0x7ce2c0,obj,angle)
        assert m.cpu.reg_read(UC_X86_REG_EIP)==m.stop
        result = [m.read(obj+0x3044), m.read(obj+0x3040)]
        if result != previous:
            sectors.append([angle,*result])
            previous = result
    for x,y in [(200,0),(0,50),(-200,0),(0,-50),(119,-17),(-51,37)]:
        m.write(obj+0x303c,-1)
        m.call(0x7cf630,obj,0,0,x,y)
        assert m.cpu.reg_read(UC_X86_REG_EIP)==m.stop
        bearings.append([x,y,m.read(obj+0x303c)])
    return dict(sectors=sectors,bearings=bearings)


def missile_flights():
    """6842F7、6846DC 保留原折返判断、整数中点、FPATAN 及逐轴插值，替代虚表中的坐标与面向读写。"""
    import struct
    from unicorn.x86_const import UC_X86_REG_EBP
    m = OriginalGameWindows()
    obj, vt = m.manager, m.manager+0x4000
    m.write(obj,vt)
    # +E4 的 408680 仍读取世界位置与角色面向。
    m.write(vt+0xe4,0x408680)
    for slot, code in [(0x98,"8b817c080000c3"), (0xcc,"8b8100360000c3"),
                       (0xc8,"8b442404898100360000c20400"),
                       (0x88,"8b4424048b54240889948100370000c20800")]:
        addr=m.stop+0x1000+slot*16
        m.write(vt+slot,addr)
        m.cpu.mem_write(addr,bytes.fromhex(code))
    m.cpu.reg_write(UC_X86_REG_FPCW,0x27f)
    result=[]
    for distance in [-451,-240,-70,70,240,451]:
        for right in [False,True]:
            target=[700+(distance if right else -distance),337,26]
            m.write(obj+0x87c,700,320,80,0,0,0,*target,0,0,0,0,120)
            m.write(obj+0x3600,int(right))
            m.write(m.stack,m.stop)
            m.cpu.reg_write(UC_X86_REG_EBP,m.stack-4)
            m.cpu.reg_write(UC_X86_REG_ESP,m.stack-16)
            m.cpu.reg_write(UC_X86_REG_ESI,obj)
            m.cpu.emu_start(0x6842f7,m.stop,count=1000)
            assert m.cpu.reg_read(UC_X86_REG_EIP)==m.stop
            via=list(struct.unpack("<3i",m.cpu.mem_read(obj+0x888,12)))
            apex=list(struct.unpack("<3i",m.cpu.mem_read(obj+0x8a0,12)))
            samples=[]
            for t in [0,150,350,525,699,700]:
                m.cpu.reg_write(UC_X86_REG_EBP,m.stack)
                m.cpu.reg_write(UC_X86_REG_ESP,m.stack-0x100)
                m.cpu.reg_write(UC_X86_REG_ESI,obj)
                m.cpu.reg_write(UC_X86_REG_EAX,t)
                m.cpu.emu_start(0x6846dc,0x68484a,count=5000)
                assert m.cpu.reg_read(UC_X86_REG_EIP)==0x68484a
                pos=list(struct.unpack("<3i",m.cpu.mem_read(obj+0x3700,12)))
                angle=m.read(m.stack-0x14)
                samples.append([t,*pos,angle])
            result.append(dict(right=right,target=target,via=via,apex=apex,samples=samples))
    return result


def evidence():
    """核对运行档、原客户端脚本和 EXE，列出可重复执行的调用边界和运行结果。"""
    a = original_pvf()
    installed = Archive.open(ROOT / "dnf-client/Script.pvf")
    raw, _, _, off = load_pe(ROOT / "raw-exe/DNF.exe")
    def u32(pc):
        """读取映像地址处的小端字段。"""
        return int.from_bytes(raw[off(pc):off(pc)+4], "little")
    def rtti(table):
        """从虚表反查 CompleteObjectLocator 和 TypeDescriptor。"""
        begin = off(u32(u32(table - 4) + 12) + 8)
        return raw[begin:begin + 80].split(b"\0", 1)[0].decode()
    sd = decode(a.read("data/skill/gunner.sd"))[1]
    offset = int(re.search(r"sf x offset[^0-9-]*(-?\d+)", sd, re.I)[1])
    scripts, casts = {}, []
    actors = {}
    for table, ids in [("skill/gunnerskill.lst", [59, 63, 83]),
                       ("aicharacter/aicharacter.lst", [10607,10613]),
                       ("monster/monster.lst", [60013,60014,60015,60016,60017,60018,60025]),
                       ("passiveobject/passiveobject.lst", [22222,22223,22224,22225,22226,22227,22255,22256,22257])]:
        rows = {r["id"]:r["path"] for r in registry(a, table)}
        for index in ids:
            path = rows[index]
            body = a.read(path)
            assert body == installed.read(path), path
            scripts[str(index)] = [path, sha256(body).hexdigest()]
            if index in (10607,10613):
                doc = " ".join(decode(body)[1].split())
                data = list(map(int,doc.split("[quick skill]")[1].split("[/quick skill]")[0].split()))
                stream = doc.split("[key stream]")[1].split("[/key stream]")[0].replace(chr(96),"").split()
                keys = {}
                for tag, name in zip(stream[::2],stream[1::2]):
                    if tag not in ("drop","sparrow"):
                        continue
                    key = path.rsplit("/",1)[0]+"/key/"+name.lower()
                    values = a.read(key)
                    assert values == installed.read(key), key
                    keys[tag] = [key,sha256(values).hexdigest(), " ".join(decode(values)[1].split())]
                actors[str(index)] = dict(quick=[data[i:i+2] for i in range(0,len(data),2)],keys=keys)
            if index in (59,83):
                for mode in ("dungeon","pvp"):
                    for level in (1,3):
                        static, row = split(body, mode, level)
                        casts.append(dict(skill=index, mode=mode, level=level,
                                          **record(index, level, static, row, offset)))
    weights = split(a.read(scripts["59"][0]),"dungeon",1)[0][:4]
    return dict(exe=sha256(raw).hexdigest(), pvf=sha256((load_sources()["client"]/"Script.pvf").read_bytes()).hexdigest(),
                actors=actors, scripts=scripts, casts=casts, sparrow=turn_table(), missiles=missile_flights(), draws={str(i):n for i,n in choice(weights).items()},
                muzzle=[[u32(addr+4*i) - (1<<32 if u32(addr+4*i)>0x7fffffff else 0)
                         for addr in [0xE62EB0,0xE62ECC,0xE62F20]] for i in range(7)],
                classes={f"{v:X}":rtti(v) for v in (0xD69B5C,0xD69EF4,0xD6A304,0xD817EC,0xD81B84,0xE2EC2C,0xE2F31C)})


if __name__ == "__main__":
    OUTPUT.write_text(json.dumps(evidence(), ensure_ascii=False, indent=2) + "\n")
