"""从 AradCartel.wdm、全部任务迷宫与 MAP 直接行核查陌路者要塞的资源和怪物。"""
import argparse
import hashlib
import json
import re
from pathlib import Path

from audit_death_actions import placements, registry, relative
from audit_underfoot import ROOT, Archive, run_example, strings
from audio_resources import build as build_audio, registered_tags
from dungeon_resources import collect_maps
from monster_act_objects import script_dependencies, original_images
from noirpera_apc_audit import collect_apcs, parse
from noirpera_apc_resources import mounted_images
from town_area_resources import gate_files
from version_manifest import load_sources

ROOT_DIR = ROOT / 'dnf-client'
WORLD = 'worldmap/aradcartel.wdm'


def gate_images(pvf, objects, gates):
    """622838 只用本槽的 (0, variation) 展开 ANI 图名。开、关两个方向都保留。"""
    variants = {}
    for number in sorted(gates):
        owner = objects[number]
        for name, mode, variant in gate_files(pvf.read(owner).decode('cp949', 'replace')):
            if not name or not name.lower().endswith('.ani') or variant == -1:
                continue
            if mode not in (0, 1, 2):
                raise ValueError((number, name, mode))
            for image in parse(pvf.read(relative(owner, name)))['image_paths']:
                pattern = image['text'].lower().replace('\\', '/')
                if '%' not in pattern:
                    continue
                if not pattern.startswith('sprite/'):
                    pattern = 'sprite/' + pattern
                path = pattern % (0, variant)[:pattern.count('%')]
                variants.setdefault(pattern, set()).add(path)
    return {pattern: sorted(files) for pattern, files in sorted(variants.items())}


def audit(census):
    """保留每张地图的重复摆放行，区分怪物、APC、OBJ 和原生间接创建。"""
    source = load_sources()['client']
    origin = Archive.open(source / 'Script.pvf')
    pvf = Archive.open(ROOT_DIR / 'Script.pvf')
    tables = {k: registry(pvf, k) for k in ('dungeon', 'monster', 'aicharacter', 'passiveobject')}
    names = {k: strings(k) for k in tables}

    def label(kind, index):
        """缺少中文键时保留实际脚本路径。"""
        path = tables[kind][index]
        body = pvf.read(path).decode('cp949', 'replace')
        key = re.search(r'\[(?:name|minimum info)\]\s*<\d+::([^>]+)>', body)
        return names[kind].get(key[1], path) if key else path

    entries = re.search(rb'\[dungeon\](.+?)\[/dungeon\]', pvf.read(WORLD), re.S)[1].split()
    roots, apcs, summary, maps = set(), {}, {}, {}
    for ident, quest in zip(entries[::2], entries[1::2], strict=True):
        dungeon = int(ident)
        data = census['dungeons'][str(dungeon)]
        if data['errors'] or data['layouts'] != data['mazes']:
            raise ValueError(data)
        mobs, objects, characters, traps = set(), set(data['gates']), set(), set()
        events = {}
        dgn = pvf.read(tables['dungeon'][dungeon]).decode('cp949', 'replace')
        for tag, block in re.findall(r'\[(event monster2?)\](.*?)\[/\1\]', dgn, re.S):
            values = [int(n) for n in block.split()]
            # 899580 用二整数头和五整数行保存两类活动。声明不等于活动已开启。
            if len(values) < 2 or (len(values) - 2) % 5:
                raise ValueError((dungeon, tag, values))
            events[tag] = dict(header=values[:2], rows=[values[i:i + 5] for i in range(2, len(values), 5)])
            roots.update(tables['monster'][index] for index in values[2::5])
        rooms = sorted(set(data['rooms'] + data['seals'] + data['specified']))
        for room in rooms:
            path = census['maps'][str(room)]['path']
            body = pvf.read(path).decode('cp949', 'replace')
            rows = list(placements(body))
            mobs.update(n for k, n in rows if k == 'monster')
            objects.update(n for k, n in rows if k == 'passiveobject')
            for obj in census['maps'][str(room)]['special']:
                for item in obj['contents']:
                    content = item.get('Entry', {})
                    if content.get('kind') == '[trap]':
                        traps.add(content['parameters'][0])
            actors = []
            for block in re.findall(r'\[ai character\](.*?)\[/ai character\]', body, re.S):
                tokens = iter(block.split())
                for row in zip(*([tokens] * 8), strict=True):
                    n = int(row[0])
                    characters.add(n)
                    apcs[n] = tables['aicharacter'][n]
                    actors.append([n, row[4], row[5]])
            maps[room] = dict(path=path, rows=rows, apcs=actors)
        roots.update(tables['monster'][i] for i in mobs)
        roots.update(tables['passiveobject'][i] for i in objects | traps)
        summary[dungeon] = dict(name=label('dungeon', dungeon), quest=int(quest),
                                layouts=data['layouts'], rooms=rooms, gates=data['gates'],
                                monsters={i: label('monster', i) for i in sorted(mobs)},
                                apcs={i: label('aicharacter', i) for i in sorted(characters)},
                                objects=sorted(objects), traps=sorted(traps), events=events)

    # 6632E4 的 8175 由 8172 移除生成，AEBA2B 的预警交 48012。
    roots.update(tables['passiveobject'][n] for n in (8175, 48012))
    # CNOvergrowthEntangle 与 CNDropBomb 由类构造和更新入口给出额外粒子路径。
    roots.add('passiveobject/monster/cosmofiend/particle/entangleexp.ptl')
    roots.add(relative(tables['passiveobject'][8172], 'Particle/DropBombTail.ptl'))
    images, scripts, missing = script_dependencies(pvf, roots, tables['passiveobject'], tables['monster'])
    apc = collect_apcs(pvf, apcs, [], [])
    todo = [p for p in scripts if p.endswith('.mob')]
    while todo:
        owner = todo.pop()
        for filename in re.findall(rb'`([^`]+\.ai)`', pvf.read(owner), re.I):
            path = relative(owner, filename.decode('cp949'))
            if path in scripts:
                continue
            if path not in pvf.by_path:
                missing.add((owner, 'PVF', path))
                continue
            scripts[path] = hashlib.sha256(pvf.read(path)).hexdigest()
            todo.append(path)
    scripts.update(apc['scripts'])
    for path in [WORLD, *(tables['dungeon'][i] for i in summary), *(r['path'] for r in maps.values())]:
        scripts[path] = hashlib.sha256(pvf.read(path)).hexdigest()
    images = set(images) | set(apc['images'])
    available = registered_tags((source / 'audio.xml').read_bytes())
    tags = {'BOMB_DROP', 'FIRE_EXPLOSION_CREATE'}
    for path in scripts:
        raw = pvf.read(path)
        if path.endswith('.ani'):
            for frame in parse(raw)['frames']:
                tags.update(p['value']['value']['text'] for p in frame['parameters'] if p['code'] == 16)
        else:
            tags.update(t for t in re.findall(r'`([A-Za-z0-9_]+)`', raw.decode('cp949', 'replace')) if t in available)
    tags.discard('')
    mounted = mounted_images(ROOT_DIR, exclude='dungeon-fortress')
    for manifest in ('dungeon-entry', 'item-info'):
        data = json.loads((ROOT_DIR / f'{manifest}-resources.json').read_bytes())
        mounted.update(r['path'] for package in data['packages'] for r in package['entries'])
    audio = set()
    for path in ROOT_DIR.glob('*-audio.json'):
        if path.name != 'fortress-audio.json':
            audio.update(json.loads(path.read_bytes()).get('tags', []))
    audio.update(json.loads((ROOT_DIR / 'audio-resources.json').read_bytes())['tags'])
    gates = {index for dungeon in summary.values() for index in dungeon['gates']}
    patterns = gate_images(pvf, tables['passiveobject'], gates)
    images = (images - set(patterns)).union(*patterns.values())
    if unresolved := [path for path in images if '%' in path]:
        raise ValueError(unresolved)
    need = images - mounted
    absent = need.difference(original_images(source)) if need else set()
    return dict(dungeons=summary, maps=maps, scripts=scripts, apcs=apc['apcs'],
                exe_sha256=hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                original_pvf=hashlib.sha256(origin.data).hexdigest(),
                pvf=hashlib.sha256(pvf.data).hexdigest(),
                modified=sorted(k for k in scripts if origin.read(k) != pvf.read(k)),
                missing=sorted(missing), missing_apc=apc['missing'], images=sorted(images),
                patterns=patterns, missing_images=sorted(absent), extra_images=sorted(need - absent),
                extra_audio=sorted(tags - audio), tags=sorted(tags))


