"""从固定 PVF 的角色装扮声明收集动作和图标，按所需 IMG 重建本地 NPK。"""
import collections
import functools
import hashlib
import json
import os
import re
import sys
from pathlib import Path
from npk_img_probe import filename_key, read_index, ROOT, load_sources
from ui_resources import write_exact

sys.path.insert(0, str(ROOT / 'tests'))
sys.path.insert(0, str(ROOT / '.agents/skills/dnf-npk-maintenance/scripts'))
from reference_pvf import Archive
from reference_ani import parse
from test_pvf import decode
import npk_maintenance as maintenance


def dependencies(archive, *, ordinary=False, selected_ids=None):
    """装扮与普通装备共用 LAY/CHR 路径和 variation，独立于 Rust 记录来源缺口。"""
    needed = collections.defaultdict(set)
    missing = collections.defaultdict(set)

    missing_owners = collections.defaultdict(set)

    @functools.cache
    def templates(path):
        """同一份 ANI 只扫描一次，保留图像表的格式字符串。"""
        return {v['text'].lower().replace('\\', '/') for v in parse(archive.read(path))['image_paths']}

    @functools.cache
    def motions(path):
        """收集动作模板，空动作不构造路径。"""
        return set(re.findall(r'`([^`]+\.ani)`', archive.read(path).decode('cp949').lower()))

    @functools.cache
    def images(directory, lay):
        """区分皮肤使用的主体和普通层使用的 LAY。"""
        result, absent = set(), set()
        for name in motions(lay):
            if lay.endswith('.lay'):
                path = name.replace('%s', directory)
            else:
                path = directory + '/' + name
            path = path.replace('\\', '/')
            if path in archive.by_path:
                result.update(templates(path))
            else:
                missing[path].add(lay)
                absent.add(path)
        return result, absent

    def collect(directory, lay, number):
        """将共享目录的动作缺口回指至每个实际声明该目录的装备编号。"""
        result, absent = images(directory, lay)
        for path in absent:
            missing_owners[path].add(int(number))
        return result

    jobs = {Path(k).stem.lower(): 'character/' + k.lower()
            for k in re.findall(r'`([^`]+)`', archive.read('character/character.lst').decode('cp949'))}
    for number, path in re.findall(r'(\d+)\s+`([^`]+)`', archive.read('equipment/equipment.lst').decode('utf-8-sig')):
        if selected_ids is not None and int(number) not in selected_ids:
            continue
        path = 'equipment/' + path.lower().replace('\\', '/')
        text = re.sub(r'//[^\n]*|/\*.*?\*/', '', decode(archive.read(path))[1].lower(), flags=re.S)
        kind = re.search(r'\[equipment type\]\s+`(\[[^`]+\])`', text)
        selected = (kind is not None and kind[1] in {
            '[weapon]', '[title name]', '[coat]', '[shoulder]', '[pants]',
            '[shoes]', '[waist]', '[amulet]', '[wrist]', '[ring]',
        }) if ordinary else re.search(r'\[equipment type\]\s+`\[\w+ avatar\]`', text)
        if not selected:
            continue
        for icon in re.findall(r'\[(?:extra icon|icon|icon mark|field image)\]\s+`([^`]+)`', text):
            needed['sprite/' + icon.replace('\\', '/')].add(int(number))
        block = re.search(r'\[expand ani\](.*?)\[/expand ani\]', text, re.S)
        directory = path.rsplit('/', 1)[0]
        if block:
            directory = re.search(r'\[expand path\]\s+`([^`]+)`', block[1])[1].rstrip('/')
        variation = re.search(r'\[variation\]\s+(\d+)\s+(\d+)', text)
        if not variation:
            continue
        values = tuple(map(int, variation.groups()))
        sources = set()
        if '`[skin avatar]`' in text:
            job = re.search(r'\[usable job\]\s+`\[([^]]+)\]`', text)[1].replace(' ', '')
            chr_path = jobs[job]
            sources.update(collect(chr_path.rsplit('/', 1)[0], chr_path, number))
        for folder, lay in re.findall(r'\[layer variation\]\s+-?\d+\s+`([^`]+)`\s+<include>\s+`([^`]+)`', text):
            sources.update(collect(directory + '/' + folder, lay, number))
        for name in sources:
            if name:
                name = name % values[:name.count('%')]
                needed[name if name.startswith('sprite/') else 'sprite/' + name].add(int(number))
    equipment_images = set(needed)
    if ordinary or selected_ids is not None:
        return needed, missing, missing_owners, set()
    for number, path in re.findall(r'(\d+)\s+`([^`]+)`', decode(archive.read('stackable/stackable.lst'))[1]):
        raw=archive.read('stackable/'+path.lower().replace('\\','/'))
        if b'[avatar jewel]' not in raw:
            continue
        text=decode(raw)[1].lower()
        if re.search(r'\[stackable type\]\s+`\[avatar jewel\]`',text):
            for icon in re.findall(r'\[(?:icon|icon mark|field image)\]\s+`([^`]+)`',text):
                needed['sprite/'+icon.replace('\\','/')].add(int(number))
    return needed, missing, missing_owners, set(needed)-equipment_images


