"""从本机 Citris-60 复核男枪成长、两位教师和技能表。执行原版弹药主宰抽样、速度和枪口选择。"""
import json
import re
import struct
from zipfile import ZipFile

from gunner_common_evidence import Archive, OriginalGameWindows, ROOT, decode, load_pe, registry, sha
from passive_lifecycle_evidence import load_sources
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
                              UC_X86_REG_EDX, UC_X86_REG_ESI, UC_X86_REG_ESP)

REPORT = ROOT / 'docs/pvf-script/evidence/gunner-spitfire.json'


def values(data, tag):
    """保留原顺序，空适用职业不能当成默认共通。"""
    match = re.search(r'\[' + re.escape(tag) + r'\]\s*((?:-?\d+\s*)*)', data)
    return list(map(int, match[1].split())) if match else []


def pairs(data, tag):
    """CHR 和 SKL 的技能、等级对。"""
    a = values(data, tag)
    assert len(a) % 2 == 0
    return [a[i:i+2] for i in range(0, len(a), 2)]


def catalog(root):
    """按 98B55D 的两级适用条件筛选，阿尔伯特的列表和偷学声明同时成立才收录。"""
    source = Archive.open(root / 'Script.pvf')
    game = Archive.open(ROOT / 'dnf-client/Script.pvf')
    files = {}

    def read(path):
        """比较本机运行归档与用户提供的未修改归档。"""
        raw = source.read(path)
        assert game.read(path) == raw, path
        files[path] = sha(raw)
        return ' '.join(decode(raw)[1].split())

    skill_text = (root / 'Strings/skill.txt').read_bytes()
    files['Strings/skill.txt'] = sha(skill_text)
    names = dict(line.split('>', 1) for line in skill_text.decode('gbk').splitlines() if '>' in line)
    read('skill/skilllist.lst')
    skills = next(r['path'] for r in registry(source, 'skill/skilllist.lst') if r['id'] == 2)
    assert skills == 'skill/gunnerskill.lst'
    read(skills)
    read('npc/npc.lst')
    teachers = {}
    for item in registry(source, 'npc/npc.lst'):
        if item['id'] in (17, 27):
            section = read(item['path']).split('[skill] `[gunner]`', 1)[1].split('[/skill]', 1)[0]
            teachers[str(item['id'])] = list(map(int, section.split()))
    char = read('character/gunner/gunner.chr')
    grow = char.split('[growtype 5]', 1)[1]
    stage = grow.split('[awakening 1]', 1)[1]
    grants = dict(initial=pairs(char, 'skill'), career=pairs(grow, 'skill'),
                  awakening=pairs(stage, 'awakening skill'))
    rows, excluded = [], []
    for item in registry(source, skills):
        i = item['id']
        data = read(item['path'])
        ordinary = values(data, 'growtype maximum level')
        second = values(data, 'second growtype maximum level')
        cap, awake = ordinary[4], second[8] if second else 0
        fit, fit2 = (values(data, 'skill fitness ' + t) for t in ('growtype', 'second growtype'))
        steal = values(data, 'steel learning skill')
        if cap and 4 in fit:
            group = ('通用' if i >= 169 else '职业共用') if ordinary[0] else '转职'
        elif awake and 1 in fit2 and i in teachers['17']:
            group = '觉醒'
        elif cap and steal and steal[0] and i in teachers['27']:
            group = '偷学'
        else:
            excluded.append(i)
            continue
        name = names[re.search(r'\[name\] <12::([^>]+)>', data)[1]]
        rows.append(dict(id=i, name=name, path=item['path'], group=group, cap=cap, awake=awake,
                         fit=fit, second_fit=fit2, steal=steal, trainers=[int(k) for k, v in teachers.items() if i in v],
                         prerequisites=pairs(data, 'pre required skill'), level=values(data, 'required level'),
                         kind=re.search(r'\[type\] `\[([^\]]+)\]`', data)[1]))
    return dict(job=2, growth=4, awakening=1, grants=grants, skills=rows, excluded=excluded, files=files,
                original_pvf=sha(source.data), client_pvf=sha(game.data))


def terrain_checks():
    """原版 6793DC→676E50 仅替换控制席判定，在写入创建区后读出终点和次数。"""
    m = OriginalGameWindows()
    cpu, obj, buf = m.cpu, m.manager, m.manager + 0x1400
    results, point = [], []

    def observe(core, pc, size, state):
        """保留首次碰撞的有符号坐标，在无目标分支和短路分支离开前停止。"""
        if pc == 0x4A8E70:
            core.reg_write(UC_X86_REG_EAX, control)
        if pc == 0x676E50:
            point.extend(struct.unpack('<4i', core.mem_read(core.reg_read(UC_X86_REG_ESP) + 4, 16)))
        if pc in (0x6770CD, 0x677113, 0x679415):
            core.emu_stop()

    cpu.hook_add(UC_HOOK_CODE, observe)
    cpu.mem_write(0x4A8E70, bytes((0xC3,)))
    for control, used, limit, flag, z in [
            (1, 0, 2, 2, -11), (1, 1, 2, 0, 31), (1, 2, 2, 0, 5),
            (0, 0, 2, 2, -1), (1, 0, 2, -1, 7)]:
        point.clear()
        m.write(0xFC5CAC, 32, buf, 0)
        m.write(obj + 0x890, 1)
        m.write(obj + 0x8C0, used, limit)
        m.write(obj + 0x8FC, flag, 0, -47, 202, z)
        cpu.reg_write(UC_X86_REG_ESI, obj)
        cpu.reg_write(UC_X86_REG_EBX, 0xFFFFFFFF)
        cpu.reg_write(UC_X86_REG_ESP, m.stack)
        cpu.emu_start(0x6793DC, m.stop, count=100)
        count, = struct.unpack('<I', cpu.mem_read(obj + 0x8C0, 4))
        length, = struct.unpack('<I', cpu.mem_read(0xFC5CB4, 4))
        results.append([point.copy(), count, cpu.mem_read(buf, length).hex()])
    return results


