"""复核 Citris-60 女枪弹药专家的技能来源、学习和封印门。只读取本机版本。"""
from __future__ import annotations

import json
import re
from zipfile import ZipFile

from gunner_common_evidence import Archive, OriginalGameWindows, ROOT, decode, load_pe, registry, sha
from passive_lifecycle_evidence import load_sources
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)

REPORT = ROOT / "docs/pvf-script/evidence/at_spitfire_catalog.json"
JOB, GROW, STAGE = 5, 4, 1
SKILLS = 'skill/atgunnerskill.lst'
CHARACTER = 'character/gunner/atgunner.chr'


def numbers(data, tag):
    """按脚本连续整数读取，空表保留为空。"""
    match = re.search(r'\[' + re.escape(tag) + r'\]\s*((?:-?\d+\s*)*)', data)
    return list(map(int, match[1].split())) if match else []


def pairs(values):
    """将 CHR 赠送、前置技能等成对值按原顺序分组。"""
    assert len(values) % 2 == 0
    return [values[i:i + 2] for i in range(0, len(values), 2)]


def scripts(root):
    """独立比较原版和运行归档，按老师实际列表区分本职和偷学。"""
    source = Archive.open(root / 'Script.pvf')
    client = Archive.open(ROOT / 'dnf-client/Script.pvf')
    versions = {}

    def read(path):
        """逐个校验本次使用的脚本，不要求宽屏修改前后归档整体相同。"""
        body = source.read(path)
        assert client.read(path) == body, path
        versions[path] = sha(body)
        return ' '.join(decode(body)[1].split())

    def names(filename):
        """按本机中文文本包取技能、职业原名。"""
        raw = (root / 'Strings' / filename).read_bytes()
        versions['Strings/' + filename] = sha(raw)
        return dict(line.split('>', 1) for line in raw.decode('gbk').splitlines() if '>' in line)

    for path in ('skill/skilllist.lst', SKILLS, 'npc/npc.lst', 'equipment/equipment.lst'):
        read(path)
    assert next(r for r in registry(source, 'skill/skilllist.lst') if r['id'] == JOB)['path'] == SKILLS
    trainers = {}
    for r in registry(source, 'npc/npc.lst'):
        if r['path'] in ('npc/kiri.npc', 'npc/albert.npc'):
            group = read(r['path']).split('[skill] `[at gunner]`', 1)[1].split('[/skill]', 1)[0]
            trainers[str(r['id'])] = list(map(int, group.split()))
    char = read(CHARACTER)
    grow = char.split(f'[growtype {GROW + 1}]', 1)[1]
    stage = grow.split(f'[awakening {STAGE}]', 1)[1]
    titles = names('character.txt')
    title = re.findall(r'<0::([^>]+)>', char.split('[growtype name]', 1)[1].split('[width]', 1)[0])[GROW]
    awakening = re.search(r'\[awakening name\] <0::([^>]+)>', grow)[1]
    grants = dict(initial=pairs(numbers(char, 'skill')), career=pairs(numbers(grow, 'skill')),
                  awakening=pairs(numbers(stage, 'awakening skill')))
    skill_names = names('skill.txt')
    rows, outside = [], []
    for record in registry(source, SKILLS):
        index = record['id']
        data = read(record['path'])
        normal = numbers(data, 'growtype maximum level')
        second = pairs(numbers(data, 'second growtype maximum level'))
        cap = normal[GROW]
        awake = second[GROW][STAGE - 1] if second else 0
        fit = numbers(data, 'skill fitness growtype')
        fit2 = numbers(data, 'skill fitness second growtype')
        steal = numbers(data, 'steel learning skill')
        if cap and GROW in fit:
            group = '公共' if index not in trainers['17'] else '共享' if normal[0] else '本职'
        elif awake and STAGE in fit2 and index in trainers['17']:
            group = '觉醒'
        elif cap and steal and steal[0] and index in trainers['27']:
            group = '偷学'
        else:
            outside.append(index)
            continue
        name = re.search(r'\[name\] <12::([^>]+)>', data)[1]
        item = dict(id=index, name=skill_names[name], path=record['path'], group=group,
                    kind=re.search(r'\[type\] `\[([^\]]+)\]`', data)[1],
                    cap=cap, awake=awake, fitness=fit, second_fitness=fit2,
                    required=numbers(data, 'required level'), interval=numbers(data, 'required level range'),
                    prerequisites=pairs(numbers(data, 'pre required skill')),
                    price=numbers(data, 'purchase cost'), discount=numbers(data, 'growtype fitness'), steal=steal,
                    seal=numbers(data, 'seal enable'))
        if second:
            item.update(ordinary_limits=normal, second_limits=second)
        rows.append(item)

    items = []
    for r in registry(source, 'equipment/equipment.lst'):
        if r['id'] in (10465, 31101, 31687, 31972, 32006):
            data = read(r['path'])
            levels = re.findall(r'`\[at gunner\]` (\d+) (\d+)', data)
            items.append(dict(id=r['id'], path=r['path'], grade=numbers(data, 'grade')[0],
                              levels=[[int(i), int(v)] for i, v in levels]))
    return dict(job=JOB, grow=GROW, stage=STAGE, name=titles[title], awakening=titles[awakening],
                original_pvf_sha256=sha(source.data), client_pvf_sha256=sha(client.data),
                grants=grants, teachers=trainers, skills=rows, outside=outside,
                equipment=items, files=versions)


