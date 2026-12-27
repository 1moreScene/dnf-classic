"""从同版 Antberr.wdm、DGN 和正式 MAP 清单递归核对根特副本、任务路线与机关资源。"""
import argparse
import hashlib
import json
from pathlib import Path
import re

from audit_death_actions import placements, registry, relative
from audit_underfoot import Archive, ROOT, run_example, strings
from audio_resources import registered_tags
from monster_act_objects import script_dependencies, original_images
from noirpera_apc_audit import collect_apcs, parse
from noirpera_apc_resources import mounted_images
from version_manifest import load_sources

WORLD = 'worldmap/antberr.wdm'
CLIENT = ROOT / 'dnf-client'


def inventory(pvf, census, tables):
    """按 DGN 的指定格、候选图及封印房取并集，分开记录仅在 MAP 标出所属副本的图。"""
    roots, apcs, summary, maps = set(), set(), {}, {}
    names = {k: strings(k) for k in tables}

    def labels(kind, indices):
        """保留编号，中文只读原始 Strings 表。"""
        result = {}
        for i in sorted(indices):
            path = tables[kind][i]
            name = re.search(rb'\[(?:name|minimum info)\]\s*<\d+::([^>]+)>', pvf.read(path))
            result[i] = names[kind].get(name[1].decode('cp949'), path) if name else path
        return result

    entries = re.search(rb'\[dungeon\](.+?)\[/dungeon\]', pvf.read(WORLD), re.S)[1].split()
    for dungeon in map(int, entries[::2]):
        d = census['dungeons'][str(dungeon)]
        if d['errors'] or d['layouts'] < d['mazes']:
            raise ValueError(d)
        rooms = set(d['rooms'] + d['specified'] + d['seals'])
        declared = {int(i) for i, row in census['maps'].items() if dungeon in row['declared']}
        mobs, actors, objects, traps = set(), set(), set(), set()
        for room in sorted(rooms | declared):
            row = census['maps'][str(room)]
            body = pvf.read(row['path']).decode('cp949')
            rows = list(placements(body))
            mobs.update(i for k, i in rows if k == 'monster')
            objects.update(i for k, i in rows if k == 'passiveobject')
            local = []
            for block in re.findall(r'\[ai character\](.*?)\[/ai character\]', body, re.S):
                tokens = iter(block.split())
                for spec in zip(*([tokens] * 8), strict=True):
                    local.append(int(spec[0]))
            actors.update(local)
            for item in row['special']:
                for command in item['contents']:
                    act = command.get('Entry', {})
                    if act.get('kind') == '[trap]':
                        traps.add(act['parameters'][0])
            maps[room] = dict(path=row['path'], rows=rows, apcs=local, special=row['special'])
        events = {int(i) for i in re.findall(rb'\[event monster2?\]\s+\d+\s+\d+\s+(\d+)',
                                               pvf.read(tables['dungeon'][dungeon]))}
        roots.update(tables['monster'][i] for i in mobs | events)
        roots.update(tables['passiveobject'][i] for i in objects.union(traps, d['gates']))
        apcs.update(actors)
        summary[dungeon] = dict(name=labels('dungeon', [dungeon])[dungeon], rooms=sorted(rooms),
                                unused=sorted(declared - rooms), mazes=d['mazes'], layouts=d['layouts'],
                                monsters=labels('monster', mobs), events=labels('monster', events),
                                apcs=labels('aicharacter', actors), objects=sorted(objects),
                                traps=sorted(traps), gates=d['gates'], seals=d['seals'])
    return roots, apcs, summary, maps


def compare_map(raw, local):
    """按原 MAP 标签分段。宽屏改动只允许涉及摆放坐标，表内顺序、队伍和编号逐行核对。"""
    def blocks(body):
        """保留重复标签的出现顺序。"""
        result = {}
        for line in body.decode('cp949').splitlines():
            word = line.strip()
            if word.startswith('['):
                key = word.lower()
            elif word:
                result.setdefault(key, []).append(word)
        return result

    origin, active = blocks(raw), blocks(local)
    result = {}
    positions = {'[monster]': (10, 3), '[passive object]': (4, 1), '[event monster position]': (3, 0)}
    for tag in sorted(origin.keys() | active.keys()):
        a, b = origin.get(tag, []), active.get(tag, [])
        if a == b:
            continue
        if tag in positions:
            length, x = positions[tag]
            changes = [(i, int(v) - int(u)) for i, (u, v) in enumerate(zip(a, b, strict=True)) if u != v]
            if any(i % length != x for i, _ in changes):
                raise ValueError((tag, changes))
            result[tag] = sorted({v for _, v in changes})
        elif tag in ('[tile]', '[extended tile]', '[animation]', '[pathgate pos]', '[dungeon start area]'):
            result[tag] = [len(a), len(b)]
        else:
            raise ValueError((tag, a, b))
    return result


