"""复核女枪超温重火器的原始技能表、修正范围、逐次消耗与 1A 开关。"""
from __future__ import annotations

import json
from pathlib import Path
import re
import struct
from zipfile import ZipFile

from gunner_common_evidence import Archive, ROOT, decode, load_pe, original_pvf, registry, sha
from reference_game_windows_exe import OriginalGameWindows
from common_skill_resources import parse
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX,
                               UC_X86_REG_EBX, UC_X86_REG_EDX,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_EDI, UC_X86_REG_ESP)

REPORT = ROOT / 'docs/pvf-script/evidence/at_launcher_overheat.json'
SERVER = Path.home() / 'Downloads/源码/Citris60-Server-src-20261206.zip'


def float_bits(value):
    """按单精度写入原有的技能系数和潜能爆发增量。"""
    return struct.unpack('<I', struct.pack('<f', value))[0]


def original_samples(targets, wear, levels, coefficient):
    """执行实际 4974D0、705590、4DEF70 和 705660。外部对象只提供字段、技能读取和附加是否存活。"""
    m = OriginalGameWindows()
    table, owner, passive, active, nodes, buff, result, packet = (
        m.manager + n for n in (0, 0x1000, 0x6000, 0x7000, 0x8000, 0x9000, 0xA000, 0xB000))
    # 4974D0 的一个桶，放入 DD4D54 的全部键。原函数自行比较、沿链向前与检查尾节点。
    m.write(0x10DD5CC + 8, nodes)
    m.write(0x10DD5CC + 0x14, nodes + 0x200)
    m.write(0x10DD5CC + 0x20, 0, 1)
    m.write(nodes + 0x200, nodes + 16, nodes)
    for i, skill in enumerate(sorted(targets), 1):
        m.write(nodes + 16 * i, nodes + 16 * (i + 1) if i < len(targets) else nodes, 0, skill, skill)
    m.write(owner, table)
    m.write(owner + 0x34F0, buff)
    m.write(buff, table)
    m.write(0x10923B0, 1000)
    m.write(0x10923B8, float_bits(coefficient))
    m.write(0xFC5CAC, 1, packet, 0)
    m.write(table + 0x670, m.stop + 0x100)
    m.write(table + 0x6A0, m.stop + 0x200)
    m.write(table + 0x68, m.stop + 0x300)
    # 读写替身只驻留于测试 CPU，保留原始分支、浮点运算、两次截断和 5E0940 写入。
    for address, code in ((0x402180, '8b01c3'), (0x438B60, 'd901c3'),
                          (m.stop + 0x100, '8b4104c20400'), (m.stop + 0x200, 'c20400'),
                          (m.stop + 0x300, '8b4104c3'), (0x562690, 'c22000'),
                          (0x4A8E70, '8b4108c3'), (0x5C37C0, 'c21000')):
        m.cpu.mem_write(address, bytes.fromhex(code))
    m.cpu.mem_write(m.stop, bytes.fromhex('dd1d') + struct.pack('<I', result))
    columns, emitted = [], []

    def boundary(cpu, address, size, user):
        """检查 +670/+6A0 的索引及 562690 的整组参数，记录 5C37C0 实际发送的单字节。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == m.stop + 0x100:
            assert m.read(sp + 4) == 93
        elif address == m.stop + 0x200:
            cpu.reg_write(UC_X86_REG_EAX, passive if m.read(sp + 4) == 93 else active)
        elif address == 0x562690:
            assert cpu.reg_read(UC_X86_REG_ECX) == passive
            column, rank, source, first, last, category, a, b = struct.unpack(
                '<iiIiiiii', cpu.mem_read(sp + 4, 32))
            assert (rank, source, first, last, category, a, b) == (level, owner, -1, -1, 13, 0, 0)
            columns.append(column)
            cpu.reg_write(UC_X86_REG_EAX, row[column])
        elif address == 0x5C37C0:
            assert struct.unpack('<4I', cpu.mem_read(sp + 4, 16)) == (93, packet, 1, 1)
            emitted.append(m.read(packet) & 0xff)

    for pc in (m.stop + 0x100, m.stop + 0x200, 0x562690, 0x5C37C0):
        m.cpu.hook_add(UC_HOOK_CODE, boundary, begin=pc, end=pc)
    rows = []
    for skill, cost in wear.items():
        m.write(active + 0x1B0, cost)
        for mode, level, sealed, boost in (
                (0, 0, 0, 0.), (0, 1, 0, 0.), (0, 5, 1, .25), (0, 5, 0, .25), (1, 5, 0, 0.)):
            row = levels[mode][level - 1] if level else None
            m.write(owner + 4, level)
            m.write(owner + 0x3D18, sealed)
            m.write(owner + 0x34FC, float_bits(boost))
            m.write(buff + 4, int(boost > 0))
            columns.clear()
            m.call(0x705590, owner, skill)
            assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
            m.cpu.emu_start(m.stop, m.stop + 6, count=1)
            rate = struct.unpack('<d', m.cpu.mem_read(result, 8))[0]
            wear_rate = m.call(0x705660, owner, skill, result + 8)
            assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
            assert columns == ([1, 0] if level and not sealed and skill in targets else [])
            rows.append([skill, mode, level, sealed, boost, rate, wear_rate])
    toggles = []
    for controlling in (0, 1):
        for level in (0, 1):
            for old in (0, 1):
                for current in (0, 1):
                    emitted.clear()
                    m.write(owner + 4, level, controlling)
                    m.write(owner + 0x3D18, old)
                    m.write(passive + 0x338, current)
                    for register, value in ((UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x200),
                                            (UC_X86_REG_ESI, owner)):
                        m.cpu.reg_write(register, value)
                    m.cpu.emu_start(0x71AB36, 0x71ABC5, count=250)
                    assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x71ABC5
                    assert emitted == ([current] if controlling and level and old != current else [])
                    if emitted:
                        m.write(m.stack + 0xC, packet)
                        m.cpu.reg_write(UC_X86_REG_EAX, 93)
                        m.cpu.emu_start(0x708C71, 0x708C90, count=15)
                        assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x708C90
                    toggles.append([controlling, level, old, current, emitted.copy(), m.read(owner + 0x3D18)])
    # 7012D0 调用公共换房和读取当前时钟，保留装填数时仍将上次发送的封印位归零。
    m.cpu.mem_write(0x4EC6B0, bytes.fromhex('c20c00'))
    m.cpu.mem_write(0xBC3B90, bytes.fromhex('b8e8030000c3'))
    m.write(owner + 0x3D18, 1)
    m.write(passive + 0x338, 1)
    m.call(0x7012D0, owner, 0, 1, 0)
    assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
    assert m.read(owner + 0x3D18) == 0 and m.read(passive + 0x338) == 1
    return rows, toggles


def equipment_and_layers():
    """执行构造器原男女分支。只初始化 +2414、原栈及所需的身体指针，不用名称推断附层。"""
    m = OriginalGameWindows()
    owner = m.manager + 0x1000
    observations = []

    def step(start, end, reg):
        """在选择后的第一个消费指令前停止，取原始栈或寄存器。"""
        for key, value in ((UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x200),
                           (UC_X86_REG_ESI, owner), (UC_X86_REG_EAX, owner), (UC_X86_REG_ECX, 0)):
            m.cpu.reg_write(key, value)
        m.cpu.emu_start(start, end, count=32)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == end
        return m.cpu.reg_read(reg)

    for female in (0, 1):
        m.write(owner + 0x2414, female)
        names = []
        for a, b in ((0x70FF3E, 0x70FF52), (0x70FF99, 0x70FFAD),
                     (0x70FD01, 0x70FD15), (0x70FD57, 0x70FD6B),
                     (0x70FDAD, 0x70FDC1), (0x70FE03, 0x70FE17),
                     (0x70FE59, 0x70FE6D), (0x70CFA4, 0x70CFB8),
                     (0x71A061, 0x71A075), (0x728B00, 0x728B14)):
            ptr = step(a, b, UC_X86_REG_ECX if a == 0x728B00 else UC_X86_REG_EAX)
            names.append(bytes(m.cpu.mem_read(ptr, 256)).decode(
                'utf-16le', errors='replace').split(chr(0), 1)[0])
        dx = step(0x70FFD9, 0x70FFFB, UC_X86_REG_EBX)
        dz = m.read(m.stack - 0x14)
        glow_frame = step(0x71D29E, 0x71D2B4, UC_X86_REG_EDX)
        glow_layer = step(0x71D2D6, 0x71D2F9, UC_X86_REG_EAX)
        step(0x71D377, 0x71D395, UC_X86_REG_EAX)
        offset = [struct.unpack('<i', m.cpu.mem_read(m.stack - i, 4))[0] for i in (0x18, 0x10)]
        step(0x711D53, 0x711D6C, UC_X86_REG_ECX)
        extruder = struct.unpack('<i', m.cpu.mem_read(owner + 0x39F8, 4))[0]
        observations.append(dict(job=5 if female else 2, names=names, muzzle=[dx, dz],
                                 glow_frame=glow_frame, glow_layer=glow_layer, offset=offset,
                                 extruder=extruder))
    # 67AB45 仅替换当前装备记录查询和 4AE1F0 乘法的边界，记录原程序选择的倍率位形。
    table, beam, item = m.manager, owner + 0x4000, owner + 0x5000
    m.write(owner, table)
    m.write(item, table)
    m.write(table + 0x44C, m.stop + 0x10)
    m.write(table + 0x18, m.stop + 0x20)
    m.cpu.mem_write(m.stop + 0x10, bytes.fromhex('8b4104c20400'))
    m.cpu.mem_write(m.stop + 0x20, bytes.fromhex('8bc1c3'))
    m.cpu.mem_write(0x4AE1F0, bytes.fromhex('c20400'))
    effects, slots, samples = [], [], []

    def inspect(cpu, address, size, user):
        """检查原调用的装备槽和倍率接收者，未触发时不创建替代样本。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == m.stop + 0x10:
            slots.append(m.read(sp + 4))
        else:
            assert cpu.reg_read(UC_X86_REG_ECX) == beam + 0x234
            effects.append(m.read(m.read(sp + 4)))

    for point in (m.stop + 0x10, 0x4AE1F0):
        m.cpu.hook_add(UC_HOOK_CODE, inspect, begin=point, end=point)
    for limit, elapsed in ((0, 0), (800, 799), (800, 800), (670, 670)):
        for weapon in (0, 32232, 32239):
            slots.clear()
            effects.clear()
            m.write(beam + 0x87C, owner, limit, elapsed)
            m.write(owner + 4, item if weapon else 0)
            m.write(item + 8, weapon)
            m.cpu.reg_write(UC_X86_REG_ESI, beam)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x200)
            m.cpu.emu_start(0x67AB45, 0x67ABA1, count=80)
            assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x67ABA1
            samples.append([limit, elapsed, weapon, slots.copy(), effects.copy()])
    return observations, samples


