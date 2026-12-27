"""固定 Citris-60 的男神枪手学习表和踏射控制端。隔离执行原判断，外部技能、计时和目标状态由输入提供。"""
import hashlib
import json
import re
import struct
import sys
from exe_disasm import ROOT, load_pe
from item_script_research import decode, registry
from passive_lifecycle_evidence import original_pvf, registered_constructors

sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive
from reference_game_windows_exe import OriginalGameWindows
from reference_gunner_melee_exe import skill_data
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBX, UC_X86_REG_EBP, UC_X86_REG_ESI,
                              UC_X86_REG_ESP, UC_X86_REG_EIP, UC_X86_REG_ECX, UC_X86_REG_EDX)


def sha(body):
    """用文件原始字节记录版本。"""
    return hashlib.sha256(body).hexdigest()


def scope(source, client, job="gunner"):
    """用列表和未转职列确定学习范围，并核对实际运行脚本。"""
    text = (ROOT / 'dnf-client/Strings/skill.txt').read_bytes().decode('gbk')
    names = dict(line.split('>', 1) for line in text.splitlines() if '>' in line)
    rows = []
    table = f'skill/{job}skill.lst'
    assert source.read(table) == client.read(table)
    for item in registry(source, table):
        body = source.read(item['path'])
        data = ' '.join(decode(body)[1].split())
        limit = re.search(r'\[growtype maximum level\] (\d+)', data)
        if limit and int(limit[1]) > 0:
            assert body == client.read(item['path']), item
            name = re.search(r'\[name\] <12::([^>]+)>', data)[1]
            rows.append(dict(id=item['id'], name=names[name], path=item['path'],
                             maximum=int(limit[1]), sha256=sha(body)))
    return rows


def tread(limit):
    """执行男枪 721C3C 的帧、受体和次数门，保留 684CE0 的计时器比较及销毁虚调用。"""
    m = OriginalGameWindows()
    table, actor, motion, victim = (m.manager + n for n in (0, 0x1000, 0x6000, 0x7000))
    m.write(actor, table)
    m.write(victim, table)
    m.write(actor + 0xD8, motion)
    m.write(table + 0x6A0, m.stop + 0x100)
    m.write(table + 0x400, m.stop + 0x200)
    m.write(table + 0x170, m.stop + 0x300)
    for pc, code in [(m.stop + 0x100, 'c20400'), (m.stop + 0x200, 'c3'), (m.stop + 0x300, 'c20400'),
                     (0x562570, 'c20800'), (0x402180, '8b01c3'), (0x405FB0, 'c20400'),
                     (0xBC3C70, 'c3'), (0xBC3B90, 'c3')]:
        m.cpu.mem_write(pc, bytes.fromhex(code))
    destroys = []
    age, missing = 0, False

    def record(cpu, address, size, data):
        """隔离技能管理器、时间查询、受体死亡查询及真实的内存释放。"""
        if address == 0x562570:
            cpu.reg_write(UC_X86_REG_EAX, limit)
        elif address == m.stop + 0x200:
            cpu.reg_write(UC_X86_REG_EAX, int(missing))
        elif address == 0xBC3B90:
            cpu.reg_write(UC_X86_REG_EAX, age)
        elif address == m.stop + 0x300:
            destroys.append(age)
        elif address == 0x721CC6:
            cpu.emu_stop()

    m.cpu.hook_add(UC_HOOK_CODE, record)
    results = []
    for frame in (11, 12, 13):
        for target in ('alive', 'dead', 'gone'):
            missing = target == 'dead'
            m.write(actor + 0x3554, 0 if target == 'gone' else victim)
            m.write(motion + 0xF8, frame)
            for count in (limit - 1, limit):
                m.write(actor + 0x3424, count)
                for reg, value in [(UC_X86_REG_ESI, actor), (UC_X86_REG_EBP, m.stack + 2048),
                                   (UC_X86_REG_EAX, 1), (UC_X86_REG_EBX, 0), (UC_X86_REG_ESP, m.stack)]:
                    m.cpu.reg_write(reg, value)
                m.cpu.emu_start(0x721C3C, 0x721D4B, count=100)
                end = m.cpu.reg_read(UC_X86_REG_EIP)
                assert end in (0x721CC6, 0x721D4B)
                choice = m.read(m.stack + 2048 - 16) if end == 0x721CC6 else None
                results.append(dict(frame=frame, target=target, count=count, request=choice))
    m.cpu.reg_write(UC_X86_REG_ESI, actor + 0x880)
    m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
    m.cpu.emu_start(0x684CC4, 0x684CD4, count=10)
    duration = m.read(m.cpu.reg_read(UC_X86_REG_ESP))
    m.write(actor + 0x8A8, duration)
    for age in (duration - 1, duration, duration + 1):
        m.call(0x684CE0, actor)
    return dict(limit=limit, decisions=results, duration=duration, destroy=destroys)


