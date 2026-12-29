"""复查女枪炮师技能表、导师、转职赠送和男女枪共用的强制允许表。"""
import argparse
import csv
import io
import json
import re
import sys
from pathlib import Path
from zipfile import ZipFile

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP

from common_skill_resources import parse as parse_ani
from exe_disasm import ROOT, load_pe
from gunner_common_evidence import Archive, OriginalGameWindows, decode, registry, sha
from version_manifest import load_sources

sys.path.insert(0, str(ROOT / 'tests'))
from reference_mastery_exe import OriginalMastery

OUTPUT = ROOT / 'docs/pvf-script/evidence/at_launcher_roster'
SERVER = Path.home() / 'Downloads/源码/Citris60-Server-src-20261206.zip'


def numbers(text, tag):
    """读取给定标签后连续的整数，不将缺失的适用列表当作所有转职。"""
    block = re.search(re.escape(f'[{tag}]') + r'((?:\s+-?\d+)*)', text)
    return list(map(int, block[1].split())) if block else []


def pairs(values):
    """将 CHR 的技能号、等级或 SKL 的前置要求保留为原顺序的二元组。"""
    return [list(pair) for pair in zip(values[::2], values[1::2], strict=True)]


def original_availability():
    """执行 6FD550 和 702420，记录送入 +6A0→5619D0 的编号和允许值。"""
    m = OriginalGameWindows()
    actor = m.manager + 0x1000
    m.write(actor, m.manager)
    # 仅代入控制权、通用刷新、整数字段读取及双枪极舞刃未开启的返回值。
    for address, code in ((0x4A8E70, '8b4104c3'), (0x4DAB60, 'c20400'), (0x4DC850, 'c3'),
                          (0x402180, '8b01c3'), (0x6FE180, '31c0c3'), (0x5619D0, 'c20400')):
        m.cpu.mem_write(address, bytes.fromhex(code))
    for entry in (0x670, 0x6A0):
        m.write(m.manager + entry, m.stop + entry)
        m.cpu.mem_write(m.stop + entry, bytes.fromhex('c20400'))
    levels, flags, queries = set(), {}, []

    def record(cpu, pc, size, user):
        """提供技能等级、以编号代替技能指针，记录写入的低字节。"""
        arg = m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
        if pc == m.stop + 0x670:
            queries.append(arg)
            cpu.reg_write(UC_X86_REG_EAX, int(arg in levels))
        elif pc == m.stop + 0x6A0:
            cpu.reg_write(UC_X86_REG_EAX, arg)
        else:
            flags[cpu.reg_read(UC_X86_REG_ECX)] = arg & 255

    for pc in (m.stop + 0x670, m.stop + 0x6A0, 0x5619D0):
        m.cpu.hook_add(UC_HOOK_CODE, record, begin=pc, end=pc)

    def run(job, state, learned=(), control=True, allowed=True, request=True, phase=0):
        """切换职业、控制权、输入位、被动等级与 44 的阶段，每次从原入口开始。"""
        levels.clear()
        levels.update(learned)
        flags.clear()
        queries.clear()
        m.write(actor + 4, int(control))
        m.write(actor + 0x2410, job, int(job == 5))
        m.write(actor + 0x2C7F, int(allowed))
        m.write(actor + 0x1E20, state)
        m.write(actor + 0x3CB8, phase)
        if state == 8:
            m.call(0x6FD550, actor, int(request))
        else:
            m.call(0x702420, actor)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
        return sorted(k for k, v in flags.items() if v)

    assert not run(5, 8)
    passives = sorted(set(queries))
    result = {}
    for job in (2, 5):
        base = run(job, 0)
        assert base == run(job, 11)
        assert not run(job, 0, control=False) and not flags
        assert not run(job, 0, allowed=False) and not flags
        assert not run(job, 8, passives, control=False) and not flags
        assert not run(job, 8, passives, allowed=False) and flags and not queries
        assert not run(job, 8, passives, request=False) and flags and not queries
        result[str(job)] = dict(ground=base, cancel={str(p): run(job, 8, [p]) for p in passives})
    assert result['2']['cancel'] == result['5']['cancel']
    result['5']['state_44'] = [run(5, 44, phase=phase) for phase in range(3)]
    return result