def evidence(report):
    """固化按原 AIC 选择的输入名与每份 KEY 的实际创建顺序，供独立回放比较。"""
    data = {k: report[k] for k in ('exe_sha256', 'original_pvf', 'pvf', 'dungeons', 'missing')}
    data['apcs'] = {}
    for index, row in report['apcs'].items():
        active = row['selected_keys']
        files = {r['name']: r['file'] for r in row['key_stream'] if r['name'] in active}
        data['apcs'][index] = dict(path=row['path'], selected_keys=active,
            creations={k: [c['index'] for c in row['creations'] if c['file'] == f] for k, f in files.items()})
    return json.dumps(data, ensure_ascii=False, indent=2, sort_keys=True) + '\n'


def main():
    """只补本地原档存在且其他正式清单没有覆盖的图片和音效。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--census', type=Path)
    parser.add_argument('--pack', action='store_true')
    parser.add_argument('--evidence', action='store_true')
    options = parser.parse_args()
    report = audit(json.loads(options.census.read_bytes()) if options.census else run_example('dungeon_object_audit'))
    target = ROOT / 'artifacts/fortress/audit.json'
    target.parent.mkdir(exist_ok=True, parents=True)
    target.write_text(json.dumps(report, ensure_ascii=False, sort_keys=True, indent=2) + '\n')
    print({k: report[k] for k in ('missing', 'missing_apc', 'missing_images', 'extra_images', 'extra_audio')})
    if options.evidence:
        (ROOT / 'docs/pvf-script/evidence/fortress.json').write_text(evidence(report))
    if options.pack:
        client = load_sources()['client']
        if report['extra_images']:
            collect_maps(client, ROOT_DIR, set(report['extra_images']), report['scripts'], 'fortress',
                         refresh_manifest=True, package_name='dungeon_fortress_{sha256}')
        if report['extra_audio']:
            build_audio(client, ROOT_DIR, False, breakables=set(report['extra_audio']),
                        breakable_group='fortress', refresh_manifest=True, content_addressed=True)


if __name__ == '__main__':
    main()
