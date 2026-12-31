"""只读核对 Citris-60 登记 APC 的情境发言、事件与动作 AI 返回值，以及共享角色音效。"""
from __future__ import annotations

import argparse
import csv
import json
import re
from collections import Counter, defaultdict
from pathlib import Path

from audit_monster_audio import ACT_SOUND, Sounds, digest, fields, norm
from audit_death_actions import registry
from item_script_research import registry as item_registry
from noirpera_apc_audit import pairs, script_path, section
from pvf_paths import relative
from town_area_resources import Archive, ROOT, parse
from version_manifest import load_sources, sha256

LOCAL = ROOT / 'dnf-client'
JOBS = ('swordman', 'fighter', 'gunner', 'mage', 'priest', 'at_gunner')


def table(path):
    """对应客户端 channel::strings 对 GBK 词条的精确键匹配以及重复键覆盖规则。"""
    return dict(row.split('>', 1) for row in path.read_text('gbk').splitlines()
                if not row.startswith('//') and '>' in row)


def key_rows(owner, text):
    """按 Character::parse 的登记顺序保留所有键位，单独的文件名自动取文件名主干。"""
    values = iter(re.findall(r'`([^`]*)`', section(text, 'key stream')))
    for value in values:
        name, path = ('', value) if value.lower().endswith('.key') else (value, next(values))
        yield name or Path(path.replace('\\', '/')).stem, script_path(owner, 'key', path)


def key_index(names, value):
    """引号内的数字仍是键名；数字索引原样保留，区分未登记与文件缺失。"""
    if not value.startswith('`'):
        return int(value)
    name = value.strip('`')
    return names.index(name) if name in names else -1


def ai_candidates(pvf, owner, text, names):
    """按四档的槽 0、2 递归跟随导入，记录所有返回声明。仅判断是否有声明，不求解分支条件。"""
    paths = re.findall(r'`([^`]*)`', section(text, 'ai pattern'))
    if len(paths) % 4:
        raise ValueError(f'{owner} 的 AI 槽未按四项成组')
    roots = [script_path(owner, 'ai', path) for path in paths if path]
    pending = [script_path(owner, 'ai', name) for name in paths[::2] if name]
    missing = {p for p in roots if p not in pvf.by_path}
    results, visited = set(), set()
    while pending:
        path = pending.pop()
        if path in visited:
            continue
        visited.add(path)
        if path not in pvf.by_path:
            missing.add(path)
            continue
        data = pvf.read(path).decode('cp949')
        pending.extend(script_path(owner, 'ai', name)
                       for name in re.findall(r'\[import ai\]\s*`([^`]+)`', data, re.I))
        results.update(key_index(names, value) for value in re.findall(
            r'\[return(?: str)?\]\s*(`[^`]*`|[-+]?\d+)', data, re.I))
    return results, sorted(missing)


def speeches(pvf, index, owner, text, keys, candidates, tables):
    """保留原行号和选择器。按最后一组内的同类同键累计值核算可抽取区间，缺概率不补数。"""
    names = [name for name, _ in keys]
    totals = Counter()
    start = text.rfind('[speech on situation]')
    rows = []
    for match in re.finditer(r'^\[on ([^\]]+)\]([^\[]*)', text, re.M):
        situation, values = match[1], match[2].strip().splitlines()
        if len(values) > 3 or (situation in ('key', 'attack')) != (len(values) == 3):
            raise ValueError((owner, match[0]))
        ref = re.fullmatch(r'<(\d+)::([^>]+)>', values[0])
        if not ref:
            raise ValueError((owner, values))
        number, token = int(ref[1]), ref[2]
        original, local = [d.get(token) for d in tables[number]]
        probability = int(values[1]) if len(values) > 1 else None
        selector = values[2] if len(values) == 3 else ''
        key = key_index(names, selector) if selector else None
        faults = []
        if not (original or '').strip():
            faults.append('原表缺词')
        if local != original:
            faults.append('项目词条不同')
        if match.start() < start:
            faults.append('非最后一组')
        if key is not None:
            if not 0 <= key < len(keys):
                faults.append('键未登记')
            elif keys[key][1] not in pvf.by_path:
                faults.append('原档缺 KEY')
            elif key not in candidates:
                faults.append('事件及动作 AI 未见返回')
        mark = (situation, key)
        if probability is None:
            faults.append('原档缺概率')
        elif probability == 0:
            faults.append('概率为零')
        elif totals[mark] >= 100:
            faults.append('前序累计已满')
        if match.start() >= start:
            totals[mark] += probability or 0
        rows.append(dict(id=index, file=owner, line=text.count('\n', 0, match.start()) + 1,
                         event=situation, reference=values[0], probability=probability, selector=selector,
                         key_index=key, text_present=bool((local or '').strip()), issues='|'.join(faults),
                         text=local))
    return rows


