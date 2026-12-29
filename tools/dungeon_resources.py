"""从 Citris-60 收集普通地下城 MAP、TIL、OBJ、PTL、场景动画及声音。"""
import argparse
import json
import os
import tempfile
import subprocess
from collections import defaultdict

from audio_resources import build as audio, npk
from character_resources import build
from npk_img_probe import read_index
from town_area_resources import dependencies
from ui_resources import ROOT, EXE_HASH, write_exact
from version_manifest import load_sources


def collect_maps(client, root, images, scripts, group='maps', refresh_manifest=False, *, package_name=None,
                 non_img_references=(), manifest_name=None):
    """按实际引用合并跨来源 IMG，避免将只含通道或单个场景图集的整个原包带入目录。"""
    key = npk.filename_key(ROOT / 'raw-exe/DNF.exe')
    unresolved = set(non_img_references)
    if any(name.endswith('.img') for name in unresolved):
        raise ValueError('IMG references must be packaged')
    candidates = defaultdict(list)
    groups = defaultdict(list)
    for pack in sorted(p for p in (client / 'ImagePacks2').iterdir() if p.suffix.lower() == '.npk'):
        with pack.open('rb') as fp:
            for entry in read_index(fp, pack.stat().st_size, key):
                path = npk.normalize(entry['path'])
                if path in unresolved:
                    raise ValueError(f'non-IMG animation reference exists in {pack}: {path}')
                if path not in images:
                    continue
                fp.seek(entry['offset'])
                digest = npk.digest(fp.read(entry['bytes']))
                if not candidates[path]:
                    groups[pack].append(path)
                elif candidates[path][0]['sha256'] != digest:
                    raise ValueError(f'ambiguous IMG: {path}')
                candidates[path].append(dict(source='ImagePacks2/' + pack.name, sha256=digest))
    if images - candidates.keys():
        raise ValueError(f'missing images: {images - candidates.keys()}')
    if len(groups) == 1:
        source, names = next(iter(groups.items()))
        packed, plan = npk.rebuild(npk.read_bytes(source), key, include=names)
        entries = [dict(item["after"], source=source.name) for item in plan["retained"]]
    else:
        packed, entries = npk.combine_selected(groups.items(), key)
    # 入口增量按正文摘要命名，重新抽取时不覆盖旧包，也不依赖本机已有的包版本。
    digest = npk.digest(packed)
    target = 'ImagePacks2/' + (package_name or f'dungeon_{group}').format(sha256=digest) + '.npk'
    report = dict(schema_version=1, exe_sha256=EXE_HASH, files=[], scripts=scripts,
                  image_candidates=candidates, packages=[dict(output=target, sha256=digest,
                                                               entries=entries)])
    # 完整核对本版来源目录后只登记没有正文的非 IMG 引用，不能掩盖正常图集漏包。
    if unresolved:
        report['missing_ani_images'] = sorted(unresolved)
    write_exact(root / target, packed)
    manifest = root / (manifest_name or f'dungeon-{group}-resources.json')
    raw = (json.dumps(report, indent=2, sort_keys=True) + '\n').encode()
    if refresh_manifest and manifest.exists() and manifest.read_bytes() != raw:
        # 新包已写入或与现有包逐字节一致，再原子刷新派生清单。
        with tempfile.NamedTemporaryFile(dir=root, prefix=manifest.name+'.', delete=False) as tmp:
            tmp.write(raw)
        os.replace(tmp.name, manifest)
    else:
        write_exact(manifest, raw)


def collect_minimaps(client, root, catalog):
    """只收集可进入的普通地下城通过 [minimap image] 指定的图集。"""
    images = {npk.normalize('sprite/' + row['minimap_image'])
              for row in catalog['dungeons'].values() if row['minimap_image']}
    return build(client, root, images, 'dungeon-minimap-resources.json', prefix='dungeon_minimap')


def resource_catalog(pvf):
    """固定名基础包保留 116、203 和指定任务房间。异界随入口增量包完整收集。"""
    return json.loads(subprocess.check_output(
        ['cargo', 'run', '--locked', '--offline', '-q', '-p', 'dnf-game', '--example', 'dungeon_catalog',
         '--', pvf, '--base-pack', '116', '203'], cwd=ROOT))


def main():
    """保留已有洛兰包，按正式建房规则从各地图收集增量，素材正文只读核对。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--refresh-manifests', action='store_true', help='仅刷新派生清单，不覆盖不同的素材正文')
    refresh = parser.parse_args().refresh_manifests
    client = load_sources()['client']
    root = ROOT / 'dnf-client'
    images, scripts, sounds = dependencies(root / 'Script.pvf', dungeon=1)
    for group in ('town', 'town-area', 'town-object', 'town-player', 'game-ui', 'ui'):
        images.difference_update(json.loads((root / (group + '-resources.json')).read_text('utf8')).get('image_candidates', {}))
    report = build(client, root, images, 'dungeon-resources.json', scripts, prefix='dungeon', refresh_manifest=refresh)
    sound = audio(client, root, False, sounds, refresh_manifest=refresh)
    print(dict(packages=len(report['packages']), images=len(images), scripts=len(scripts), tags=sound['tags']))
    pvf = root / 'Script.pvf'
    catalog = resource_catalog(pvf)
    collect_minimaps(client, root, catalog)
    images, scripts, sounds = dependencies(pvf, catalog=catalog)
    for group in ('town', 'town-area', 'town-object', 'town-player', 'game-ui', 'ui', 'dungeon'):
        images.difference_update(json.loads((root / (group + '-resources.json')).read_bytes())['image_candidates'])
    # 附加动画补齐后的派生包使用新路径，旧清单引用的 NPK 保持可读。
    collect_maps(client, root, images, scripts, refresh_manifest=refresh, package_name='dungeon_maps_v3')
    # 逐房间检查中发现的额外门、场景和地砖，独立打包以保留原有清单。
    edges = set((ROOT / 'tools/wide_audit/room_images.txt').read_text(encoding='utf8').splitlines())
    collect_maps(client, root, edges, [], 'room-edges', refresh_manifest=refresh)
    from monster_resources import build_monsters
    build_monsters(catalog, refresh)
    sound = audio(client, root, False, dungeon_maps=sounds, refresh_manifest=refresh)
    from dungeon_entry_resources import collect as collect_entries
    collect_entries()
    print(dict(dungeons=len(catalog['dungeons']), maps=len(catalog['maps']), images=len(images),
               scripts=len(scripts), tags=len(sound['tags'])))


if __name__ == '__main__':
    main()