def original_masteries(targets, rates, job=5):
    """直接运行 70B370；替身限于技能表访问、加密读写、初始穿戴结算和 MP 映射容器。"""
    m = OriginalGameWindows()
    cpu = m.cpu
    actor = m.manager + 0x1000
    base = m.manager + 0x6000
    m.write(actor, m.manager)
    m.write(actor + 0x2410, job, int(job == 5))
    for entry in (0x670, 0x6A0):
        m.write(m.manager + entry, m.stop + entry)
    for address, code in ((0x4F0E10, 'c3'), (m.stop + 0x670, 'c20400'), (m.stop + 0x6A0, 'c20400'),
                          (0x562570, 'c20800'), (0x562690, 'c22000'), (0x560AD0, '8b01c3'),
                          (0x40FF90, '8b4424048b000101c20400'), (0x4974D0, '8b442404c70000000000c20800'),
                          (0x72B3F0, 'c20800')):
        cpu.mem_write(address, bytes.fromhex(code))
    rates_out = {}

    def bind(cpu, pc, size, user):
        """从第零列和传入等级取 MP 减少量，逐笔记录原 72B3F0 收到的倍率位模式。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        arg = m.read(sp + 4)
        skill = cpu.reg_read(UC_X86_REG_ECX)
        if pc == m.stop + 0x670:
            cpu.reg_write(UC_X86_REG_EAX, m.read(base + arg * 0x400 + 0x31C))
        elif pc == m.stop + 0x6A0:
            cpu.reg_write(UC_X86_REG_EAX, base + arg * 0x400)
        elif pc == 0x562570:
            assert m.read(sp + 8) == actor
            cpu.reg_write(UC_X86_REG_EAX, columns[(skill-base)//0x400][arg])
        elif pc == 0x562690:
            assert m.read(sp + 12) == actor and arg == 0 and skill == base + 21 * 0x400
            cpu.reg_write(UC_X86_REG_EAX, rates[m.read(sp + 8) - 1])
        else:
            rates_out[str(arg)] = m.read(sp + 8)

    for pc in (m.stop + 0x670, m.stop + 0x6A0, 0x562570, 0x562690, 0x72B3F0):
        cpu.hook_add(UC_HOOK_CODE, bind, begin=pc, end=pc)
    samples = []
    for level, altered in [(0, False), (1, False), (4, False), (1, True)]:
        rates_out.clear()
        columns = {k: [73 if altered and v == 36 else v for v in values] for k, values in targets.items()}
        for k, values in columns.items():
            m.write(base + k * 0x400 + 0x230, base, base + len(values) * 8)
        initial = {21: level, 44: int(level != 0), 12: 0, 13: 7, 36: 1, 40: 30, 73: 1, (97 if job == 5 else 54): 1}
        for k, v in initial.items():
            m.write(base + k * 0x400, 30)
            m.write(base + k * 0x400 + 0x31C, v)
        m.call(0x70B370, actor)
        assert cpu.reg_read(UC_X86_REG_EIP) == m.stop
        samples.append(dict(initial={str(k): v for k, v in initial.items()}, changed=altered,
                            after={str(k): m.read(base + k * 0x400 + 0x31C) for k in initial},
                            mp_bits=rates_out.copy()))
    return samples


def original_mp_dispatch():
    """隔离运行 MP 请求尾部、0D 和 19 已找到角色后的分派，保留虚调用顺序和参数。"""
    from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI, UC_X86_REG_ESI
    raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
    m = OriginalGameWindows()
    cpu = m.cpu
    actor = m.manager + 0x1000
    m.write(actor, m.manager)
    history = []
    for slot in (0x418, 0x4D4):
        m.write(m.manager + slot, m.stop + slot)
        cpu.mem_write(m.stop + slot, bytes.fromhex('c20800'))
    cpu.mem_write(0x4A8E70, bytes.fromhex('8b4104c3'))

    def record(cpu, pc, size, user):
        """只替代角色技能回调、MP setter 及控制权查询，不替换前后的条件分支。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        assert cpu.reg_read(UC_X86_REG_ECX) == actor
        if pc == 0x4A8E70:
            history.append(['4A8E70', m.read(actor + 4)])
        else:
            history.append([f'+{pc-m.stop:X}', m.read(sp + 4), m.read(sp + 8)])

    for entry in (m.stop + 0x418, m.stop + 0x4D4, 0x4A8E70):
        cpu.hook_add(UC_HOOK_CODE, record, begin=entry, end=entry)

    def dispatch(start, end, control):
        """复用本轮 75 抓取的扣费前后值，使只写对端的 19 分支可直接复核。"""
        history.clear()
        m.write(actor + 4, control)
        m.write(m.stack + 0x0B, 75, 6)
        m.write(m.stack - 0x3C, 1473)
        m.write(m.stack + 0x10, 1541)
        for reg, value in ((UC_X86_REG_ESP, m.stack - 0x100), (UC_X86_REG_EBP, m.stack),
                           (UC_X86_REG_EAX, actor), (UC_X86_REG_ESI, actor),
                           (UC_X86_REG_EDI, 1541), (UC_X86_REG_EBX, 0)):
            cpu.reg_write(reg, value)
        cpu.emu_start(start, end, count=60)
        assert cpu.reg_read(UC_X86_REG_EIP) == end
        return history.copy()

    ranges = ((0x4BEC30, 0x4BED77), (0x943D2A, 0x943DC1), (0x945BA6, 0x945CE0))
    return dict(exe=sha(raw), ranges={f'{a:X}..{b:X}': sha(raw[offset(a):offset(b)]) for a,b in ranges},
                request_tail=dispatch(0x4BED63, 0x4BED70, 1),
                decoded_0d=dispatch(0x943D9E, 0x943DAE, 0),
                local_19=dispatch(0x945C46, 0x945C75, 1),
                remote_19=dispatch(0x945C46, 0x945C75, 0))


