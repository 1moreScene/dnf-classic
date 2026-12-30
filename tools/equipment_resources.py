"""复用装扮的 EQU → LAY → ANI 依赖收集器，按 IMG 补齐普通装备外观。"""
import collections
import hashlib
import json
import os
from pathlib import Path
from avatar_resources import dependencies, maintenance
from character_resources import ROOT, load_sources, filename_key, read_index
from ui_resources import write_exact
from reference_pvf import Archive


def build_equipment():
    """只处理未被既有清单提供的 IMG，懒加载清单保持相同公共格式及来源缺口记录。"""
    output = ROOT / 'dnf-client'
    needed, missing, owners_missing, _ = dependencies(Archive.open(output / 'Script.pvf'), ordinary=True)
    existing = set()
    for name in ('ui-resources', 'character-resources', 'appearance-resources', 'default-weapon-resources',
                 'avatar-equipment-runtime', 'item-info-resources', 'item-icon-resources', 'job-resources',
                 'town-player-resources'):
        manifest = json.loads((output / (name + '.json')).read_bytes())
        for package in manifest['packages']:
            existing.update((entry if isinstance(entry,str) else entry['path']).lower() for entry in package['entries'])
    requested = needed.keys() - existing
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    owners = collections.defaultdict(list)
    enumeration = []
    for entry in os.scandir(load_sources()['client'] / 'ImagePacks2'):
        path = Path(entry.path)
        if not entry.is_file() or path.suffix.lower() != '.npk':
            continue
        enumeration.append(path.name)
        with path.open('rb') as source:
            for index, item in enumerate(read_index(source,path.stat().st_size,key)):
                name = item['path'].lower().replace('\\','/')
                if name in requested:
                    source.seek(item['offset'])
                    digest = hashlib.sha256(source.read(item['bytes'])).hexdigest()
                    owners[name].append((path,index,digest))
    from priest_weapon_resources import order_sources
    order_sources(load_sources()['client'], owners)
    groups = collections.defaultdict(dict)
    for name in sorted(requested):
        if owners[name]:
            path,index,digest = owners[name][-1]
            groups[path][name] = (index,digest)
    report = dict(schema_version=1, packages=[], source_enumeration=enumeration,
        missing_ani={k:sorted(v) for k,v in sorted(missing.items())},
        unresolved_images={k:sorted(needed[k]) for k in sorted(requested) if not owners[k]})
    for source, selected in sorted(groups.items()):
        raw = maintenance.read_bytes(source)
        packed, plan = maintenance.rebuild_selected(raw,key,selected)
        path = 'ImagePacks2/equipment_' + source.name.lower()
        write_exact(output / path,packed)
        report['packages'].append(dict(output=path,source_sha256=maintenance.digest(raw),
            sha256=maintenance.digest(packed),entries={v['after']['path'].lower():v['after']['sha256'] for v in plan['retained']}))
    write_exact(output / 'equipment-runtime.json',(json.dumps(report,indent=2)+'\n').encode())
    audit = dict(images=len(needed),existing=len(needed.keys() & existing),
        repacked=sum(len(p['entries']) for p in report['packages']),
        unresolved_images=report['unresolved_images'],missing_ani=report['missing_ani'],
        missing_ani_items={k:sorted(v) for k,v in sorted(owners_missing.items())})
    (ROOT / 'docs/pvf-script/evidence/equipment-assets.json').write_text(json.dumps(audit,ensure_ascii=False,indent=2)+'\n',encoding='utf8')
    print(json.dumps({k:v for k,v in audit.items() if k not in ('unresolved_images','missing_ani','missing_ani_items')}))


if __name__ == '__main__':
    build_equipment()