def layer_arguments():
    """执行各段原入口压栈至 +104，保留第七参和末参。另用原虚表执行女枪 62 三次空指针挂接。"""
    m = OriginalGameWindows()
    owner = m.manager + 0x1000
    m.write(owner, 0xDF2844)
    m.write(owner + 0x2414, 1)
    m.cpu.reg_write(UC_X86_REG_ESI, owner)
    m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
    m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x200)
    m.cpu.reg_write(UC_X86_REG_EDI, 0xFFFFFFFF)
    layers = []

    def before(cpu, address, size, user):
        """原 4A8C30 自行判断空值，记录层号、动画指针、第七参和末参。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        assert cpu.reg_read(UC_X86_REG_ECX) == owner
        params = struct.unpack('<10i', cpu.mem_read(sp + 4, 40))
        layers.append([params[i] for i in (0, 1, 6, 9)])

    m.cpu.hook_add(UC_HOOK_CODE, before, begin=0x4A8C30, end=0x4A8C30)
    m.cpu.emu_start(0x71A088, 0x71A1B4, count=300)
    assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x71A1B4
    calls = [
        (0x70CFF6, 0x70D019), (0x71D3B1, 0x71D3C6), (0x71D3E9, 0x71D3FE),
        (0x71D40C, 0x71D421), (0x71D4A8, 0x71D4BD), (0x71D4F5, 0x71D50A),
        (0x711F1C, 0x711F31), (0x711F4E, 0x711F65), (0x711F79, 0x711F90),
        (0x71F17D, 0x71F198), (0x71F1B7, 0x71F1CE), (0x712189, 0x71219E),
        (0x7121B2, 0x7121C9), (0x71F253, 0x71F268), (0x71F27C, 0x71F293),
        (0x71F344, 0x71F359), (0x71F36D, 0x71F384), (0x71235B, 0x712370),
        (0x712392, 0x7123A8), (0x7123C9, 0x7123E0), (0x7123F4, 0x71240B),
        (0x71241F, 0x712436), (0x71244A, 0x712461), (0x712475, 0x71248C),
        (0x7124A8, 0x7124BF), (0x71683A, 0x71684D), (0x71685B, 0x71686E),
        (0x7090CF, 0x7090E6), (0x709151, 0x709168), (0x7091C1, 0x7091D7),
        (0x71D57C, 0x71D5A1), (0x70FA2A, 0x70FA4B), (0x70FA5C, 0x70FA6F),
    ]
    flags = {}
    for start, end in calls:
        assert m.read(end + 2) == 0x104
        m.cpu.reg_write(UC_X86_REG_EDI, 0)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x200)
        m.cpu.emu_start(start, end, count=30)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == end
        assert m.cpu.reg_read(UC_X86_REG_ESP) == m.stack - 0x228
        params = struct.unpack('<10i', m.cpu.mem_read(m.stack - 0x228, 40))
        flags[f'{end:X}'] = [params[6], params[9]]
    return dict(cast=layers, flags=flags)


def recoil_samples():
    """按真实状态分派、速度阈值与排队门重放 39、40 的共用后坐。"""
    m = OriginalGameWindows()
    owner, axis = m.manager + 0x1000, m.manager + 0x8000
    record = axis + 8
    m.write(owner, 0xDF2844)
    m.write(owner + 0xC8, axis)
    m.write(owner + 0x1E20, 30)
    m.write(owner + 0xB4, 0x211)
    m.write(record, 0xD23820)
    m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
    requests = []

    def arguments(cpu, address, size, user):
        """检查状态请求参数，仍由 4FC5B0 判断该席是否有控制权。"""
        assert cpu.reg_read(UC_X86_REG_ECX) == owner
        args = struct.unpack('<5I', cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP) + 4, 20))
        assert args == (0, 0, 0, 0, 0)
        requests.append(args)

    m.cpu.hook_add(UC_HOOK_CODE, arguments, begin=0x4FC5B0, end=0x4FC5B0)

    def update(skill, local=1, enabled=1, pending=-1, priority=0):
        """执行 71ACD1 的原跳转表，返回是否请求、是否接受。"""
        requests.clear()
        m.write(0x10DC134, owner if local else owner + 1)
        m.write(owner + 0x3414, skill)
        m.write(owner + 0x480, enabled, pending)
        m.write(owner + 0x498, priority)
        m.cpu.reg_write(UC_X86_REG_ESI, owner)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.cpu.emu_start(0x71ACD1, 0x720F07, count=200)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x720F07
        return [len(requests), int(m.read(owner + 0x484) == 0)]

    boundary, steps = [], []
    for skill in (39, 40, 71):
        for v in (-5.001, -5, -1e-6, 0, 1e-6, 5, 5.001):
            m.write(record + 0x10, float_bits(v))
            for local in (0, 1):
                boundary.append([skill, v, local, *update(skill, local)])
    m.write(record + 0x10, 0)
    gates = [update(39, enabled=0), update(39, pending=5), update(40, pending=2, priority=1),
             update(40, pending=2)]
    # 在 70D04D 与 70CF3A 的 +4B0 边界读取原实际参数。521A60 后按两种帧间隔推进水平轴。
    for skill, held, limit in ((39, 0, 0), (39, 0, 670), (39, 191, 670),
                                (39, 670, 670), (40, 0, 0)):
        m.cpu.reg_write(UC_X86_REG_ESI, owner)
        m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x200)
        m.write(owner + 0x37E4, limit)
        m.write(m.stack - 0x14, held)
        start, end = (0x70D01F, 0x70D04D) if skill == 39 else (0x70CF24, 0x70CF3A)
        m.cpu.emu_start(start, end, count=150)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == end
        params = struct.unpack('<6i', m.cpu.mem_read(m.cpu.reg_read(UC_X86_REG_ESP), 24))
        assert params[:1] + params[2:] == (0, 0, 0, -500, 1)
        for sign in (-1, 1):
            for dt in (10, 16):
                m.write(record + 0x10, float_bits(sign * params[1]))
                m.write(record + 0x1C, sign * params[4])
                m.call(0x521A60, axis, 0)
                span = m.read(record + 0x28)
                for now in range(dt, 1000, dt):
                    m.call(0x520B50, axis, 0, dt)
                    assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
                    if update(skill)[1]:
                        steps.append([skill, held, limit, sign * params[1], span, dt, now,
                                      struct.unpack('<f', m.cpu.mem_read(record + 0x10, 4))[0]])
                        break
                else:
                    raise AssertionError((params, sign, dt))
    return dict(boundary=boundary, gates=gates, steps=steps)


def collect():
    """核对原始和已安装的 SKL，查找所有直接调用并保存可重放的隔离样本。"""
    raw, _, sections, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert struct.unpack_from('<I', raw, offset(0xDF2844 + 0x6E8))[0] == 0x705660
    start, end = [struct.unpack_from('<I', raw, offset(a))[0] for a in (0x71A879, 0x71A8C4)]
    targets = list(struct.unpack_from(f'<{(end - start) // 4}i', raw, offset(start)))
    _, _, rva, size, file_offset = sections[0]
    calls = []
    for match in re.finditer(b'\xe8', raw[file_offset:file_offset + size]):
        site = 0x400000 + rva + match.start()
        if site + 5 + struct.unpack_from('<i', raw, offset(site) + 1)[0] == 0x705590:
            calls.append(f'{site:X}')
    source = original_pvf()
    client = Archive.open(ROOT / 'dnf-client/Script.pvf')
    table = 'skill/atgunnerskill.lst'
    skills = {v['id']: v['path'] for v in registry(source, table)}
    scripts = {}
    wear = {}
    for skill in [*targets, 34, 45, 71, 93, 97]:
        path = skills[skill]
        body = source.read(path)
        assert client.read(path) == body
        scripts[path] = sha(body)
        if match := re.search(r'\[durability decrease rate\]\s+(\d+)', decode(body)[1]):
            wear[skill] = int(match[1])
    assert set(targets) <= set(wear)
    selections, laser_cannon = equipment_and_layers()
    attached = sorted(p for p in source.by_path if p.startswith((
        'character/gunner/effect/animation/extruder/',
        'character/gunner/effect/animation/subweapon/laserrifleeffect/',
    )) or p.startswith('passiveobject/character/gunner/') and 'ancienttrigger' not in p and ('laser' in p or 'extruder' in p))
    actors = {}
    for directory in ('animation', 'atanimation'):
        for motion in ('extruderready', 'extrudercharge', 'extrudershoot',
                       'subweaponfrontrapid1', 'subweaponfrontrapid2', 'subweaponfrontonce2'):
            path = f'character/gunner/{directory}/{motion}.ani'
            attached.append(path)
            frames = parse(source.read(path))['frames']
            actors[path] = [{v['tag']: v['value']['value'] for v in frame['parameters']
                             if v['tag'] in ('[DELAY]', '[DAMAGE TYPE]')} for frame in frames]
    attached.extend([
        'character/gunner/atgunner.chr',
        'character/gunner/gunner.chr',
        'equipment/character/atgunner.lay',
        'equipment/character/gunner.lay',
        'equipment/character/gunner/at_custom/skill_subweaponstuckdown/stay.ani',
        'equipment/character/gunner/custom/skill_subweaponstuckdown/stay.ani',
        'equipment/character/gunner/weapon/hcannon/cann_nickel.equ',
    ])
    for choice in selections:
        attached.extend('character/gunner/' + p.lower() for p in choice['names'][2:8])
        attached.append('equipment/' + choice['names'][-1].lower())
    for path in (*attached, skills[41], skills[62], skills[89], table, 'etc/etcparameter.etc'):
        body = source.read(path)
        assert client.read(path) == body
        scripts[path] = sha(body)
    coefficient = float(re.search(r'\[skill durability decrease rate\]\s+([.\d]+)', decode(body)[1])[1])
    levels = []
    overheat = decode(source.read(skills[93]))[1]
    for block in re.findall(r'\[level info\](.*?)\[/level info\]', overheat, re.S):
        width, *data = map(int, block.split())
        assert width == 2 and len(data) % width == 0
        levels.append([data[i:i + width] for i in range(0, len(data), width)])
    samples, toggles = original_samples(targets, wear, levels, coefficient)
    ranges = [(0x71A878, 0x71A8CD), (start, end), (0x705590, 0x705704),
              (0x7012D0, 0x701408), (0x71AB36, 0x71ABC5), (0x708C71, 0x708CAE), (0x67B440, 0x67B626),
              (0x4DEF70, 0x4DF043), (0x4E9D8F, 0x4E9DD6), (0x4F8E50, 0x4F8EBB),
              (0x945CFC, 0x945D91), (0x4974D0, 0x497560), (0x4AE1F0, 0x4AE262),
              (0x71A058, 0x71A1B4), (0x70414C, 0x70416A), (0x4BBD80, 0x4BBDF8),
              (0x4A8C30, 0x4A8D61), (0xADE670, 0xADE708), (0x4C91BE, 0x4C9251),
              (0x70902C, 0x7091DD), (0x716832, 0x716874), (0x71D570, 0x71D5A7),
              (0x70FA2A, 0x70FA75), (0x728948, 0x728BF8), (0x71AABB, 0x71AB01),
              (0x70FC46, 0x710031), (0x71D1CE, 0x71D51F), (0x72266C, 0x722A18),
              (0x67B020, 0x67B410), (0x70FA84, 0x70FB77), (0x70CE99, 0x70D1F4),
              (0x4A8980, 0x4A8B7B), (0x4A69C0, 0x4A6A01), (0xD23814, 0xD23830),
              (0x71ACD1, 0x71ACF3), (0x72868C, 0x728738), (0x71DB4F, 0x71DB9D),
              (0x4FC5B0, 0x4FC6B7), (0x4A8E70, 0x4A8E8F), (0x4A8EB0, 0x4A8F01),
              (0x43F720, 0x43F749), (0xBC7400, 0xBC742A), (0x521A60, 0x521AD0),
              (0x522D60, 0x522E19), (0x520B50, 0x520F5B), (0x4C9040, 0x4C9100), (0x67A280, 0x67AC41), (0x7060B0, 0x7063D3),
              (0x711CDA, 0x7126DB), (0x71F121, 0x71F410), (0x7245A3, 0x7248A0)]
    return dict(exe_sha256=sha(raw), original_pvf_sha256=sha(source.data), scripts=scripts,
                ranges={f'{a:X}..{b:X}': sha(raw[offset(a):offset(b)]) for a, b in ranges},
                actors=actors, selections=selections, laser_cannon=laser_cannon,
                recoil=recoil_samples(), layers=layer_arguments(), calls=calls, targets=targets, samples=samples, toggles=toggles)


def server_sources():
    """只对本地源码压缩包内的中继与装备磨损文件取散列。"""
    with ZipFile(SERVER) as archive:
        return {name: sha(archive.read(name)) for name in archive.namelist()
                if name.endswith(('/PeerRelayServer.cs', '/EquipmentDurabilityHandlers.cs'))}


if __name__ == '__main__':
    report = collect()
    report['server'] = server_sources()
    REPORT.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    print(report['targets'], len(report['samples']), len(report['toggles']))