def original_geometry():
    """执行男女两个职业的帧选择、发射偏移、附层及子物件编号分支。"""
    from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI, UC_X86_REG_ESI
    m = OriginalGameWindows()
    cpu = m.cpu
    actor = m.manager + 0x1000
    m.write(actor, m.manager)
    cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
    result = {}

    def signed(value):
        """把屏幕负偏移保留为有符号整数。"""
        return value - (1 << 32) if value >= 1 << 31 else value

    def run(start, end, skill=0):
        """仅执行目标区间，不执行外部的渲染和装备接口。"""
        m.write(actor + 0x3414, skill)
        # 7070AC、7070AF、7070B9 将三个暂存值清零。
        m.write(m.stack - 0x18, 0, 0, 0)
        for reg, value in ((UC_X86_REG_ESP, m.stack - 0x100), (UC_X86_REG_EBP, m.stack),
                           (UC_X86_REG_ESI, actor), (UC_X86_REG_EDI, actor + 0x3414),
                           (UC_X86_REG_EBX, 0)):
            cpu.reg_write(reg, value)
        cpu.emu_start(start, end, count=180)
        assert cpu.reg_read(UC_X86_REG_EIP) == end

    for job in (2, 5):
        m.write(actor + 0x2410, job, int(job == 5))
        run(0x706D0F, 0x706D37)
        frames = [m.read(m.stack - col) for col in [0x1C, 0x14]]
        effects = {}
        for skill, angle, start in [(12, 1, 0x707265), (12, 2, 0x707265), (13, 1, 0x707236),
                                    (36, 1, 0x707236), (39, 1, 0x7071A5), (40, 1, 0x707119),
                                    (75, 2, 0x7072D3)]:
            m.write(actor + 0x3780, angle)
            run(start, 0x707306, skill)
            effects[f'{skill}/{angle}'] = [signed(cpu.reg_read(UC_X86_REG_EDI)), signed(cpu.reg_read(UC_X86_REG_EBX)),
                                           m.read(m.stack - 0x10)]
        run(0x71065F, 0x7106D0, 36)
        flame = [m.read(m.stack - col) for col in [0x10, 0x18, 0x20]]
        run(0x70F69D, 0x70F6CA)
        steyr = [m.read(m.stack - col) for col in [0x14, 0x10]]
        run(0x70F854, 0x70F87F)
        sp = cpu.reg_read(UC_X86_REG_ESP)
        flash = [signed(m.read(sp + 8)), signed(m.read(sp + 12))]
        cpu.reg_write(UC_X86_REG_EDI, actor)
        cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
        cpu.emu_start(0x67B3D8, 0x67B3DE, count=1)
        cpu.emu_start(0x67B3F8, 0x67B40E, count=16)
        child = cpu.reg_read(UC_X86_REG_EBX)
        cannon = []
        for down in (0, 1):
            m.write(actor + 0x3458, down)
            m.call(0x6FDF20, actor, actor+4, actor+8, actor+12)
            cannon.append([m.read(actor+col) for col in [4, 8, 12]])
        result[str(job)] = dict(frames=frames, draw=effects, flame=flame, steyr=steyr,
                                flash=flash, explosion=child, cannon=cannon)
    return result


