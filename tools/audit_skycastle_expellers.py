"""核对天空之城的驱逐者摆放和召唤声明。输出按候选 MAP 去重，不代表一次通关的数量。"""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import re

from audit_box_monsters import load_inputs
from audit_death_actions import BLOCK, ROOT, registry, relative
from audit_underfoot import strings
from monster_act_objects import script_dependencies

EVIDENCE = ROOT / 'docs/pvf-script/evidence'


def monster_rows(text):
    """按 dungeon_map.rs 的 Monster::read 顺序跳过精英附加属性，保留原行的等级和类型。"""
    for tag, block in BLOCK.findall(text):
        if tag not in ('monster', 'monster condition'):
            continue
        fields = block.splitlines()
        start = 0
        while start < len(fields):
            index, auto_level, level, _, _, _, _, _, copy, kind = fields[start:start + 10]
            start += 10
            if kind in ('`[champion]`', '`[super champion]`'):
                start += 1 + int(fields[start])
            yield int(index), tag, int(auto_level), int(level), copy.strip('`'), kind.strip('`')
        if start != len(fields):
            raise ValueError('MAP 怪物行长度异常')


def external_references(pvf, family):
    """在整个 PVF 内另查装备、道具和 ACT 的固定召唤编号，保留桑德尔技能的原始静态参数。"""
    calls = Counter()
    for path in pvf.by_path:
        if not path.endswith(('.equ', '.stk', '.act')):
            continue
        raw = pvf.read(path)
        if b'[summon monster]' not in raw.lower():
            continue
        for key in re.findall(rb'\[summon monster\]\s*(?:\[index\]\s*)?(\d+)', raw, re.I):
            if int(key) in family:
                calls[int(key), path] += 1
    skill = 'skill/mage/summonsandor.skl'
    data = re.search(rb'\[static data\](.*?)\[/static data\]', pvf.read(skill), re.S)[1]
    return dict(fixed_summon_monster=[dict(index=i, path=p, rows=c) for (i, p), c in sorted(calls.items())],
                skill_static_data={skill: list(map(int, data.split()))})


def audit(pvf, census):
    """用同版工厂类型识别异名怪，按 WDM 入口逐个检查所有迷宫、指定房、任务房和封印房。"""
    native = json.loads((EVIDENCE / 'monster-native-types.json').read_bytes())
    if hashlib.sha256(pvf.data).hexdigest() != native['pvf_sha256']:
        raise ValueError('PVF 与工厂证据版本不同')
    tables = {k: registry(pvf, k) for k in ('worldmap', 'dungeon', 'monster', 'passiveobject')}
    names = {k: strings(k) for k in ('dungeon', 'monster')}
    mobs = tables['monster']
    objects = tables['passiveobject']

    def script(path):
        """按脚本登记路径读原始文本。"""
        return pvf.read(path).decode('cp949', 'replace')

    def name(kind, index):
        """只使用原版名称引用。"""
        key = re.search(r'\[name\]\s*<\d+::([^>]+)>', script(tables[kind][index]))[1]
        return names[kind][key]

    family = {}
    for key, info in native['monsters'].items():
        if '.?AVCNSoldier@@' not in info['bases'] or not info['type'].endswith('Expeller@@'):
            continue
        index = int(key)
        path = mobs[index]
        body = script(path)
        motions = re.findall(r'`([^`]+)`', re.search(r'\[etc motion\](.*?)\[/etc motion\]', body, re.S)[1])
        for motion in motions:
            pvf.read(relative(path, motion))
        data = re.search(r'\[int data\](.*?)\[/int data\]', body, re.S)[1]
        family[index] = dict(name=name('monster', index), path=path, rtti=info['type'],
                             int_data=list(map(int, data.split())), etc_motion=motions)
    groups = {}
    for key, body in re.findall(r'\[group index\]\s*(\d+)\s*\[group\](.*?)\[/group\]',
                                script('etc/hellparty.etc'), re.S):
        values = list(map(int, body.split()[1:]))
        groups[int(key)] = {i for i, apc in zip(values[::2], values[1::2], strict=True) if not apc}

    wdm = tables['worldmap'][3]
    entries = re.search(r'\[dungeon\](.*?)\[/dungeon\]', script(wdm), re.S)[1].split()
    summaries = {}
    missing = set()
    for dungeon in map(int, entries[::2]):
        layout = census['dungeons'][str(dungeon)]
        if layout['errors']:
            raise ValueError(layout['errors'])
        rooms = sorted(set(layout['rooms'] + layout['specified'] + layout['seals']))
        obj_ids = set(layout['gates'])
        placed, boxes, hell, events = set(), set(), set(), set()
        dgn = script(tables['dungeon'][dungeon])
        for _, body in re.findall(r'\[(event monster2?)\](.*?)\[/\1\]', dgn, re.S):
            events.update(map(int, body.split()[2::5]))
        by_map, configs = {}, Counter()
        for room in rooms:
            m = census['maps'][str(room)]
            obj_ids.update(row[0] for row in m['regular'])
            for row in m['special']:
                obj_ids.add(row['index'])
                for command in row['contents']:
                    if command.get('Entry', {}).get('kind') == '[monster]':
                        boxes.add(command['Entry']['parameters'][0])
                    for group, _, _ in command.get('HellParty', ()):
                        hell.update(groups[group])
            counts = Counter()
            for index, *config in monster_rows(script(m['path'])):
                placed.add(index)
                if index in family:
                    counts[index] += 1
                    configs[(index, *config)] += 1
            if counts:
                by_map[room] = dict(sorted(counts.items()))
        roots = [objects[i] for i in obj_ids] + [mobs[i] for i in placed | boxes | hell | events]
        _, scripts, gaps = script_dependencies(pvf, roots, objects, mobs)
        missing.update(gaps)
        summons = sorted(p for p in scripts if p.endswith('.act') and '[SUMMON MONSTER]' in script(p).upper())
        summaries[dungeon] = dict(name=name('dungeon', dungeon), rooms=len(rooms), seals=layout['seals'],
                                   expellers_by_map=by_map,
                                   configs=[[*key, count] for key, count in sorted(configs.items())],
                                   event_mobs=sorted(events), box_mobs=sorted(boxes), hell_mobs=sorted(hell),
                                   summon_actions=summons)

    return dict(scope='按 MAP 去重。副本内只查 MOB、地图 OBJ 及其引用 ACT，不含玩家、APC 技能或 EXE 原生创建。全库召唤引用另列，不能据此认定会在本区出现。',
                exe_sha256=native['exe_sha256'], pvf_sha256=native['pvf_sha256'], worldmap=wdm,
                config_columns=['index', 'tag', 'auto_level', 'level', 'copy_type', 'monster_type', 'rows'],
                dungeons=summaries, family=family, missing=sorted(missing),
                external_references=external_references(pvf, family))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--example', type=Path, help='复用已构建的 dungeon_object_audit')
    args = parser.parse_args()
    print(json.dumps(audit(*load_inputs(args.example)), ensure_ascii=False, indent=2))
