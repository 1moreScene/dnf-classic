"""原 EXE 的 72BA40/72BA90、7407DD、6BC5A8 与跟随判定。仅映射本地静态映像。"""
from pathlib import Path
import hashlib
import json
import sys
from unittest.mock import patch

from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_EAX, UC_X86_REG_EDI,
                                UC_X86_REG_ESI, UC_X86_REG_EBX, UC_X86_REG_ECX)
import struct
import reference_mage_exe as mage
from reference_game_windows_exe import OriginalGameWindows

ROOT = Path(__file__).resolve().parents[1]
PROOF = ROOT / "docs/pvf-script/evidence/summoner-support.json"
CASTS = {49: "sacrificespirit", 50: "targetit", 81: "summonmonsterreckless"}
SKILLS = {30: "followme", **CASTS, **{51 + i: "sacrificespiritattack" + attr
          for i, attr in enumerate(("fire", "water", "dark", "light"))}}


def ice_period(cpu, speed):
    """6BC5A8 读取原首轴速度，执行 BC7400、截断与整数除法，截止到写入帧速之前。"""
    cpu.write(cpu.manager + 0x12, speed)
    for reg, val in ((UC_X86_REG_EBP, cpu.stack), (UC_X86_REG_ESP, cpu.stack - 0x100),
                     (UC_X86_REG_EAX, cpu.manager)):
        cpu.cpu.reg_write(reg, val)
    cpu.cpu.emu_start(0x6BC5A8, 0x6BC5D8, count=500)
    return [speed, cpu.cpu.reg_read(UC_X86_REG_EDI), cpu.read(cpu.stack - 0x10)]


def mark_clock(m):
    """执行 5D9A20 初始化与重挂，只有等级列查询返回固定的 1000 毫秒。"""
    appendage = m.manager + 0x7000
    m.cpu.mem_write(0x562690, bytes.fromhex("b8e8030000c22000"))
    timer = appendage + 0x84
    samples = []
    for times in ([0, 0, 999, 1000, 1000, 3300, 3300, 3300], [3400, 4399, 4400]):
        m.cpu.reg_write(UC_X86_REG_ECX, appendage)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x1000)
        m.write(m.stack - 0x1000 + 4, 1)
        m.cpu.emu_start(0x5D9A20, 0x5D9A63, count=80)
        flags = list(m.cpu.mem_read(timer + 8, 3))
        assert flags == [0, 1, 0]
        samples.append([[now, m.call(0xB2FAA0, timer, now) & 255] for now in times])
    assert [[v for _, v in batch] for batch in samples] == [[1,0,0,1,0,1,1,0], [1,0,1]]
    return {"flags": flags, "samples": samples}


def sacrifice_control(m):
    """执行四个 +37C 和 4A8E70 检查，替身分别供给所属对象和受控对象，保留原始 ECX。"""
    table, spirit, caster = [m.manager + i for i in (0, 0x1000, 0x2000)]
    m.write(spirit, table)
    m.write(table + 0x37C, m.stop + 0x137C)
    m.cpu.mem_write(m.stop + 0x137C, b"\xa1" + struct.pack("<I", m.manager + 0x4000) + b"\xc3")
    m.cpu.mem_write(0x4A8E70, bytes.fromhex("3b0d") + struct.pack("<I", m.manager + 0x4004)
                    + bytes.fromhex("0f94c0c3"))
    rows = []
    for skill, reg, begin, accepted, failed in (
        (52, UC_X86_REG_ESI, 0x829210, 0x829231, 0x829449),
        (51, UC_X86_REG_EBX, 0x8295B2, 0x8295D3, 0x829968),
        (53, UC_X86_REG_EDI, 0x829AA0, 0x829AC1, 0x829D6D),
        (54, UC_X86_REG_EDI, 0x829EA4, 0x829EC5, 0x82A1E2),
    ):
        for addr, value in ((accepted, 1), (failed, 0)):
            m.cpu.mem_write(addr, bytes.fromhex("b8") + struct.pack("<I", value) + b"\xc3")
        for owner, local in ((0, spirit), (caster, caster), (caster, spirit)):
            m.write(m.manager + 0x4000, owner, local)
            m.cpu.reg_write(reg, spirit)
            result = m.call(begin, 0)
            assert result == int(owner != 0 and local == spirit)
            rows.append([skill, owner == caster, local == spirit, result])
    # 82994E/829960 在调用 4FA3A0 之前压入直接来源，而非精灵本身。
    m.cpu.reg_write(UC_X86_REG_EBX, spirit)
    m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
    m.cpu.emu_start(0x82994E, 0x829960, count=16)
    top = m.cpu.reg_read(UC_X86_REG_ESP)
    assert [m.read(top + i) for i in (0, 4)] == [caster, 30550]
    return {"gates": rows, "fire": ["owner", m.read(top + 4)]}


