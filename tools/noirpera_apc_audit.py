"""沿诺伊佩拉地狱队伍的 AIC、AI、KEY 和创建指令核查实际声明链。"""
from collections import Counter
import hashlib
import json
import posixpath
import re
from pathlib import Path

from audit_death_actions import registry
from item_script_research import registry as item_registry
from pvf_paths import relative
from town_area_resources import Archive, ROOT, parse


def script_path(owner, directory, name):
    """9038E6/900150/900180：已有分隔符的名字是归档路径，否则加入所有者的 AI/KEY 子目录。"""
    return name.replace('\\', '/').lower() if '/' in name or '\\' in name else relative(owner, directory + '/' + name)


def section(text, name):
    """按原声明边界读取成对区段，不把后续技能或装备记录并入当前区段。"""
    found = re.search(r'\[' + re.escape(name) + r'\](.*?)\[/' + re.escape(name) + r'\]', text, re.S)
    return '' if found is None else found[1]


def pairs(body, width=2):
    """保留原声明顺序与重复编号，缺项时不悄悄补零。"""
    values = list(map(int, body.split()))
    if len(values) % width:
        raise ValueError(f'incomplete integer row: {body}')
    return [values[i:i + width] for i in range(0, len(values), width)]


def collect(pvf):
    """递归原声明而不声称条件一定成立；返回选择入口、按键和创建物之间的每条可复核边。"""
    dungeon = json.loads((ROOT / 'docs/pvf-script/evidence/noirpera-scripts.json').read_text())
    if dungeon['pvf']['sha256'] != hashlib.sha256(pvf.data).hexdigest():
        raise ValueError('诺伊佩拉声明证据的 PVF 摘要不符')
    # 70E828/70E82F 是两性 FastKnee 的运行时附层，不能从 SKL 图标反推出这些依赖。
    native_resources = [dict(entry=entry, file=path) for entry, path in (
        ('70E82F', 'character/gunner/effect/animation/fastknee.ani'),
        ('70E828', 'character/gunner/effect/animation/atfastknee.ani'),
        ('70D547', 'character/gunner/effect/animation/windmilldust1.ani'),
        ('70D57E', 'character/gunner/effect/animation/windmilldust2.ani'),
        ('70D604', 'character/gunner/effect/animation/windmilldodge.ani'),
        ('70D5FD', 'character/gunner/effect/animation/windmilldodgeat.ani'),
        ('70D6B3', 'character/gunner/effect/animation/windmilldust3.ani'),
        ('71B997', 'character/gunner/effect/animation/headshotup.ani'),
        ('71B997', 'character/gunner/effect/animation/headshotdown.ani'),
        ('679440', 'character/gunner/effect/animation/headshotmonsterdown.ani'),
        ('679440', 'character/gunner/effect/animation/headshotmonsterup.ani'),
        ('705710', 'etc/gunnerdefaultguninfo.etc'))]
    native_resources.extend(dict(entry='705E50',file=f'character/gunner/effect/animation/shooteffect/{direction}{weapon}.ani')
        for direction in ('up','down','jump') for weapon in ('pistol','musket','handcannon','bowgun'))
    native_sounds=[dict(entry='717188',tag=tag) for tag in ('R_GN_HEAD_SHOT','R_FG_HSHOT')]
    from noirpera_fighter_resources import declarations as fighter_declarations
    fighter_resources,fighter_sounds=fighter_declarations(pvf)
    native_resources.extend(fighter_resources)
    native_sounds.extend(fighter_sounds)
    from noirpera_mage_resources import declarations as mage_declarations
    mage_resources,mage_sounds=mage_declarations(pvf)
    native_resources.extend(mage_resources)
    native_sounds.extend(mage_sounds)
    # 原入口按 CHR 表选择主体及 ATK，不把效果 ANI 的引用误作完整攻击资源链。
    for chr_path in ('character/gunner/gunner.chr','character/gunner/atgunner.chr'):
        text=pvf.read(chr_path).decode('cp949')
        for tag,indices,entries in (
                ('etc motion',(9,10,14),('70D2B5','71CBEA','70E793')),
                ('etc attack info',(0,3),('70D2CA','70E793'))):
            declared=re.search(r'\['+tag+r'\](.*?)\[/'+tag+r'\]',text,re.S)
            assert declared is not None,(chr_path,tag)
            paths=re.findall(r'`([^`]*)`',declared[1])
            for index,entry in zip(indices,entries):
                native_resources.append(dict(entry=entry,file=relative(chr_path,paths[index]),
                    declaration=chr_path,tag='['+tag+']',index=index))
    return collect_apcs(pvf, dungeon['hellparty_apcs'], native_resources, native_sounds)