def sound_references(pvf, profiles):
    """按职业、装备、快捷物品、技能清单与 KEY 的直接创建物追踪声明，不据此认定实战可达。"""
    def registered(path):
        """读取含多字节资源名的装备、道具和技能登记表。"""
        return {r['id']: r['path'] for r in item_registry(pvf, path)}

    chrs = registry(pvf, 'character')
    objects = registry(pvf, 'passiveobject')
    equip = registered('equipment/equipment.lst')
    items = registered('stackable/stackable.lst')
    skills = [registered('skill/' + job.replace('_', '') + 'skill.lst') for job in JOBS]
    owners = defaultdict(set)
    refs = defaultdict(set)
    summons = defaultdict(set)
    object_rows, item_rows = [], []
    for index, (job, owner, text, keys, candidates) in profiles.items():
        owners[chrs[job]].add(index)
        if JOBS[job] in ('gunner', 'at_gunner'):
            owners['etc/gunnerdefaultguninfo.etc'].add(index)
        for item, _, _ in pairs(section(text, 'equipment'), 3):
            owners[equip[item]].add(index)
        quick = pairs(section(text, 'quick item'))
        for item, _ in quick:
            owners[items[item] if item in items else equip[item]].add(index)
        for label in ('quick skill', 'skill'):
            for skill, _ in pairs(section(text, label)):
                owners[skills[job][skill]].add(index)
        input_slots = defaultdict(set)
        for k, (name, path) in enumerate(keys):
            if path not in pvf.by_path:
                continue
            owners[path].add(index)
            body = pvf.read(path).decode('cp949')
            for slot in re.findall(r'\[input\]\s*(?:\[state check2?\]\s*)?`([1-6])`', body, re.I):
                input_slots[int(slot)].add(k)
            for number in sorted(set(re.findall(r'\[CREATE PASSIVEOBJECT\]\s*\[INDEX\]\s*(\d+)', body, re.I))):
                object_rows.append(dict(id=index, slot=k, key=name, candidate=k in candidates, key_file=path,
                                        object_id=number, object_file=objects[int(number)]))
            for particle in re.findall(r'\[PARTICLE FILENAME\]\s*`([^`]+)`', body, re.I):
                owners[relative(owner, particle)].add(index)
        for slot, (item, count) in enumerate(quick, 1):
            if item not in items:
                continue
            data = dict((tag, values) for tag, _, values in fields(pvf.read(items[item]).decode('cp949', 'replace')))
            if data['[stackable type]'][0] not in ('[throw]', '[set]'):
                continue
            obj = int(data['[int data]'][0])
            if obj in objects:
                owners[objects[obj]].add(index)
            item_rows.append(dict(id=index, quick_slot=slot, item_id=item, count=count, item_file=items[item],
                                  object_id=obj, object_file=objects.get(obj, ''),
                                  keys=','.join(map(str, sorted(input_slots[slot]))),
                                  candidates=','.join(map(str, sorted(input_slots[slot] & candidates)))))
    for job, name in enumerate(JOBS):
        source = f'crates/game/src/jobs/{name}/mod.rs'
        text = (ROOT / source).read_text()
        labels = re.findall(r'^\s*(death|attack|jump|back_step|jump_attack|dash_attack|damage|no_mana|cool_time):\s*"([^"]*)"', text, re.M)
        if len(labels) != 9:
            raise ValueError(f'职业动作声音表变更 {source}')
        for field, tag in labels:
            if tag:
                refs[tag, source, field].update(owners[chrs[job]])

    seen, missing = defaultdict(set), defaultdict(set)
    pending = list(owners)
    while pending:
        path = pending.pop()
        ids = owners[path] - seen[path]
        if not ids:
            continue
        seen[path].update(ids)
        if path not in pvf.by_path:
            missing[path].update(ids)
            continue
        raw = pvf.read(path)
        if path.endswith('.ani'):
            for frame, row in enumerate(parse(raw)['frames']):
                for parameter in row['parameters']:
                    if parameter['code'] == 16:
                        tag = parameter['value']['value']['text']
                        if tag:
                            refs[tag, path, f'[PLAY SOUND] frame {frame}'].update(ids)
            continue
        body = raw.decode('cp949', 'replace')

        def visit(target):
            """多个模板可共享同一路径，仅传播本次新增的 APC 编号。"""
            if ids - owners[target]:
                owners[target].update(ids)
                pending.append(target)

        for label, line, values in fields(body):
            if label == '[sound category]':
                for i, event in enumerate(values):
                    if event.startswith('[') and i + 1 < len(values):
                        refs[values[i+1], path, f'{label}{event} L{line}'].update(ids)
            elif label.lower() in ('[weapon wav]', '[custom wav]', '[use wav]', '[hit wav]',
                                   '[create sound]', '[start sound]') or label in ACT_SOUND:
                for name in values[::ACT_SOUND.get(label, 1)]:
                    if name:
                        refs[name, path, f'{label} L{line}'].update(ids)
            elif label == '[string]' and path.endswith('.etc'):
                for name in values:
                    if name and not name.lower().endswith('.ptl'):
                        refs[name, path, f'{label} L{line}'].update(ids)
            for name in values:
                if '%' in name or path.endswith('.key'):
                    continue
                if name.lower().endswith(('.ani', '.atk', '.act', '.ptl')):
                    base = 'equipment/character/particle/' if (
                        path.endswith('.equ') and label == '[passive object]') else path
                    target = relative(base, name)
                    root = norm(name)
                    visit(root if target not in pvf.by_path and root in pvf.by_path else target)
        for kind, number in re.findall(r'\[(CREATE PASSIVEOBJECT|SUMMON MONSTER)\]\s*\[INDEX\]\s*(\d+)', body, re.I):
            if kind.upper() == 'CREATE PASSIVEOBJECT':
                visit(objects[int(number)])
            else:
                summons[int(number)].update(ids)
        for include in re.findall(r'<include>\s*`([^`]+)`', body, re.I):
            visit(norm(include))
    return refs, seen, missing, summons, object_rows, item_rows


