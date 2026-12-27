"""从 GBLGrim.wdm 和正式迷宫解析结果核查堕落之殿所有 MAP 行及其实际脚本资源。"""
import argparse
import hashlib
import json
import re
from pathlib import Path

from audit_death_actions import placements, registry, relative
from audit_underfoot import ROOT, Archive, run_example, strings
from audio_resources import registered_tags
from monster_act_objects import script_dependencies, original_images
from noirpera_apc_audit import collect_apcs, parse
from version_manifest import load_sources
from noirpera_apc_resources import mounted_images

CLIENT = ROOT / 'dnf-client'
WORLD = 'worldmap/gblgrim.wdm'


def audit(census):
    """同时检查任务、封印和普通房间，分别记录 MAP 直接行及派生依赖。"""
    source = load_sources()['client']
    pvf = Archive.open(source / 'Script.pvf')
    current = Archive.open(CLIENT / 'Script.pvf')
    tables = {k: registry(pvf, k) for k in ('dungeon', 'monster', 'aicharacter', 'passiveobject')}
    names = {k: strings(k) for k in tables}

    def labels(kind, ids):
        """沿 LST、脚本和原始中文表取名，无显示名时保留路径。"""
        result = {}
        for i in sorted(ids):
            path = tables[kind][i]
            key = re.search(rb'\[(?:name|minimum info)\]\s*<\d+::([^>]+)>', pvf.read(path))
            result[i] = names[kind].get(key[1].decode('cp949'), path) if key else path
        return result

    # 6D09BD、6D0797、6D0843、6D084A。落石、海星卵的间接创建另外按原工厂展开。
    roots = {'passiveobject/monster/spirit/' + name for name in (
        'animation/magelighthigherspiritthundersplash.ani', 'particle/water_spirit_higher_ice_move.ptl',
        'animation/element_water_ice_break_ldodge.ani', 'animation/element_water_ice_break_none.ani')}
    # 82C25D、82C284、82B41A 与 82C430 在派生精灵上安装原装备与死亡动作。
    roots.update(('equipment/monster/spirit/magewaterglow.equ', 'equipment/monster/spirit/magelightglow.equ',
                  'monster/spirit/wateranimation/die.ani'))
    # 695460 的原生火焰与 23014 爆炸由工厂安装，ACT 只保留主体入口。
    roots.update('passiveobject/common/particle/' + name + '.ptl' for name in (
        'shootingstarfire', 'shootingstarexpsmoke', 'shootingstarexp', 'shootingstarexpetc'))
    roots.update(tables['passiveobject'][i] for i in (1028, 1029, 48012, 1031, 23014))
    # 13021、60041 各有三只 1024。630FB9…630FC7 的三个候选没有写在卵的 ACT 中。
    roots.update(tables['monster'][i] for i in (250, 252, 253))
    maps, summary, actors = {}, {}, set()
    entries = re.search(rb'\[dungeon\](.+?)\[/dungeon\]', pvf.read(WORLD), re.S)[1].split()
    for dungeon in map(int, entries[::2]):
        data = census['dungeons'][str(dungeon)]
        if data['errors'] or data['layouts'] != data['mazes']:
            raise ValueError(data)
        monsters, objects, apcs, traps = set(), set(), set(), set()
        event = {}
        raw_dgn = pvf.read(tables['dungeon'][dungeon]).decode('cp949')
        for name in ('event monster', 'event monster2'):
            block = re.search(r'\[' + name + r'\](.*?)\[/' + name + r'\]', raw_dgn, re.S)
            if block:
                event[name] = list(map(int, block[1].split()[2::5]))
        # 只把已有同版开启条件的第一组并入运行依赖。第二组单列原始声明。
        roots.update(tables['monster'][i] for i in event.get('event monster', []))
        rooms = sorted(set(data['rooms'] + data['specified'] + data['seals']))
        for room in rooms:
            row = census['maps'][str(room)]
            text = pvf.read(row['path']).decode('cp949')
            runtime = current.read(row['path']).decode('cp949')
            for tag in ('monster', 'monster team', 'monster specific AI', 'ai character',
                        'passive object', 'special passive object'):
                section = re.compile(r'\[' + tag + r'\](.*?)\[/' + tag + r'\]', re.S | re.I)
                if section.findall(text) != section.findall(runtime):
                    raise ValueError((room, tag))
            rows = list(placements(text))
            monsters.update(n for k, n in rows if k == 'monster')
            objects.update(n for k, n in rows if k == 'passiveobject')
            local = []
            for block in re.findall(r'\[ai character\](.*?)\[/ai character\]', text, re.S):
                tokens = iter(block.split())
                for spec in zip(*([tokens] * 8), strict=True):
                    local.append(int(spec[0]))
            apcs.update(local)
            for item in row['special']:
                for command in item['contents']:
                    action = command.get('Entry', {})
                    if action.get('kind') == '[trap]':
                        traps.add(action['parameters'][0])
            maps[room] = dict(path=row['path'], rows=rows, apcs=local, special=row['special'])
        roots.update(tables['monster'][i] for i in monsters)
        roots.update(tables['passiveobject'][i] for i in objects.union(data['gates'], traps))
        actors.update(apcs)
        summary[dungeon] = dict(name=labels('dungeon', [dungeon])[dungeon], rooms=rooms, layouts=data['layouts'],
                                monsters=labels('monster', monsters), apcs=labels('aicharacter', apcs),
                                objects=sorted(objects), traps=sorted(traps), events=event, destroy=data['destroy'])
    images, scripts, missing = script_dependencies(pvf, roots, tables['passiveobject'], tables['monster'])
    for owner in list(scripts):
        if owner.endswith('.act'):
            actors.update(map(int, re.findall(rb'\[SUMMON APC\]\s*\[INDEX\]\s*(\d+)', pvf.read(owner), re.I)))
        if owner.endswith('.mob'):
            for name in re.findall(rb'`([^`]+\.ai)`', pvf.read(owner), re.I):
                path = relative(owner, name.decode('cp949'))
                if path in pvf.by_path:
                    scripts[path] = hashlib.sha256(pvf.read(path)).hexdigest()
                else:
                    missing.add((owner, 'PVF', path))
    apc = collect_apcs(pvf, {i: tables['aicharacter'][i] for i in sorted(actors)}, [], [])
    scripts.update(apc['scripts'])
    for path in [WORLD, *(tables['dungeon'][i] for i in summary), *(r['path'] for r in maps.values())]:
        scripts[path] = hashlib.sha256(pvf.read(path)).hexdigest()
    # 对应原生对象、海星卵及后继、下级精灵构造与换态、替身草人命中的声音。
    tags = {
        'TAU_EQUAKE', 'SWAMP_BUBBLE_LOOP', 'TRAP_STONE_BREAK', 'PHASE_SHIFT',
        'WRIGGLE_SLOW_LOOP', 'WRIGGLE_FAST_LOOP', 'HATCH_EGG', 'ZGM_SPRING', 'ZGM_DIE', 'R_ZGM_HIT',
        'LIGHTSOUL_ATK_1', 'LIGHTSOUL_ATK_2',
    }
    tags.update(f'{spirit}_{suffix}' for spirit in ('WATERSOUL', 'LIGHTSOUL') for suffix in
                ('ATK_1_READY', 'ATK_2_READY', '01_LOOP', 'CREATE', 'CAST', 'DIE', 'DMG'))
    available = registered_tags((source / 'audio.xml').read_bytes())
    for path in scripts:
        raw = pvf.read(path)
        if path.endswith('.ani'):
            for frame in parse(raw)['frames']:
                tags.update(p['value']['value']['text'] for p in frame['parameters'] if p['code'] == 16)
        else:
            tags.update(t for t in re.findall(r'`([A-Za-z0-9_]+)`', raw.decode('cp949', 'replace')) if t in available)
    tags.discard('')
    mounted = mounted_images(CLIENT, exclude='dungeon-gbl')
    for name in ('dungeon-entry', 'item-info', 'equipment-title'):
        manifest = json.loads((CLIENT / f'{name}-resources.json').read_bytes())
        mounted.update(r['path'] for package in manifest['packages'] for r in package['entries'])
    audio = set()
    for path in [*CLIENT.glob('*-audio.json'), CLIENT / 'audio-resources.json']:
        if path.name != 'gbl-audio.json':
            audio.update(json.loads(path.read_bytes()).get('tags', []))
    images = set(images) | set(apc['images'])
    need = {p for p in images - mounted if '%' not in p}
    absent = need.difference(original_images(source)) if need else set()
    included = [i for i, p in tables['monster'].items() if p in scripts]
    return dict(dungeons=summary, maps=maps, scripts=scripts, apcs=apc['apcs'], monsters=labels('monster', included),
                exe_sha256=hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                original_pvf=hashlib.sha256(pvf.data).hexdigest(), pvf=hashlib.sha256(current.data).hexdigest(),
                modified=sorted(k for k in scripts if current.read(k) != pvf.read(k)),
                missing=sorted(missing), missing_apc=apc['missing'], images=sorted(images),
                patterns=sorted(p for p in images if '%' in p), missing_images=sorted(absent),
                extra_images=sorted(need - absent), extra_audio=sorted(tags - audio), tags=sorted(tags))


