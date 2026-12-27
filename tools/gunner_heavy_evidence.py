"""男神枪手状态 20/26、抓取轨迹与 CNGunnerSubWeaponBullet 的固定版本证据。"""
from __future__ import annotations

import hashlib
import json
import struct
import sys

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI,
                               UC_X86_REG_ESP)
from exe_disasm import ROOT, load_pe
sys.path.insert(0, str(ROOT / 'tests'))
from reference_game_windows_exe import OriginalGameWindows
from reference_gunner_melee_exe import skill_data
from reference_pvf import Archive

REPORT = ROOT / 'docs/pvf-script/evidence/gunner-heavy.json'


def draw_rates(pvf):
    """执行 70F3D0…70F506，提供时长、技能列和已经过装备重算的攻速，在 +4BC 调用前读实参。"""
    m = OriginalGameWindows()
    table, owner, skill, motion = [m.manager + n for n in (0, 0x1000, 0x6000, 0x7000)]
    m.write(table + 0x4C8, m.stop + 0x100)
    for address, code in ((0x402180, '8b01c3'), (0xAD8630, '8b01c3'),
                          (m.stop + 0x100, '8b4104c20400'),
                          (0x562570, '8b4104c20800'), (0x562690, '8b4108c22000')):
        m.cpu.mem_write(address, bytes.fromhex(code))
    m.write(owner + 0xD8, motion)
    calls = []

    def record(cpu, address, size, user):
        """记录原调用的来源和列号，避免测试用预置值遮蔽错误取列。"""
        if address in (m.stop + 0x100, 0x562570, 0x562690):
            calls.append((address, m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)))

    m.cpu.hook_add(UC_HOOK_CODE, record)
    rows = []
    for index, name in ((12, 'gatling'), (13, 'flamethrower'), (14, 'aerialgatling')):
        _, levels, static = skill_data(pvf, 'skill/gunner/' + name + '.skl')
        m.write(skill, 0, static[1], levels[1])
        m.write(owner + 0x3414, index)
        for phase in (0, 1):
            m.write(owner + 0x35B8, phase)
            for speed in (920, 1000, 1010, 1020, 1135):
                m.write(owner, table, speed)
                m.write(motion, 380)
                calls.clear()
                for register, value in ((UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x100),
                                        (UC_X86_REG_ESI, owner), (UC_X86_REG_EBX, skill),
                                        (UC_X86_REG_EAX, 5)):
                    m.cpu.reg_write(register, value)
                m.cpu.emu_start(0x70F3D0, 0x70F506, count=500)
                assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x70F506
                if index == 14 or phase == 1:
                    assert not calls
                else:
                    assert calls == [(m.stop + 0x100, 3), (0x562690 if index == 12 else 0x562570, 1)]
                rate = m.read(m.cpu.reg_read(UC_X86_REG_ESP) + 12)
                rows.append([index, phase, speed, 380, rate])
    return rows