def build(package):
    """只选择当前项目未包含的条目，每次处理一包，禁止覆盖不同正文。"""
    output = ROOT / 'dnf-client'
    client = load_sources()['client']
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    needed, missing, missing_owners, jewel_images = dependencies(Archive.open(output / 'Script.pvf'))
    existing = set()
    owners = collections.defaultdict(list)
    enumeration = []
    for root in [output, client]:
        for item in os.scandir(root / 'ImagePacks2'):
            path = Path(item.path)
            if path.suffix.lower() != '.npk':
                continue
            if root == client:
                enumeration.append(path.name)
            if root == output and path.name.startswith(('avatar_equ_', 'avatar_resolved_', 'avatar_jewel_')):
                continue
            with path.open('rb') as source:
                for index, entry in enumerate(read_index(source, path.stat().st_size, key)):
                    name = entry['path'].lower().replace('\\', '/')
                    if name not in needed:
                        continue
                    if root == output:
                        existing.add(name)
                    else:
                        source.seek(entry['offset'])
                        digest = hashlib.sha256(source.read(entry['bytes'])).hexdigest() if name in owners or name.startswith("sprite/character/priest/equipment/weapon/") else None
                        owners[name].append((path, index, digest))
    from priest_weapon_resources import order_sources
    order_sources(client, owners)
    groups = collections.defaultdict(list)
    for name in sorted(needed.keys() - existing):
        if owners[name]:
            groups[owners[name][-1][0], len(owners[name]) > 1, name in jewel_images].append(name)
    issues = {name: sorted(needed[name]) for name in sorted(needed.keys() - existing) if len(owners[name]) != 1}
    if '--audit' in sys.argv:
        gaps = collections.defaultdict(list)
        for path, ids in sorted(missing_owners.items()):
            gaps[(tuple(sorted(ids)), path.rsplit('/', 1)[0])].append(path.rsplit('/', 1)[1])
        audit = dict(requested=len(needed), existing=len(existing),
                     repacked=sum(map(len, groups.values())),
                     missing_images={k:v for k,v in issues.items() if not owners[k]},
                     resolved_duplicates={k:dict(ids=v, sources=[(p.name,i) for p,i,_ in owners[k]], selected_sha256=owners[k][-1][2]) for k,v in issues.items() if owners[k]},
                     missing_ani=[dict(ids=ids, directory=folder, files=files) for (ids, folder), files in gaps.items()])
        (ROOT/'docs/pvf-script/evidence/avatar-assets.json').write_text(
            json.dumps(audit, ensure_ascii=False, indent=2)+'\n', encoding='utf-8')
    print(len(needed), len(existing), len(groups), sum(not owners[k] for k in issues), len(missing), flush=True)
    report = dict(schema_version=1, packages=[], missing_ani={k: sorted(v) for k, v in sorted(missing.items())},
                  source_enumeration=enumeration, unresolved_images={k:v for k,v in issues.items() if not owners[k]})
    for (path, duplicate, jewel), names in sorted(groups.items()):
        print(path.name, len(names), path.stat().st_size, flush=True)
        if not package:
            continue
        raw = maintenance.read_bytes(path)
        if duplicate:
            selected = {name: owners[name][-1][1:] for name in names}
            packed, plan = maintenance.rebuild_selected(raw, key, selected)
        else:
            packed, plan = maintenance.rebuild(raw, key, include=names)
        dest = 'ImagePacks2/avatar_' + ('resolved_' if duplicate else 'jewel_' if jewel else 'equ_') + path.name.lower()
        write_exact(output / dest, packed)
        entries = {v['after']['path'].lower(): v['after']['sha256'] for v in plan['retained']}
        with (output / dest).open('rb') as source:
            check = read_index(source, len(packed), key)
            assert {v['path'].lower() for v in check} == set(names)
            for v in check:
                source.seek(v['offset'])
                assert hashlib.sha256(source.read(v['bytes'])).hexdigest() == entries[v['path'].lower()]
        report['packages'].append(dict(output=dest, source_sha256=maintenance.digest(raw),
                                       sha256=maintenance.digest(packed), entries=entries))
    if package:
        write_exact(output / 'avatar-equipment-runtime.json', (json.dumps(report, indent=2) + '\n').encode())
    else:
        print(list(issues)[:12], list(missing)[:12])


if __name__ == '__main__':
    if '--effects' in sys.argv:
        from avatar_effects import build_effects
        build_effects('--pack' in sys.argv)
    else:
        build('--pack' in sys.argv)