def collect_apcs(pvf, templates, native_resources, native_sounds):
    """从指定的 AIC 及已核对的原生调用展开装备、AI、KEY 和物件，不混入其他副本入口。"""
    tables = {kind: registry(pvf, kind) for kind in ('aicharacter', 'passiveobject', 'monster')}
    equipment = {r['id']: r['path'] for r in item_registry(pvf, 'equipment/equipment.lst')}
    skills = {job: {r['id']: r['path'] for r in item_registry(pvf, 'skill/' + name + 'skill.lst')} for job, name in
              enumerate(('swordman', 'fighter', 'gunner', 'mage', 'priest', 'atgunner'))}
    scripts, missing, rejected, edges, images, sounds = {}, set(), {}, set(), set(), set()
    rows = {}
    sounds.update(row['tag'] for row in native_sounds)
    variations_by_path={}
    for row in native_resources:
        if 'variation' in row:variations_by_path.setdefault(row['file'],set()).add(tuple(row['variation']))
    todo, key_owners, worn = [(None, row['file']) for row in native_resources], {}, set()
    for index, owner in templates.items():
        raw = pvf.read(owner)
        text = raw.decode('cp949')
        minimum = re.search(r'\[minimum info\](.*?)(?=\[)', text, re.S)[1].split()
        job, growth, level = int(minimum[1]), int(minimum[2]), int(minimum[5])
        values = re.findall(r'`([^`]*)`', section(text, 'key stream'))
        keys = []
        while values:
            first = values.pop(0)
            name, filename = ('', first) if first.lower().endswith('.key') else (first, values.pop(0))
            name = name or posixpath.splitext(posixpath.basename(filename.replace('\\', '/')))[0]
            keys.append(dict(name=name, file=script_path(owner, 'key', filename)))
        roots = [script_path(owner, 'ai', name) for name in
                 re.findall(r'`([^`]*)`', section(text, 'ai pattern')) if name]
        ai, selected, inputs, creations = set(), set(), [], []
        pending = list(roots)
        while pending:
            path = pending.pop()
            if path in ai:
                continue
            ai.add(path)
            if path not in pvf.by_path:
                missing.add(path)
                continue
            body = pvf.read(path).decode('cp949')
            for name in re.findall(r'\[import ai\]\s*`([^`]+)`', body, re.I):
                target = script_path(owner, 'ai', name)
                edges.add((path, target))
                pending.append(target)
            selected.update(re.findall(r'\[return(?: str)?\]\s*`([^`]*)`', body, re.I))
            for value in re.findall(r'\[return\]\s*(-?\d+)', body, re.I):
                if 0 <= int(value) < len(keys):
                    selected.add(keys[int(value)]['name'])
        pending = [key['file'] for key in keys if key['name'] in selected]
        active_keys = set()
        while pending:
            path = pending.pop()
            if path in active_keys:
                continue
            active_keys.add(path)
            key_owners[path] = owner
            if path not in pvf.by_path:
                missing.add(path)
                continue
            body = pvf.read(path).decode('cp949')
            for name in re.findall(r'\[import key\]\s*`([^`]+)`', body, re.I):
                target = next((key['file'] for key in keys if posixpath.basename(key['file']) == name.lower()), None)
                if target is None:
                    missing.add(script_path(owner, 'key', name))
                else:
                    edges.add((path, target))
                    pending.append(target)
            for match in re.finditer(r'\[input\]\s*(?:\[state check2?\]\s*)?`([^`]*)`\s*(-?\d+)', body, re.I):
                inputs.append(dict(file=path, key=match[1], hold=int(match[2])))
            for kind, block in re.findall(r'\[(CREATE PASSIVEOBJECT|SUMMON MONSTER)\](.*?)\[/\1\]', body, re.S):
                child = int(re.search(r'\[INDEX\]\s*(\d+)', block)[1])
                domain = 'passiveobject' if kind == 'CREATE PASSIVEOBJECT' else 'monster'
                target = tables[domain][child]
                creations.append(dict(file=path, kind=domain, index=child, target=target))
                edges.add((path, target))
                todo.append((path, target))
                particle = re.search(r'\[PARTICLE FILENAME\]\s*`([^`]*)`', block)
                if particle and particle[1]:
                    todo.append((path, relative(owner, particle[1])))
        quick = pairs(section(text, 'quick skill'))
        learned = pairs(section(text, 'skill'))
        for skill, _ in learned + quick:
            todo.append((owner, skills[job][skill]))
        for item, _, _ in pairs(section(text, 'equipment'), 3):
            todo.append((owner, equipment[item]))
            worn.add(item)
        todo.extend((owner, path) for path in sorted(ai | active_keys))
        todo.append((None, owner))
        rows[index] = dict(path=owner, job=job, growth=growth, level=level, quick_skills=quick,
                           skills=learned, ai_roots=roots, ai_files=sorted(ai),
                           selected_keys=sorted(selected), key_stream=keys, key_files=sorted(active_keys),
                           inputs=inputs, creations=creations)
    while todo:
        owner, path = todo.pop()
        if owner:
            edges.add((owner, path))
        if path in scripts or path in missing:
            continue
        if path not in pvf.by_path:
            missing.add(path)
            continue
        raw = pvf.read(path)
        scripts[path] = hashlib.sha256(raw).hexdigest()
        if path.endswith('.ani'):
            for image in parse(raw, image_table_only=True)['image_paths']:
                name = image['text'].lower().replace('\\', '/')
                if name and '%' not in name:
                    images.add('sprite/' + name.removeprefix('sprite/'))
                elif name:
                    for variation in variations_by_path.get(path,()):
                        resolved=name % variation[:name.count('%')]
                        images.add('sprite/'+resolved.removeprefix('sprite/'))
            try:
                animation = parse(raw)
                sounds.update(p['value']['value']['text'] for frame in animation['frames']
                              for p in frame['parameters'] if p['code'] == 16 and p['value']['value']['text'])
            except ValueError as error:
                rejected[path] = str(error)
            continue
        text = raw.decode('cp949', 'replace')
        if path=='etc/gunnerdefaultguninfo.etc':
            sounds.update(name for block in re.findall(r'\[string\](.*?)\[/string\]',text,re.S)
                for name in re.findall(r'`([^`]+)`',block) if not name.lower().endswith('.ptl'))
        equipment_particles={name for block in re.findall(r'\[passive object\](.*?)\[/passive object\]',text,re.S|re.I)
            for name in re.findall(r'`([^`]+\.ptl)`',block,re.I)} if path.endswith('.equ') else set()
        sounds.update(s for s in re.findall(r'\[(?:[^\]]*sound[^\]]*|hit wav)\]\s*`([^`]*)`', text, re.I) if s)
        for name in re.findall(r'`([^`]+\.(?:act|ptl|ani|atk|til))`', text, re.I):
            if '%' in name or path.endswith('.lay'):
                continue
            # 46DE7C→45A1F0 的装备运动模板统一来自此目录，不能按 EQU 所在武器目录找 PTL。
            target = relative('equipment/character/particle/' if name in equipment_particles else key_owners.get(path,path),name)
            root = name.lower().replace('\\', '/')
            if target not in pvf.by_path and root in pvf.by_path:
                target = root
            todo.append((path, target))
        for name in re.findall(r'<include>\s*`([^`]*)`', text, re.I):
            todo.append((path, name.lower().replace('\\', '/')))
        for tag, domain in (('CREATE PASSIVEOBJECT', 'passiveobject'), ('SUMMON MONSTER', 'monster')):
            for block in re.findall(r'\[' + tag + r'\](.*?)\[/' + tag + r'\]', text, re.I | re.S):
                index = re.search(r'\[INDEX\]\s*(\d+)', block, re.I)
                if index:
                    todo.append((path, tables[domain][int(index[1])]))
    from avatar_resources import dependencies
    appearance_missing = {}
    for ordinary in (False, True):
        requested, absent, owners, _ = dependencies(pvf, ordinary=ordinary, selected_ids=worn)
        images.update(requested)
        appearance_missing.update({path: sorted(ids) for path, ids in owners.items()})
    return dict(pvf_sha256=hashlib.sha256(pvf.data).hexdigest(),
                scope='原 AIC 的四个 AI 入口及递归导入声明可达；不是所有运行时条件的可满足性证明。EQU 变量图和 EXE 隐式职业资源另行闭合。',
                apcs=rows, scripts=dict(sorted(scripts.items())), edges=sorted(edges),
                images=sorted(images), sound_tags=sorted(sounds), missing=sorted(missing),
                rejected_animations=dict(sorted(rejected.items())), appearance_missing=dict(sorted(appearance_missing.items())),
                native_resources=native_resources,native_sounds=native_sounds)


def main():
    """写出独立的 APC 引用证据，不修改原 PVF。"""
    report = collect(Archive.open(ROOT / 'dnf-client/Script.pvf'))
    (ROOT / 'docs/pvf-script/evidence/noirpera-apcs.json').write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n')
    print(json.dumps(dict(apcs=len(report['apcs']), files=Counter(p.rsplit('.', 1)[-1] for p in report['scripts']),
                         images=len(report['images']), missing=report['missing']), ensure_ascii=False, indent=2))


if __name__ == '__main__':
    main()