def collect(server=SERVER, job=5):
    """逐条比对原档和运行档，输出所有技能及三位 NPC 对应的职业名单。"""
    raw, _, _, off = load_pe(ROOT / 'raw-exe/DNF.exe')
    root = load_sources()['client']
    original = Archive.open(root / 'Script.pvf')
    client = Archive.open(ROOT / 'dnf-client/Script.pvf')
    assert sha(original.data) == '5f5d27d768b1da2c19857662b5b1450f7d83ee7ebd1979858f260455f93c3230'
    meta = dict(exe=sha(raw), pvf=sha(original.data), installed=sha(client.data), files={})
    ranges = [(0x6FD550, 0x6FD8C5), (0x702420, 0x702E88), (0x98B55D, 0x98B795),
              (0x4E24F0, 0x4E29B6), (0x5BC2C0, 0x5BE693), (0x70B370, 0x70B516),
              (0x706CF0, 0x707500), (0x71040B, 0x71085C), (0x70F621, 0x70F89E),
              (0x67AF12, 0x67B866), (0x67BF50, 0x67C210), (0x6FDF20, 0x6FDF9C),
              (0x724CEA, 0x724F20), (0x716644, 0x71689A), (0x71B539, 0x71B992)]
    meta['ranges'] = {f'{a:X}..{b:X}': sha(raw[off(a):off(b)]) for a, b in ranges}
    with ZipFile(server) as z:
        meta['server'] = {n: sha(z.read('Citris60-Server/src/Citris60.Server/' + n))
                          for n in ('Rules/World/CharacterGrowthAndSkills.cs',
                                    'Handlers/Items/SkillHandlers.cs', 'Handlers/Dungeon/QuestsHandler.cs')}

    def read(path):
        """比较同一路径解包数据；字符串表从本机原目录核对。"""
        if path.startswith('Strings/'):
            body = (root / path).read_bytes()
            assert body == (ROOT / 'dnf-client' / path).read_bytes(), path
            text = body.decode('gbk')
        else:
            body = original.read(path)
            assert body == client.read(path), path
            text = decode(body)[1]
        if not path.endswith('.skl'):
            meta['files'][path] = sha(body)
        return text

    names = dict(line.split('>', 1) for f in ['character', 'skill']
                 for line in read(f'Strings/{f}.txt').splitlines() if '>' in line)
    char = read('character/gunner/atgunner.chr' if job == 5 else 'character/gunner/gunner.chr')
    growth = char.split('[growtype 3]')[1].split('[growtype 4]')[0]
    job_key = re.findall(r'<0::([^>]+)>', char.split('[growtype name]')[1].split('[width]')[0])[2]
    awaken_key = re.search(r'\[awakening name\]\s+<0::([^>]+)>', growth)[1]
    meta['names'] = [names[job_key], names[awaken_key]]
    meta['initial'] = pairs(numbers(char.split('[growtype 1]')[0], 'skill'))
    meta['growth'] = pairs(numbers(growth.split('[awakening 1]')[0], 'skill'))
    meta['awakening'] = pairs(numbers(growth.split('[awakening 1]')[1], 'awakening skill'))
    read('npc/npc.lst')
    teachers = {}
    for entry in registry(original, 'npc/npc.lst'):
        if entry['id'] in (1, 17, 27):
            tag = re.search(r'\[skill\]\s*`\[' + ('at gunner' if job == 5 else 'gunner') + r'\]`([\d\s]+)\[/skill\]', read(entry['path']))
            teachers[str(entry['id'])] = list(map(int, tag[1].split()))
    meta['teachers'] = teachers
    read('skill/skilllist.lst')
    table = next(r['path'] for r in registry(original, 'skill/skilllist.lst') if r['id'] == job)
    read(table)
    rows, armor, targets = [], {}, {}
    for entry in registry(original, table):
        number, path = entry['id'], entry['path']
        text = read(path)
        name = names[re.search(r'\[name\]\s+<12::([^>]+)>', text)[1]]
        caps = numbers(text, 'growtype maximum level')
        second = numbers(text, 'second growtype maximum level')
        fit = numbers(text, 'skill fitness growtype')
        awaken = numbers(text, 'skill fitness second growtype')
        steal = numbers(text, 'steel learning skill')
        if number in (21, 44):
            targets[number] = numbers(text, 'static data')
        if number == 21:
            width, *rates = numbers(text, 'level info')
            assert width == 1
        if number in (173, 92):
            armor[number] = numbers(text, 'static data')
        if second and second[4] > 0 and 1 in awaken:
            group = '觉醒'
        elif not caps[2]:
            group = '其他转职或未开放'
        elif caps[0]:
            group = '职业通用' if number < 169 else '跨职业'
        elif number in teachers['27'] and 2 not in fit and steal[:1] == [1]:
            group = '偷学'
        else:
            group = '转职'
        rows.append(dict(id=number, name=name, group=group, path=path, maximum=caps,
                         second=second, fit=fit, awakening=awaken, steel=steal,
                         required=numbers(text, 'required level'), interval=numbers(text, 'required level range'),
                         cost=numbers(text, 'purchase cost'), prereqs=numbers(text, 'pre required skill'),
                         sha256=sha(original.read(path))))
    meta['availability'] = original_availability()
    meta['geometry'] = original_geometry()
    # 706D0F 将性别决定的两个动作帧交给两份武器 ANI，换向时可能复用其中一幅图。
    first, last = meta['geometry'][str(job)]['frames']
    layers = {}
    for skill, weapon, action in (
        ('12/1', 'gatling', 'frontrapid'), ('12/2', 'gatling', 'uprapid'),
        ('13/1', 'flamethrower', 'frontrapid'), ('36/1', 'flamethrowerboost', 'frontrapid'),
        ('39/1', 'laserrifleeffect', 'frontrapid'), ('40/1', 'steyrheavyrifle', 'frontonce'),
        ('75/2', 'stinger', 'uponce'),
    ):
        layers[skill] = []
        for suffix in 'ab':
            prefix = 'at' if job == 5 else ''
            path = f'character/gunner/effect/animation/subweapon/{weapon}/{prefix}{action}1{suffix}.ani'
            body = original.read(path)
            assert body == client.read(path), path
            frames = parse_ani(body)['frames']
            layers[skill].append(dict(path=path, sha256=sha(body), frames=[
                [v.get('image_frame'), *v['image_position']] for v in frames[first:last + 1]]))
    meta['draw_layers'] = layers
    meta['masteries'] = original_masteries(targets, rates, job)
    machine = OriginalMastery()
    # 用固定的五件重甲测试输入，单独改变已学技能集合。
    meta['worn'] = [[3, 12 + 7 * i, 2 + i, False] for i in range(5)]
    meta['armor'] = [dict(learned=ids, values=machine.evaluate(job, armor, ids, meta['worn']))
                     for ids in [[], [173], [92], [92, 173]]]
    return rows, meta


def serialize(rows, meta):
    """单独保存一行一技能的清单及原指令、CHR、NPC 的计算样本。"""
    output = io.StringIO()
    writer = csv.DictWriter(output, fieldnames=rows[0], delimiter='\t', lineterminator='\n')
    writer.writeheader()
    for row in rows:
        writer.writerow({k: ' '.join(map(str, v)) if isinstance(v, list) else v for k, v in row.items()})
    return {OUTPUT.with_suffix('.tsv'): output.getvalue(),
            OUTPUT.with_suffix('.json'): json.dumps(meta, ensure_ascii=False, indent=2) + '\n'}


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--server', type=Path, default=SERVER)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    records, report = collect(args.server)
    for path, body in serialize(records, report).items():
        if args.check:
            assert body == path.read_text(encoding='utf8'), path
        else:
            path.write_text(body, encoding='utf8', newline='\n')
    print(len(records), report['names'], report['availability']['5']['cancel'])