def main():
    """完整审计结果保存在本地，入口可复用同版的地图清单。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--census', type=Path)
    parser.add_argument('--pack', action='store_true', help='从本机原包选择缺少的图像和音效')
    options = parser.parse_args()
    report = audit(json.loads(options.census.read_bytes()) if options.census else run_example('dungeon_object_audit'))
    target = ROOT / 'artifacts/fallen/audit.json'
    target.parent.mkdir(exist_ok=True, parents=True)
    target.write_text(json.dumps(report, ensure_ascii=False, sort_keys=True, indent=2) + '\n')
    print(len(report['maps']), len(report['scripts']), len(report['images']), len(report['tags']))
    print({k: report[k] for k in ('dungeons', 'missing', 'missing_apc', 'missing_images', 'extra_images', 'extra_audio', 'modified')})
    if options.pack:
        from audio_resources import build
        from dungeon_resources import collect_maps
        source = load_sources()['client']
        collect_maps(source, CLIENT, set(report['extra_images']), report['scripts'], 'gbl',
                     refresh_manifest=True, package_name='dungeon_gbl_{sha256}')
        build(source, CLIENT, False, breakables=set(report['extra_audio']), breakable_group='gbl',
              refresh_manifest=True, content_addressed=True)


if __name__ == '__main__':
    main()