def audit(census):
    """沿 ACT 创建、AI 导入和 AIC 按键递归，再核对客户端实际清单以及原档缺项。"""
    source = load_sources()['client']
    pvf = Archive.open(source / 'Script.pvf')
    installed = Archive.open(CLIENT / 'Script.pvf')
    tables = {k: registry(pvf, k) for k in ('dungeon', 'monster', 'aicharacter', 'passiveobject')}
    roots, actors, summary, maps = inventory(pvf, census, tables)
    # CNRobotRX78、CNBentinckExplosiveOil、CNKagelBomb、CNEarthBreak 原生工厂引用。
    roots.update(tables['passiveobject'][n] for n in
                 (22214, 50755, 50756, 40009, 40003, 8176, 30008, 21031, 21032))
    roots.update(('passiveobject/common/animation/earthquake.ani', 'monster/gunner/robot/particle/rx78_boom.ptl',
                  'passiveobject/common/particle/firemissileparticlefloor.ptl'))
    images, scripts, missing = script_dependencies(pvf, roots, tables['passiveobject'], tables['monster'])
    todo = [p for p in scripts if p.endswith('.mob')]
    for path in scripts:
        if path.endswith('.act'):
            for block in re.findall(rb'\[SUMMON APC\](.*?)\[/SUMMON APC\]', pvf.read(path), re.S | re.I):
                head = block.split(b'[LEVEL]')[0]
                actors.update(map(int, re.findall(rb'\b\d+\b', head)))
    while todo:
        owner = todo.pop()
        for name in re.findall(rb'`([^`]+\.ai)`', pvf.read(owner), re.I):
            path = relative(owner, name.decode('cp949'))
            if path not in pvf.by_path:
                missing.add((owner, 'PVF', path))
            elif path not in scripts:
                scripts[path] = hashlib.sha256(pvf.read(path)).hexdigest()
                todo.append(path)
    apc = collect_apcs(pvf, {i: tables['aicharacter'][i] for i in sorted(actors)}, [], [])
    scripts.update(apc['scripts'])
    for path in [WORLD, *(tables['dungeon'][i] for i in summary), *(r['path'] for r in maps.values())]:
        scripts[path] = hashlib.sha256(pvf.read(path)).hexdigest()
    tags = set('ROBOT_EX_01 ROBOT_EX_SET ROBOT_EX_READY ROBOT_MOVE_LOOP ROBOT_WORK_LOOP SPRING_UNWINDS_LOOP '
               'TINGKERBELL_ALL_ABSORB EARTHFIRE_LOOP SIZZLE_HIT FIRE_EXPLOSION_CREATE THROW_BOMB BOMB_EXPLOSION'.split())
    available = registered_tags((source / 'audio.xml').read_bytes())
    for path in scripts:
        raw = pvf.read(path)
        if path.endswith('.ani'):
            for frame in parse(raw)['frames']:
                tags.update(p['value']['value']['text'] for p in frame['parameters'] if p['code'] == 16)
        else:
            tags.update(t for t in re.findall(r'`([A-Za-z0-9_]+)`', raw.decode('cp949', 'replace')) if t in available)
    tags.discard('')
    mounted = mounted_images(CLIENT, exclude='dungeon-antberr')
    for name in ('dungeon-entry', 'item-info', 'equipment-title'):
        manifest = json.loads((CLIENT / f'{name}-resources.json').read_bytes())
        mounted.update(r['path'] for package in manifest['packages'] for r in package['entries'])
    audio = set()
    for path in [*CLIENT.glob('*-audio.json'), CLIENT / 'audio-resources.json']:
        if path.name != 'antberr-audio.json':
            audio.update(json.loads(path.read_bytes()).get('tags', []))
    images = set(images) | set(apc['images'])
    variations = {p: sorted(v for v in mounted if re.fullmatch(re.escape(p).replace('%d', '[0-9]'), v))
                  for p in images if '%d' in p}
    for pattern, paths in variations.items():
        if not paths:
            raise ValueError(f'缺少门动画引用的图集 {pattern}')
    need = {p for p in images - mounted if '%' not in p}
    absent = need.difference(original_images(source)) if need else set()
    changes = {i: diff for i, row in maps.items()
               if (diff := compare_map(pvf.read(row['path']), installed.read(row['path'])))}
    return dict(dungeons=summary, maps=maps, scripts=scripts, apcs=apc['apcs'], map_changes=changes,
                exe_sha256=hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                original_pvf=hashlib.sha256(pvf.data).hexdigest(), pvf=hashlib.sha256(installed.data).hexdigest(),
                modified=sorted(k for k in scripts if installed.read(k) != pvf.read(k)),
                missing=sorted(missing), missing_apc=apc['missing'], images=sorted(images),
                patterns=variations, missing_images=sorted(absent),
                extra_images=sorted(need - absent), missing_audio=sorted(tags - available.keys()),
                extra_audio=sorted(tags.intersection(available) - audio), tags=sorted(tags))


def main():
    """只对原客户端存在、当前地下城未覆盖的资源执行选取式打包。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--census', type=Path)
    parser.add_argument('--pack', action='store_true')
    options = parser.parse_args()
    report = audit(json.loads(options.census.read_bytes()) if options.census else run_example('dungeon_object_audit'))
    target = ROOT / 'artifacts/antberr/audit.json'
    target.parent.mkdir(exist_ok=True, parents=True)
    target.write_text(json.dumps(report, ensure_ascii=False, sort_keys=True, indent=2) + '\n')
    print({k: len(v) for k, v in report.items()})
    print({k: report[k] for k in ('missing', 'missing_audio', 'missing_apc', 'missing_images', 'extra_images', 'extra_audio', 'modified')})
    if options.pack:
        from audio_resources import build
        from dungeon_resources import collect_maps
        source = load_sources()['client']
        if report['extra_images']:
            collect_maps(source, CLIENT, set(report['extra_images']), report['scripts'], 'antberr',
                         refresh_manifest=True, package_name='dungeon_antberr_{sha256}')
        if report['extra_audio']:
            build(source, CLIENT, False, breakables=set(report['extra_audio']), breakable_group='antberr',
                  refresh_manifest=True, content_addressed=True)


if __name__ == '__main__':
    main()