def contact_offsets():
    """从受体 13 回调走原 +68、+24、计时器开关与重启，最后执行原两轴位移。"""
    m = OriginalGameWindows()
    table, owner, victim, effect, group, vector, now = [
        m.manager + offset for offset in (0, 0x1000, 0x5000, 0x6000, 0x7000, 0x7100, 0x7200)]
    m.write(effect, 0xDD5524)
    m.write(effect + 0x70, owner)
    m.write(group + 4, vector, vector + 4)
    m.write(vector, effect)
    for offset, code in ((0x2C, '8b4104c20400'), (0x3E8, '8b4108c3'), (0xCC, '8b4104c3')):
        stub = m.stop + offset * 8
        m.write(table + offset, stub)
        m.cpu.mem_write(stub, bytes.fromhex(code))
    # 只提供时间来源与整数字段存储，保留 729440、BC3CB0、BC3C70、BC3BF0 和两处读取。
    for address, code in ((0x402180, '8b01c3'), (0xBC3F30, '8b4424048b000901c20400'),
                          (0xBC3ED0, '8b4424048b002101c20400'), (0x404540, '8b4424048b008901c20400')):
        m.cpu.mem_write(address, bytes.fromhex(code))
    load_time = bytes.fromhex('a1') + struct.pack('<I', now)
    m.cpu.mem_write(0xBD05E0, load_time + bytes.fromhex('c3'))
    m.cpu.mem_write(0x4106C0, load_time + bytes.fromhex('f7d8894118c20400'))

    def run(start, end, source):
        """两个片段分别以受体和附加对象为 ESI，调用者设置原 STUCK 字段。"""
        for register, value in ((UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x200),
                                (UC_X86_REG_EAX, 0), (UC_X86_REG_EBX, 0),
                                (UC_X86_REG_ESI, source), (UC_X86_REG_EDI, owner)):
            m.cpu.reg_write(register, value)
        m.cpu.emu_start(start, end, count=1000)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == end

    rows = []
    for right in (0, 1):
        for active, flags in ((0, 1), (1, 0), (1, 1)):
            for stuck in (0, 1):
                m.write(owner, table, right)
                m.write(victim, table, flags, group)
                m.write(effect + 0x50, active)
                m.write(effect + 0x9C, 0)
                m.write(m.stack + 0xB, stuck)
                for at, samples in ((100, (100, 149, 150, 151)), (200, ()), (230, (251, 281))):
                    m.write(now, at)
                    run(0x94478D, 0x9447BA, victim)
                    for t in samples:
                        m.write(now, t)
                        m.write(m.stack - 4, 0)
                        run(0x5D1114, 0x5D1155, effect)
                        dx = struct.unpack('<i', m.cpu.mem_read(m.stack - 4, 4))[0]
                        dz = m.cpu.reg_read(UC_X86_REG_EDI)
                        rows.append([right, active, flags, stuck, at, t, dx, dz])
    return rows


def aerial_positions():
    """执行 5D11C0 和 5D0F18 的原始位移计算，边界只提供计时、身高、朝向与可通行结果。"""
    m = OriginalGameWindows()
    table, actor, victim, effect = [m.manager + offset for offset in (0, 0x1000, 0x6000, 0x7000)]
    m.write(effect + 4, victim)
    m.write(effect + 0x70, actor)
    m.cpu.mem_write(0xBC3E90, b'\xc2\x04\x00')
    for offset, code in [(0x98, '33c0c3'), (0x9C, '33c0c3'), (0xB8, '8b4108c20c00'),
                         (0xCC, '8b4104c3'), (0xF0, '8b4104c3')]:
        target = m.stop + 0x100 + 16 * offset
        m.write(table + offset, target)
        m.cpu.mem_write(target, bytes.fromhex(code))

    def run(start, end, elapsed):
        """时间由 EDI 提供，要求原指令完整抵达本段末尾。"""
        for register, value in [(UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack - 0x100),
                                (UC_X86_REG_ECX, effect), (UC_X86_REG_ESI, effect),
                                (UC_X86_REG_EDI, elapsed)]:
            m.cpu.reg_write(register, value)
        m.cpu.emu_start(start, end, count=1000)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == end

    rows = []
    for height in (85, 116):
        for right in (0, 1):
            for allowed in (0, 1):
                m.write(actor, table, right)
                m.write(victim, table, height, allowed)
                run(0x5D11C0, 0x5D12DA, 0)
                close = m.read(actor + 0x37AC)
                assert close == 1 - allowed
                for age in (0, 11, 202, 409, 410, 539, 540, 609, 610, 623, 649, 650, 789, 790, 1234):
                    run(0x5D0F18, 0x5D1114, age)
                    xyz = (m.read(m.stack - 4), m.read(m.stack - 8), m.cpu.reg_read(UC_X86_REG_EAX))
                    x, y, z = struct.unpack('<3i', struct.pack('<3I', *xyz))
                    rows.append([height, right, close, age, x, y, z])
    return rows