def gates():
    """保留 +670 和 +6A0 原调用，执行封印写入、空投、支援参数与普通攻击取消。"""
    m = OriginalGameWindows()
    actor = m.manager
    table = 0xDF2844
    objects = actor + 0x6000
    assert [m.read(table + i) for i in (0x670, 0x6A0, 0x798)] == [0x4DE8E0, 0x4F26A0, 0x6FD550]
    m.write(actor, table)
    m.write(actor + 0x2410, JOB)
    m.write(actor + 0x2C7F, 1)
    for index in range(101):
        m.write(actor + 0x268C + index * 4, objects + index * 0x400)
    # 外部边界提供字段读写、可控性、公共取消、技能静态值与向量尾插，保留调用方的原始决策。
    for address, code in [
        (0x402180, '8b01c3'), (0x404540, '8b4424048b008901c20400'),
        (0x4A8E70, 'b801000000c3'), (0x4DAB60, 'c20400'),
        (0x5619D0, 'c20400'), (0x562570, 'b885030000c20800'), (0x407070, 'c20400'),
    ]:
        m.cpu.mem_write(address, bytes.fromhex(code))

    enabled, extra = [], []

    def record(cpu, address, size, data):
        """记录原调用参数；分支是否命中由 EXE 决定。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == 0x5619D0 and m.read(sp + 4) & 255:
            enabled.append((cpu.reg_read(UC_X86_REG_ECX) - objects) // 0x400)
        elif address == 0x407070:
            extra.append(m.read(m.read(sp + 4)))
        elif address == 0x562570:
            assert (m.read(sp + 4), m.read(sp + 8)) == (1, actor)
        elif address == 0x702B00:
            cpu.emu_stop()

    for address in (0x5619D0, 0x407070, 0x562570, 0x702B00):
        m.cpu.hook_add(UC_HOOK_CODE, record, begin=address, end=address)

    def run(start, end):
        """由两条不同的技能入口分别进入同一角色和技能管理器。"""
        for reg, value in [(UC_X86_REG_ESI, actor), (UC_X86_REG_EBX, 1),
                           (UC_X86_REG_ESP, m.stack), (UC_X86_REG_EBP, m.stack + 0x200)]:
            m.cpu.reg_write(reg, value)
        m.cpu.emu_start(start, end, count=2000)
        assert m.cpu.reg_read(UC_X86_REG_EIP) in (end, 0x702B00)

    supply = objects + 82 * 0x400
    m.write(supply + 0x274, 1)
    cases = []
    for level, sealed in [(0, 0), (1, 0), (1, 1), (1, 0)]:
        m.write(supply + 0x31C, level)
        m.call(0x561320, supply, sealed, 0)
        assert m.read(supply + 0x338) == sealed
        decisions = []
        for start, end in [(0x7267DD, 0x726826), (0x72699C, 0x7269E5), (0x726B69, 0x726BB3)]:
            extra.clear()
            run(start, end)
            decisions.append(extra.copy())
        assert decisions[0] == decisions[1] == decisions[2]
        # 观察端的准备向量含十项或十一项。传入未知的本地封印值，检查原接收链只消费向量。
        received = []
        header = actor + 0x5000
        values = header + 0x100
        m.write(values, *([0] * 10), 453)
        for count in (10, 11):
            m.write(header + 4, values, values + count * 4)
            m.cpu.reg_write(UC_X86_REG_EBX, header)
            m.cpu.reg_write(UC_X86_REG_ESI, actor)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack + 0x200)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.emu_start(0x4E8BD4, 0x4E8C06, count=100)
            assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x4E8C06
            received.append(m.read(actor + 0x2D20))
        air = []
        for female, count, mask in [(1, 1, n) for n in range(8)] + [(1, 0, 7), (0, 1, 7)]:
            m.write(actor + 0x2414, female)
            m.write(actor + 0x3CD4, count)
            for n in range(3):
                m.write(actor + 0x3918 + 8 * n, (mask >> n) & 1)
            enabled.clear()
            run(0x7029B3, 0x702A50)
            air.append(dict(female=female, quota=count, stock_mask=mask, enabled=enabled.copy()))
        cases.append(dict(level=level, sealed=bool(sealed), support_parameter=extra.copy(), received_ranges=received, air=air))

    cancel = {}
    for passive in (0, 16, 18, 19, 25, 84, 85, 86, 87, 90):
        m.write(objects + passive * 0x400 + 0x31C, 1)
        enabled.clear()
        m.call(0x6FD550, actor, 1)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
        cancel[str(passive)] = enabled.copy()
        m.write(objects + passive * 0x400 + 0x31C, 0)
    return dict(supply=cases, cancel=cancel)


def collect():
    """同时记录原版服务器文件散列与 EXE 指令区间，以便不同版本独立复核。"""
    root = load_sources()['client']
    server = root.parents[1] / '源码/Citris60-Server-src-20261206.zip'
    with ZipFile(server) as archive:
        base = 'Citris60-Server/src/Citris60.Server/'
        server_file = {base + path: sha(archive.read(base + path)) for path in (
            'Rules/World/CharacterGrowthAndSkills.cs', 'Handlers/Items/SkillHandlers.cs',
            'Rules/World/WorldAndPvpPackets.cs', 'Net/PeerRelayServer.cs',
        )}
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    ranges = [(0x4DE8E0, 0x4DE94B), (0x4F26A0, 0x4F2796), (0x561320, 0x56139C),
              (0x6FD550, 0x6FD8C5), (0x7024D6, 0x702A50), (0x7267DD, 0x726BB3),
              (0x4E8BD4, 0x4E8C06), (0x4E8E77, 0x4E8F6D), (0x6FDFE0, 0x6FE02E),
              (0x718D45, 0x718FB8), (0x719BBA, 0x719E36), (0x712D8A, 0x712DDC),
              (0x98B55D, 0x98B794), (0x4E24F0, 0x4E298F), (0x5BCF30, 0x5BDE50),
              (0x7240C6, 0x72447B), (0x70376C, 0x7037C9), (0x71818A, 0x718255),
              (0x71381A, 0x71396F), (0x71A908, 0x71A9A5)]
    return dict(exe_sha256=sha(raw), server=server_file, **scripts(root),
                ranges={f'{lo:X}..{hi:X}': sha(raw[offset(lo):offset(hi)]) for lo, hi in ranges},
                **gates())


if __name__ == '__main__':
    result = collect()
    REPORT.write_text(json.dumps(result, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    print(len(result['skills']), result['cancel'])
