"""隔离执行 72 的枪弹安装、PvP 参数换算、命中和贯穿。只记录共用取值接口读取了哪些列。"""
import re
import itertools
import struct

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_ESP, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_EBP, UC_X86_REG_EIP,
)
from reference_game_windows_exe import ROOT
from reference_pvf import Archive
import test_gunner_piercing


def _table(pvf, female, pvp):
    """沿用同版 SKL 的实际地下城和决斗场等级行，另核对说明中的末项列号。"""
    name = 'atgunner' if female else 'gunner'
    text = pvf.read(f'skill/{name}/multiheadshot.skl').decode('cp949')
    part = 'pvp' if pvp else 'dungeon'
    block = text.split(f'[{part}]')[1].split(f'[/{part}]')[0]
    width, *values = map(int, re.search(r'\[level info\](.*?)\[/level info\]', block, re.S)[1].split())
    assert width == 3
    assert text.split('[level property]')[1].split('[/level property]')[0].split()[-3:] == ['-1', '2', '1']
    return [values[i:i+width] for i in range(0, len(values), width)]


def _reaction(m, bullet, target):
    """从枪弹 +1A8 取得 ATK，执行普通受击参数换算，再以事件类型 1 读取 4C9960 的停顿。"""
    info = m.call(m.read(0xD60034 + 0x1A8), bullet)
    assert info == bullet + 0x234
    m.write(0x108C9A8, 0x42C80000)  # 1% 为单位
    m.write(m.stack - 0x18, info)
    m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x90)
    m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
    m.cpu.reg_write(UC_X86_REG_EDI, bullet)
    m.cpu.reg_write(UC_X86_REG_ESI, target)
    m.cpu.emu_start(0x4C1F16, 0x4C1FB5, count=256)
    assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x4C1FB5
    scale = m.cpu.reg_read(UC_X86_REG_EAX)
    m.write(m.stack, m.stop, m.manager + 0xD000, 0, 1, 0)
    m.cpu.mem_write(m.stack + 0x14, struct.pack('<f', scale * 0.01))
    m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
    m.cpu.emu_start(0x4C9960, 0x4C998B, count=160)
    assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x4C998B
    return scale, m.cpu.reg_read(UC_X86_REG_EAX)


def multi_headshot_probe():
    """复用贯穿测试的受体、命中与 RNG。保留 6774F0、562760、679B30 及 4F97C0 原指令。"""
    fixture = test_gunner_piercing.GunnerPiercing()
    fixture.setUp()
    m, bullet, target = fixture.m, fixture.bullet, fixture.victim
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    table, actor, skill, mode = m.manager, m.manager + 0x6000, m.manager + 0xB000, m.manager + 0xC000
    m.write(actor, table)
    m.write(0x108BDD8, mode)
    m.write(skill + 0x20, 30)
    m.write(skill + 0x38, 35)
    m.write(skill + 0x40, 2)
    m.write(skill + 0x178, 20)
    m.write(0xFD28E8, 0x3F800000)
    for slot, code in [
            (0x6A0, 'b8' + skill.to_bytes(4, 'little').hex() + 'c20400'),
            (0x23C, '31c0c3'), (0x44C, '31c0c20400'), (0x638, '31c0c20400'),
            (0x3E8, '8d8100010000c3'), (0x68, '31c0c3'),
            (0x0C, 'd9eec20800'), (0xC8, 'c20400'), (0x338, '31c0c20400')]:
        stub = m.stop + 0x4000 + slot * 8
        m.write(table + slot, stub)
        m.cpu.mem_write(stub, bytes.fromhex(code))
    for addr, code in [
            (0x407070, 'c20400'),  # 状态参数向量写入
            (0x4FD250, 'c20400'),  # 预置一份普通枪弹 ATK
            (0xC5BA03, 'c3'), (0x4032F0, 'c20c00'),  # RTTI 与声音字符串
            (0x40FF90, '8b4424048b100111c20400'),  # 加入受保护整数
            (0x449F70, 'd9442404db5c24048b442404c3'),  # 浮点转整
            (0x562690, 'c22000'),  # SKL 行访问器
            (0x67A150, 'c20400'), (0x679440, 'c20800')]:  # 成功命中计数和 ANI
        m.cpu.mem_write(addr, bytes.fromhex(code))
    rows, calls, events = [], [], []

    def observe(cpu, address, size, user):
        """RTTI 仅提供本角色和空武器。记录查询时的列及等级，分开统计接触和创建阶段。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == 0xC5BA03:
            cpu.reg_write(UC_X86_REG_EAX, actor if m.read(sp) in (0x677536, 0x679BDA) else 0)
        elif address == 0x562690:
            col, level = m.read(sp + 4), m.read(sp + 8)
            calls.append((col, level))
            cpu.reg_write(UC_X86_REG_EAX, data[level - 1][col])
        else:
            events.append(address)

    for addr in (0xC5BA03, 0x562690, 0x67A150, 0x679440, 0x4F97C0, 0x562760, 0x562570):
        m.cpu.hook_add(UC_HOOK_CODE, observe, begin=addr, end=addr)
    for female in (False, True):
        for pvp in (False, True):
            data = _table(pvf, female, pvp)
            m.write(actor + 0x2414, int(female))
            m.write(mode + 0x18, 4 if pvp else 0)
            for rank in (1, 7, 20):
                for (local, stuck), base_scale in itertools.product(
                        ((True, False), (True, True), (False, False)), (0.8125, 1.375)):
                    calls.clear()
                    events.clear()
                    m.write(bullet + 0x880, 0, 60, 72, rank, 0)
                    m.write(bullet + 0x244, 20)
                    m.write(bullet + 0x3B4, 37)
                    m.cpu.mem_write(bullet + 0x3BC, struct.pack('<f', base_scale))
                    m.call(0x6774F0, bullet, 0)
                    before = list(calls)
                    m.write(bullet + 0x230, local)
                    m.write(bullet + 0x530, 1000)
                    m.write(target + 0x200, 0x11)
                    fixture.draws, fixture.events = ([0] if local else []), []
                    m.call(0x679B30, bullet, target, m.manager + 0x5000, stuck)
                    assert not fixture.draws
                    reaction = _reaction(m, bullet, target)
                    rows.append(dict(base_scale=base_scale, reaction=reaction, female=female, pvp=pvp, rank=rank, local=local, stuck=stuck,
                                     before=before, after=list(calls), events=list(events),
                                     attack=m.read(bullet+0x244), pause=m.read(bullet+0x3B4),
                                     scale=struct.unpack('<f', m.cpu.mem_read(bullet+0x3BC, 4))[0],
                                     level_scale=data[rank-1][2]))
    return rows