def collect():
    """代码范围按左闭右开取摘要，状态分派、虚表、资源和轨迹可以独立复查。"""
    raw, _, _, off = load_pe(ROOT / 'raw-exe/DNF.exe')
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    ranges = dict(knee_input=(0x721739, 0x7218DF), knee_enter=(0x70D7B0, 0x70DBD8),
                  contact=(0x70A6A7, 0x70A7B6), bind=(0x7293D0, 0x729540),
                  follow=(0x5D0EB0, 0x5D11B6), launch=(0x5D11C0, 0x5D12DA),
                  bounce=(0x5D1380, 0x5D14F8), impact=(0x729440, 0x729466),
                  contact_callbacks=(0x94471B, 0x9447BA), contact_group=(0x946CF0, 0x946D69),
                  speed_source=(0x4BCFA0, 0x4BD02C), movement_source=(0x4C8EEA, 0x4C8EFD),
                  maintain=(0x720F07, 0x720FBF), release=(0x706A00, 0x706B70),
                  priority=(0x6FD550, 0x6FD700), input=(0x7224F8, 0x722A18),
                  draw=(0x70F21D, 0x70F52E), fire=(0x710031, 0x710863),
                  direction=(0x70832B, 0x70847F), attach=(0x7060B0, 0x7063BE),
                  glow=(0x70324C, 0x703326), particles=(0x71D1D4, 0x71DA12),
                  damage=(0x67B440, 0x67B630), history=(0x67AFDE, 0x67B050),
                  lifetime=(0x67B630, 0x67BAC9), init=(0x67BB40, 0x67BF2C),
                  owner=(0x67C210, 0x67C2A0))
    paths = ['skill/gunner/' + s + '.skl' for s in ('aerialknee', 'gatling', 'flamethrower',
             'aerialgatling', 'cancelgatling', 'cancelflamethrower', 'cancelaerialgatling')]
    for name in ('gatlingfront', 'gatlingup', 'gatlingaerial', 'flamethrower'):
        paths.append('passiveobject/character/gunner/subweaponbullet' + name + '.obj')
        if name != 'flamethrower':
            paths.append('character/gunner/particle/subweapon/' + name + '.ptl')
    paths.append('character/gunner/effect/particle/gatlingshell.ptl')
    paths.append('common/hiteffect/animation/knocksmall.ani')
    paths += ['character/gunner/gunner.chr', 'character/gunner/attackinfo/aerialknee.atk',
              'equipment/character/gunner.lay']
    paths.extend('character/gunner/animation/subweapon' + name + '.ani' for name in (
        'frontrapid1', 'frontrapid2', 'uprapid1', 'uprapid2'))
    paths.extend('passiveobject/character/gunner/attackinfo/subweaponbullet' + name + '.atk'
                 for name in ('gatlingfront', 'gatlingup', 'gatlingaerial', 'flamethrower'))
    paths.extend('equipment/character/gunner/weapon/' + name + '.equ' for name in (
        'revolver/rev_colt3der', 'automatic/auto_coltr', 'musket/musk_feiritflintrock',
        'hcannon/cann_burningknuc', 'bowgun/bowg_combat'))
    paths.extend(sorted(p for p in pvf.by_path if p.startswith(
        ('character/gunner/effect/animation/subweapon/flamethrower/',
         'character/gunner/effect/animation/subweapon/gatling/')) and p.endswith('.ani')))

    def entries(base, slots):
        """原虚表或状态跳表的绝对入口。"""
        return [f'{struct.unpack_from("<I", raw, off(base + slot))[0]:X}' for slot in slots]

    return dict(exe_sha256=hashlib.sha256(raw).hexdigest(), pvf_sha256=hashlib.sha256(pvf.data).hexdigest(),
                ranges={name: dict(start=f'{lo:X}', end=f'{hi:X}',
                                   sha256=hashlib.sha256(raw[off(lo):off(hi)]).hexdigest())
                        for name, (lo, hi) in ranges.items()},
                scripts={path: hashlib.sha256(pvf.read(path)).hexdigest() for path in paths},
                order=list(struct.unpack_from('<6I', raw, off(0xFE81A4))),
                dispatch=entries(0x71A354, [4 * raw[off(0x71A36C + i)] for i in range(3)]),
                bullet=entries(0xD603CC, [0x194, 0x1A4, 0x364]),
                aerial=entries(0xDD5524, [0x10, 0x1C]), positions=aerial_positions(),
                draw_rates=draw_rates(pvf), contact_offsets=contact_offsets())


if __name__ == '__main__':
    REPORT.write_text(json.dumps(collect(), ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