def follow_native(m):
    """直接执行 73ED0C 翻转及 5DA180 半视野边界。替身只供给对象查询、解码与最终模式写入。"""
    def stub(address,value,cleanup=0):
        """为原调用边界返回一个整数，保留 thiscall 参数弹栈数。"""
        cell=m.manager+0x9000+(address&0xfff)
        m.write(cell,value)
        m.cpu.mem_write(address,b"\xa1"+struct.pack("<I",cell)+b"\xc2"+struct.pack("<H",cleanup))
    toggles=[]
    for active in (0,1):
        stub(0x72C3E0,active)
        for reg,val in ((UC_X86_REG_EBP,m.stack),(UC_X86_REG_ESP,m.stack-0x1000),
                        (UC_X86_REG_EDI,30),(UC_X86_REG_ESI,m.manager),(UC_X86_REG_EBX,0)):
            m.cpu.reg_write(reg,val)
        m.cpu.emu_start(0x73ED0C,0x73ED36,count=50)
        toggles.append(m.read(m.stack-16))
    assert toggles==[1,0]
    table,monster,appendage,source,result=(m.manager+n for n in [0,0x1000,0x5000,0x6000,0x7000])
    m.write(appendage+0x70,monster)
    m.write(monster,table)
    m.write(source+0x10,m.manager+0x8000)
    for entry in (8,0x23c,0x5d8,0x618):
        m.write(table+entry,m.stop+entry)
    stub(m.stop+0x5d8,source)
    m.cpu.mem_write(m.stop+0x618,bytes.fromhex("8b442404a3")+struct.pack("<I",result)+bytes.fromhex("c20400"))
    m.cpu.mem_write(0x402180,bytes.fromhex("8b01c3"))
    cases=[]
    for sight in (0,400,401):
        m.write(monster+0x2558,sight)
        for mode in (4,24):
            m.write(monster+0x22dc,mode)
            for state in (0,1):
                stub(m.stop+0x23c,state)
                for distance in (sight//2,sight//2+1):
                    stub(m.stop+8,distance,8)
                    m.write(result,0)
                    m.call(0x5DA180,appendage,0)
                    assert m.read(result)==(24 if distance>sight/2 and mode!=24 and state==0 else 0)
                    cases.append([sight,mode,state,distance,m.read(result)])
    # +1C 武器、+00 浮点伤害、+08 固伤、+EC 动作反应都能唤起反击，须同时有主人和来源。
    attacker, attack = m.manager + 0xB000, m.manager + 0xC000
    m.write(attacker, table)
    for entry, value in ((0x37C, source), (0x1A8, attack), (0x2B8, attacker)):
        m.write(table + entry, m.stop + entry)
        stub(m.stop + entry, value)
    m.cpu.mem_write(0x438B60, bytes.fromhex("d901c3"))
    m.cpu.mem_write(0x5DB5F0, bytes.fromhex("8b442404a3")+struct.pack("<I",result)+bytes.fromhex("c20400"))
    reactions = []
    for owner, target in ((0, attacker), (source, 0), (source, attacker)):
        stub(m.stop + 0x2B8, target)
        for field in (None, 0x1C, 0, 8, 0xEC):
            m.cpu.mem_write(attack, bytes(0x100))
            if field is not None:
                m.write(attack + field, 0x3F800000 if field == 0 else 1)
            m.write(result, 0)
            m.call(0x5DB6D0, appendage, owner, attacker, 0, 0)
            reaction = m.read(result) == attacker
            assert reaction == bool(owner and target and field is not None), (owner,target,field,reaction,m.read(result))
            reactions.append([owner == source, target == attacker, field, reaction])
    return {"toggles":toggles,"mode":cases, "defense": reactions}


def collect():
    """施法向量只替换资料查询和出队端，四种派生选择完全由原指令与只读表决定。"""
    cpu = OriginalGameWindows()
    pvf = ROOT / "dnf-client/Script.pvf"
    archive = mage.Archive.open(pvf)
    with patch.object(mage, "SPELLS", CASTS):
        states = mage.casting_arguments()
    rows = []
    for index in [900, *range(60005, 60011), *range(60020,60025), 60030]:
        rows.append([index, cpu.call(0x72BA40, 0, index, 1) & 255,
                     cpu.call(0x72BA90, 0, index)])
    assert {i: sid for i, valid, sid in rows if valid} == {60006:52,60007:51,60008:53,60009:54}
    assert all(sid != 0xFFFFFFFF if ok else sid == 0xFFFFFFFF for _, ok, sid in rows)
    periods = [ice_period(cpu, speed) for speed in (100,300,550,1000)]
    assert periods == [[100,200,1],[300,166,1],[550,125,1],[1000,50,4]]
    skills = {}
    for sid, name in sorted(SKILLS.items()):
        path = "skill/mage/" + name + ".skl"
        skills[str(sid)] = {"file": path, "static": mage.static_columns(archive,path),
                            "level_1": mage.level_columns(archive,path,1),
                            "level_10": mage.level_columns(archive,path,10)}
    for row in states:
        sid = row["skill"]
        out = row["output"]
        assert out["state"] == 10 and out["priority"] == 1
        assert out["arguments"] == [0,0,sid,row["prepare"],row["static"][2 if sid==49 else 0],
                                    {49:3,50:0,81:2}[sid],4,4]+([1000,1000,-1,0,1] if row["state"]==6 else [])
    return dict(exe=hashlib.sha256((ROOT/"raw-exe/DNF.exe").read_bytes()).hexdigest(),
                pvf=hashlib.sha256(pvf.read_bytes()).hexdigest(), skills=skills,
                selection=rows, periods=periods, casts=states,mark=mark_clock(cpu),
                sacrifice=sacrifice_control(cpu),follow=follow_native(cpu))


def test_summoner_support_native():
    """原输入表、原指令重放和已审查结果必须逐字段相同。"""
    assert collect() == json.loads(PROOF.read_text(encoding="utf-8"))


if __name__ == "__main__":
    if "--write" in sys.argv:
        PROOF.write_text(json.dumps(collect(),ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
    test_summoner_support_native()
    print("召唤师辅助技能的 24 组施法、13 组精灵筛选、4 组冰柱时钟、11 组印记时钟、12 组献祭控制权和 41 组跟随判定通过。")