def weapons(source, client):
    """读取五组默认参数并执行 678CF9 的浮空弹创建条件、678D4C 的附层坐标。"""
    m = OriginalGameWindows()
    actor = m.manager + 0x1000
    m.cpu.reg_write(UC_X86_REG_ESI, actor)
    m.cpu.reg_write(UC_X86_REG_EBP, m.stack + 2048)
    m.write(actor + 0x888, 47)
    path = 'etc/gunnerdefaultguninfo.etc'
    assert source.read(path) == client.read(path)
    result = []
    for group in decode(source.read(path))[1].split('[sub type]')[1:]:
        kind = int(group.split()[0])
        values = list(map(int, group.split('[integer]')[1].split('[/integer]')[0].split()))
        sounds = re.findall(r'`([^`]+)`', group.split('[string]')[1])
        ids, offsets = [], []
        for mode, particle in enumerate(sounds[:3]):
            name = particle.lower()
            assert source.read(name) == client.read(name)
            ids.append(int(decode(source.read(name))[1].split('[object]')[1].split('[/object]')[0].split()[-1]))
            if mode == 2:
                continue
            m.write(actor + 0x880, kind)
            m.write(actor + 0x87C, mode)
            m.write(actor + 0x8CC, 0)
            m.cpu.emu_start(0x678CF9, 0x678D1D, count=7)
            at = m.cpu.reg_read(UC_X86_REG_EIP)
            assert at in (0x678D1D, 0x678D96)
            if at == 0x678D96:
                offsets.append(None)
                continue
            m.cpu.emu_start(0x678D4C, 0x678D7B, count=30)
            offsets.append([((m.cpu.reg_read(reg) + 2**31) % 2**32) - 2**31
                            for reg in (UC_X86_REG_ECX, UC_X86_REG_EDX)])
        # 7030BF 已把攻速写入局部单精度槽，给五类枪传入相同倍率，观察精通分支。
        m.write(m.stack + 2048 - 16, 0x3F800000)
        m.write(actor + 0x3CDC, 0x3FA00000)
        m.write(actor + 0x2414, 0)
        for reg, value in [(UC_X86_REG_ESP, m.stack), (UC_X86_REG_ESI, actor), (UC_X86_REG_EAX, kind)]:
            m.cpu.reg_write(reg, value)
        m.cpu.emu_start(0x7030C8, 0x70311C, count=20)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x70311C
        scale, = struct.unpack('<f', m.cpu.mem_read(m.stack + 2048 - 16, 4))
        m.cpu.reg_write(UC_X86_REG_ESI, actor)
        result.append(dict(kind=kind, values=values, objects=ids, sounds=sounds[3:], lift_offsets=offsets,
                           mastery_input=1.25, draw_multiplier=scale))
    return result


def collect():
    """原工厂执行到首次构造调用。各散列区间为左闭右开，便于按地址复核。"""
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    original = original_pvf()
    client = Archive.open(ROOT / 'dnf-client/Script.pvf')
    skills = scope(original, client)
    limit = skill_data(original, 'skill/gunner/punisher.skl')[2][0]
    groups = registered_constructors(original)
    ranges = dict(cancel=(0x6FD550, 0x6FD721), input=(0x7219CD, 0x721AD0), entry=(0x70DBDD, 0x70E6B3),
                  step=(0x721AD0, 0x721D4B), hit=(0x70A4BD, 0x70A563), sound=(0x71CD83, 0x71CE07),
                  release=(0x706B80, 0x706CDA), exit=(0x70BCFC, 0x70BDCE), trodden=(0x5D4AB0, 0x5D4F00),
                  shock=(0x684C00, 0x684D40), projectile=(0x6761A6, 0x676240),
                  damage=(0x67790B, 0x677AC7), contact=(0x678368, 0x67847C), wall=(0x6791DD, 0x679230),
                  draw=(0x703070, 0x703140), weapon_sound=(0x704E70, 0x704FBD), flash=(0x705E50, 0x706010),
                  variation=(0x728EE0, 0x728F42), grab_sound=(0x71690F, 0x71699D),
                  equipment=(0x70633D, 0x7063D6), layers=(0xADE670, 0xADE6EE), lift=(0x678CF9, 0x678D96),
                  arrow_end=(0x679242, 0x6793DC), arrow_hit=(0x679D9B, 0x679F13), arrow=(0x677380, 0x6774ED))
    return dict(exe_sha256=sha(raw), original_pvf_sha256=sha(original.data), client_pvf_sha256=sha(client.data),
                skills=skills, weapons=weapons(original, client), constructors={str(i): k for k, v in groups.items() for i in v
                    if i in (22200, 22201, 22202, 22207, 22214, 22217, 22219, 42006)},
                ranges={key: dict(start=f'{lo:X}', end=f'{hi:X}', sha256=sha(raw[offset(lo):offset(hi)]))
                        for key, (lo, hi) in ranges.items()}, tread=tread(limit))


if __name__ == '__main__':
    report = collect()
    (ROOT / 'docs/pvf-script/evidence/gunner-common.json').write_text(
        json.dumps(report, ensure_ascii=False, indent=2) + '\n', 'utf8')
    print(len(report['skills']), report['constructors'], report['tread']['destroy'])