def write_table(dest, rows):
    """输出 TSV，路径和引用可直接用于回查，不导出原版音频或完整脚本文本。"""
    with dest.open('w', encoding='utf-8', newline='') as stream:
        writer = csv.DictWriter(stream, list(rows[0]), delimiter='\t', lineterminator='\n')
        writer.writeheader()
        writer.writerows(rows)


def audit(output):
    """分别统计登记角色与额外 AIC 文件，对比两个归档中实际读取的脚本和文本引用。"""
    client = load_sources()['client']
    pvf = Archive.open(client / 'Script.pvf')
    project = Archive.open(LOCAL / 'Script.pvf')
    apcs = registry(pvf, 'aicharacter')
    tables, text_files = {}, {}
    for match in re.finditer(r'(\d+)\s+`([^`]+)\.kor\.str`', pvf.read('string.lst').decode('cp949')):
        name = f'Strings/{Path(match[2]).name.lower()}.txt'
        if int(match[1]) in (11, 17):
            tables[int(match[1])] = [table(root / name) for root in (client, LOCAL)]
            text_files[name] = [sha256(root / name) for root in (client, LOCAL)]
    extra, files, lines, profiles, summary, missing_ai = [], set(), [], {}, [], {}
    audio_fields = Counter()
    for path in sorted(pvf.by_path):
        if path.endswith('.aic') or path.startswith('aicharacter/') and path.endswith(('.key', '.ai')):
            files.add(path)
            raw = pvf.read(path).decode('cp949')
            audio_fields.update(re.findall(r'^\[([^\]]*(?:sound|voice|wav)[^\]]*)\]', raw, re.I | re.M))
            if path.endswith('.aic') and path not in apcs.values():
                extra.append(dict(file=path, speech_rows=raw.count('[on ')))
    for index, path in sorted(apcs.items()):
        text = pvf.read(path).decode('cp949')
        identity = re.search(r'\[minimum info\]\s*<17::([^>]+)>\s*(\d+)', text)
        job = int(identity[2])
        keys = list(key_rows(path, text))
        candidates, missing = ai_candidates(pvf, path, text, [name for name, _ in keys])
        profiles[index] = job, path, text, keys, candidates
        rows = speeches(pvf, index, path, text, keys, candidates, tables)
        if missing:
            missing_ai[index] = missing
        lines.extend(rows)
        summary.append(dict(id=index, name=tables[17][0].get(identity[1], ''), job=job, file=path,
                            events=len(rows), issues=sum(bool(row['issues']) for row in rows),
                            absent_ai=len(missing), absent_key=sum(p not in pvf.by_path for _, p in keys)))
    refs, seen, missing, summons, object_rows, item_rows = sound_references(pvf, profiles)
    files.update(seen)
    files.update(('string.lst', 'aicharacter/aicharacter.lst', 'character/character.lst',
                  'equipment/equipment.lst', 'stackable/stackable.lst', 'passiveobject/passiveobject.lst'))
    files.update('skill/' + job.replace('_', '') + 'skill.lst' for job in JOBS)
    changed = sorted(path for path in files if path in pvf.by_path and (
        path not in project.by_path or project.read(path) != pvf.read(path)))
    audio = Sounds(client)
    sounds, samples, failures = [], set(), {}
    for (tag, path, field), ids in sorted(refs.items()):
        branches = list(audio.branches(tag))
        paths = {file for _, file, _ in branches if file}
        issues = {f'{state} {"/".join(chain)} {file}'.strip() for chain, file, state in branches if state != '完整'}
        if issues:
            failures[tag] = sorted(issues)
        samples.update(paths)
        sounds.append(dict(tag=tag, file=path, field=field, template_ids=','.join(map(str, sorted(ids))),
                           sample_count=len(paths), issues='|'.join(sorted(issues))))
    for row in summary:
        row['sound_tags'] = len({tag for (tag, _, _), ids in refs.items() if row['id'] in ids})
    result = dict(
        scope='按 AIC 登记 ID 统计，另列未登记 AIC。AI 仅查四档事件和动作脚本的返回声明，未穷尽实战条件。'
              '音效按工作区六职业动作表、CHR 全部 ANI/ATK 和武器槽、枪械表、装备、快捷物品、技能、'
              'KEY 和 STK 创建的被动对象及其直接脚本链枚举。职业共享的备用动作不代表每个模板必用。'
              '不含任意原生技能分支、装备触发图、以参数计算的对象及召唤怪物后续音效。',
        exe_sha256=sha256(ROOT / 'raw-exe/DNF.exe'),
        pvf_sha256=[digest(a.data) for a in (pvf, project)], text_sha256=text_files,
        audio_xml_sha256=sha256(client / 'audio.xml'), compared_pvf_files=len(files - set(missing)),
        changed_pvf_files=changed, registered=len(summary), unregistered=len(extra),
        speech_templates=sum(bool(row['events']) for row in summary),
        without_speech=[row['id'] for row in summary if not row['events']],
        speech_rows=len(lines), by_event=Counter(row['event'] for row in lines),
        rows_with_issues=sum(bool(row['issues']) for row in lines),
        templates_with_issues=len({row['id'] for row in lines if row['issues']}),
        issues=Counter(x for row in lines for x in row['issues'].split('|') if x),
        missing_ai=missing_ai, missing_keys=sorted({p for _, _, _, keys, _ in profiles.values()
                                                   for _, p in keys if p not in pvf.by_path}),
        aic_ai_key_audio_fields=audio_fields,
        references_by_extension=Counter(Path(p).suffix for p in seen if p in pvf.by_path),
        missing_paths={path: sorted(ids) for path, ids in sorted(missing.items())},
        monster_summons={i: sorted(ids) for i, ids in sorted(summons.items())},
        project_gap_templates=sorted({i for (tag, _, _), ids in refs.items() if '项目' in audio.status(tag) for i in ids}),
        sound_roots=len({tag for tag, _, _ in refs}), sound_files=len(samples), sound_issues=failures)
    output.mkdir(parents=True, exist_ok=True)
    write_table(output / 'templates.tsv', summary)
    write_table(output / 'speech.tsv', lines)
    write_table(output / 'sounds.tsv', sounds)
    write_table(output / 'key_objects.tsv', object_rows)
    write_table(output / 'quick_items.tsv', item_rows)
    write_table(output / 'unregistered.tsv', extra)
    (output / 'summary.json').write_text(json.dumps(result, ensure_ascii=False, indent=2) + '\n')
    print(json.dumps({key: result[key] for key in ('registered', 'speech_templates', 'speech_rows',
          'issues', 'changed_pvf_files', 'sound_roots', 'sound_files', 'sound_issues')}, ensure_ascii=False, indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, default=ROOT / 'artifacts/monster-audio/apc')
    audit(parser.parse_args().out)