def cpu_checks():
    """只替代随机输入与 vector::push_back，保留 x86 有符号乘除法、严格概率门和序号生成。"""
    m = OriginalGameWindows()
    regs = m.cpu.reg_write
    fp = m.stack + 1024
    selected = []
    random = iter((0, 29, 30, 1000, 999, 2001))

    def boundary(cpu, pc, size, data):
        """向 92B830 交付固定输入并在 407070 记录原函数追加的一基序号。"""
        if pc == 0x92B830:
            regs(UC_X86_REG_EAX, next(random))
        elif pc == 0x407070:
            selected.append(cpu.reg_read(UC_X86_REG_EDX))

    m.cpu.mem_write(0x92B830, bytes.fromhex('c3'))
    m.cpu.mem_write(0x407070, bytes.fromhex('c20400'))
    m.cpu.hook_add(UC_HOOK_CODE, boundary)
    m.write(fp + 8, 6)
    m.write(fp - 16, 30)
    regs(UC_X86_REG_ESP, m.stack)
    regs(UC_X86_REG_EBP, fp)
    regs(UC_X86_REG_EDI, 0)
    m.cpu.emu_start(0x707890, 0x7078C6, count=256)
    rates = []
    for multiplier in (1000, 1020, 1181, 1500):
        m.cpu.mem_write(m.manager, struct.pack('<6i', -1801, -47, 0, 1, 701, 2203))
        regs(UC_X86_REG_EDI, m.manager)
        regs(UC_X86_REG_EBX, multiplier)
        m.cpu.emu_start(0x678BCF, 0x678C19, count=256)
        rates.append([multiplier, *struct.unpack('<6i', m.cpu.mem_read(m.manager, 24))])
    flashes = {}
    for value in (1, 2, 30, 31, 38):
        m.write(m.stack, 0, m.stop)
        regs(UC_X86_REG_ESP, m.stack)
        regs(UC_X86_REG_EAX, value)
        m.cpu.emu_start(0x728F1C, m.stop, count=20)
        flashes[str(value)] = m.cpu.reg_read(UC_X86_REG_EAX)
    return dict(selected=selected, rates=rates, flashes=flashes, terrain=terrain_checks())


def collect():
    """记录原客户端函数区间、PVF 及服务端学习与中继源文件版本。"""
    root = load_sources()['client']
    result = catalog(root)
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    ranges = dict(learn=(0x98B55D, 0x98B795), enable=(0x702420, 0x7029DE), input=(0x7266BC, 0x726BC2),
                  support=(0x6FDFE0, 0x6FE0E0), selection=(0x4E8BD4, 0x4E8E78), cooldown=(0x70C5E5, 0x70C637),
                  timed=(0x718D50, 0x718FA1), reload=(0x719BBA, 0x719F6B), magazine=(0x5D1540, 0x5D17D0),
                  property=(0x677C40, 0x6781C0), animation=(0x6785BA, 0x67878B),
                  speed=(0x678B48, 0x678CF4), variation=(0x728EE0, 0x728F42), penetration=(0x678F30, 0x679182),
                  tail=(0x6760C0, 0x676161), sample=(0x87F570, 0x87F925), collision=(0x675F10, 0x675F70),
                  terrain=(0x6791A0, 0x679416),
                  consume=(0x6797D0, 0x679B14), hit=(0x679C74, 0x679D9B), child=(0x676CD0, 0x67710A),
                  roll=(0x707800, 0x7079A0), receiver=(0x708B02, 0x708B95), normal=(0x7162F4, 0x71632B),
                  jump=(0x717358, 0x717378), fire=(0x71BD1A, 0x71BE05), air=(0x71C510, 0x71C5D3))
    result['exe'] = sha(raw)
    result['ranges'] = {k: [f'{a:X}', f'{b:X}', sha(raw[offset(a):offset(b)])] for k, (a, b) in ranges.items()}
    with ZipFile(root.parents[1] / '源码/Citris60-Server-src-20261206.zip') as z:
        result['server'] = {p: sha(z.read(p)) for p in z.namelist()
                            if p.endswith(('/PeerRelayServer.cs', '/CharacterGrowthAndSkills.cs', '/SkillHandlers.cs'))}
    result['original'] = cpu_checks()
    return result


if __name__ == '__main__':
    evidence = collect()
    REPORT.write_text(json.dumps(evidence, ensure_ascii=False, indent=2) + '\n')
    print(evidence['grants'], len(evidence['skills']), evidence['original'])
    for kind in ('转职', '觉醒', '偷学', '职业共用', '通用'):
        print(kind, '、'.join(str(s['id']) + ' ' + s['name'] for s in evidence['skills'] if s['group'] == kind))
