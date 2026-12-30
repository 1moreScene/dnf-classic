"""用本机原档独立核算圣职者的初始、赠送、学习上限和整级购买。"""
from __future__ import annotations
from functools import cache
import re
from at_spitfire_evidence import Archive, ROOT, decode, load_sources, numbers, pairs, registry

PROFILES = (0, 1, 2, 3, 0x11, 0x12, 0x13)
DOC = ROOT / 'docs/pvf-script/priest-learning.md'


@cache
def source():
    """比较原档和运行档中实际引用的脚本，按 NPC 组和技能注册表关联。"""
    base = load_sources()['client']
    original = Archive.open(base / 'Script.pvf')
    runtime = Archive.open(ROOT / 'dnf-client/Script.pvf')

    def read(path):
        """从 Citris-60 读取，宽屏归档不应改写本次检查的脚本。"""
        data = original.read(path)
        assert runtime.read(path) == data, path
        return ' '.join(decode(data)[1].split())

    for path in ('character/character.lst', 'skill/skilllist.lst', 'skill/priestskill.lst',
                 'npc/npc.lst', 'data/skill/priest.sd'):
        read(path)
    assert next(x for x in registry(original, 'skill/skilllist.lst') if x['id'] == 4)['path'] == 'skill/priestskill.lst'
    labels = dict(s.split('>', 1) for s in (base / 'Strings/skill.txt').read_text('gbk').splitlines() if '>' in s)
    chr_data = read('character/priest/priest.chr')
    initial = dict(pairs(numbers(chr_data, 'skill')))
    gifts = {}
    for profile in PROFILES:
        value = initial.copy()
        if profile:
            grow = profile & 15
            section = chr_data.split(f'[growtype {grow+1}]', 1)[1].split(f'[growtype {grow+2}]', 1)[0]
            value.update(pairs(numbers(section, 'skill')))
            if profile >> 4:
                value.update(pairs(numbers(section.split('[awakening 1]', 1)[1], 'awakening skill')))
        gifts[profile] = value
    teachers = {}
    for npc in registry(original, 'npc/npc.lst'):
        path = npc['path']
        if path not in original.by_path:
            continue
        text = ' '.join(decode(original.read(path))[1].lower().split())
        for group in re.findall(r'\[skill\] `\[(?:priest|common)\]` (.*?)\[/skill\]', text):
            read(path)
            teachers.setdefault(npc['id'],set()).update(map(int,group.split()))
    skills = {}
    for row in registry(original, 'skill/priestskill.lst'):
        data = read(row['path'])
        key = row['id']
        title = labels[re.search(r'\[name\] <12::([^>]+)>',data)[1]]
        skills[key] = dict(name=title,path=row['path'],base=numbers(data,'growtype maximum level'),
                          second=pairs(numbers(data,'second growtype maximum level')),
                          fit=numbers(data,'skill fitness growtype'),fit2=numbers(data,'skill fitness second growtype'),
                          need=(numbers(data,'required level') or [1])[0],
                          step=(numbers(data,'required level range') or [0])[0],
                          pre=pairs(numbers(data,'pre required skill')),cost=numbers(data,'purchase cost'),
                          discount=numbers(data,'growtype fitness'),
                          teachers=[npc for npc,ids in teachers.items() if key in ids])
    return gifts, skills


def purchase(profile, key):
    """按有效职业、觉醒和角色等级推导导师上限、起始等级、六十级可达等级与净 SP。"""
    gifts, skills = source()
    s = skills[key]
    grow, stage = profile & 15, profile >> 4
    cap = s['base'][grow] if grow in s['fit'] else 0
    if stage and stage in s['fit2']:
        cap = max(cap, s['second'][grow][stage-1])
    entry = level = gifts[profile].get(key,0)
    paid = 0
    if s['teachers'] and key < 191:
        discount = s['discount'][grow] if s['discount'] else 0
        while level < cap and s['need'] + level * s['step'] <= 60:
            paid += s['cost'][min(level, len(s['cost'])-1)] * (100 - discount) // 100
            level += 1
    return cap, entry, level, paid


def rows():
    """保留全部注册号和中文原名，逐转职显示不同赠送、上限与可购等级。"""
    gifts, skills = source()
    yield '|编号|原名|未转职|圣骑士|蓝拳圣使|驱魔师|起始等级及间隔|SP|前置技能与等级|导师编号|'
    yield '|---|---|---|---|---|---|---|---|---|---|'
    for key,s in sorted(skills.items()):
        cells=[]
        for grow in range(4):
            profile=16+grow if grow else 0
            limit,gift,level,_ = purchase(profile,key)
            cell = '—'
            if limit:
                if key >= 191:
                    cell = ('公会' if key >= 200 else '副职业')+str(limit)
                elif not gift and not level:
                    cell = f'无入口/{limit}'
                else:
                    cell = f'{level}/{limit}' if level!=limit else str(level)
                    if gift:
                        cell = f'赠{gift}→'+cell if gift != level else f'赠{gift}'+(f'/{limit}' if limit!=gift else '')
                    if grow and purchase(grow,key)[0] == 0:
                        cell = '觉醒'+cell
            cells.append(cell)
        need = str(s['need']) + ('+'+str(s['step']) if s['step'] else '')
        pre = '、'.join(f'{i}×{rank}' for i,rank in s['pre']) or '—'
        teacher = '、'.join(map(str,s['teachers'])) or '—'
        cost = '→'.join(map(str,s['cost'])) or '—'
        yield '|'+ '|'.join([str(key),s['name'],*cells,need,cost,pre,teacher])+'|'


if __name__ == '__main__':
    print(*rows(),sep='\n')
