"""枚举本地 PVF 的全部地图，并行运行隔离的 Rust 探针。"""
import collections
import hashlib
import json
import os
import posixpath
import re
import subprocess
import sys
from pathlib import Path
from build import ROOT, WORK

sys.path[:0] = [str(ROOT / 'tests'), str(ROOT / 'tools')]
from reference_pvf import Archive
from verify_client_resources import DUNGEON_IMAGES
from version_manifest import load_sources

BIN = WORK / 'target/release'
PVF = ROOT / 'dnf-client/Script.pvf'


def inventory():
    """用正式目录导出器反查迷宫和任务归属，同时保留未登记的地图。"""
    archive = Archive.open(PVF)
    index = {posixpath.normpath('map/' + p.lower().replace('\\', '/')): int(i)
             for i, p in re.findall(r'(\d+)\s+\x60([^\x60]+)\x60', archive.read('map/map.lst').decode('cp949'))
             if p.lower().endswith('.map')}
    normal, quests, starts = [json.loads(subprocess.check_output(
        [BIN / 'examples/dungeon_catalog.exe', PVF, *args]))
        for args in [[], ['--all-quests'], ['--entries']]]
    owners = collections.defaultdict(set)
    for d, data in quests['dungeons'].items():
        for layout in data['layouts']:
            for room in layout['rooms']:
                for i in room['maps']:
                    owners[i].add(int(d))
            for rule in layout['quest_rooms']:
                owners[rule['map']].add(int(d))
    assert owners.keys() == set(quests['maps'])
    for d, ids in starts['dungeons'].items():
        for i in ids:
            owners[i].add(int(d))
    assert set(index.values()) >= owners.keys()
    assert set(index) <= archive.by_path.keys()
    items = {}
    for num, path in enumerate(sorted(p for p in archive.by_path if p.endswith('.map'))):
        i = index.get(path)
        scope = ('常规' if i in normal['maps'] else '任务增量' if i in quests['maps']
                 else '其他入口起点' if i in starts['maps'] else '其余登记' if i is not None else '未登记')
        data = archive.read(path).decode('cp949', 'replace').lower().replace('\\', '/')
        blocks = {}
        for key in ['tile', 'extended tile', 'background animation', 'animation']:
            entries = ''.join(re.findall(r'\['+key+r'\](.*?)\[/'+key+r'\]', data, re.S))
            blocks[key] = [posixpath.normpath(posixpath.join(posixpath.dirname(path), name))
                           for name in re.findall(r'\x60([^\x60]+\.(?:ani|til))\x60', entries)]
        items[path] = dict(uid=f'{num:04}', id=i, scope=scope, dungeons=sorted(owners[i]),
                           tiles=blocks['tile'], extended=blocks['extended tile'], bg=blocks['background animation'],
                           ani=sorted(set(blocks['animation'])))
    return items


def run(out, jobs, source=False):
    """每张地图必须有一条结果，失败原因和原始像素统计一并保留。"""
    out.mkdir(parents=True, exist_ok=False)
    (out / 'img').mkdir()
    items = inventory()
    print(collections.Counter(v['scope'] for v in items.values()), flush=True)
    (out / 'inventory.json').write_text(json.dumps(items, ensure_ascii=False), encoding='utf8')
    (out / 'pvf.sha256').write_text(hashlib.file_digest(PVF.open('rb'), 'sha256').hexdigest())
    packs = out / 'packs.txt'
    packs.write_text('\n'.join((*DUNGEON_IMAGES, 'dungeon-entry', 'dungeon-cityhall', 'dungeon-bloodhell',
                                    'dungeon-finale', 'dungeon-minimap', 'dungeon-pvp', 'dungeon-pvp-objects', 'town-agit')), encoding='utf8')
    extra = [load_sources()["client"] / "ImagePacks2"] if source else []
    workers = []
    for n in range(jobs):
        batch = out / f'{n}.txt'
        batch.write_text(''.join(f"{items[p]['uid']}\t{p}\n" for p in list(items)[n::jobs]), encoding='utf8')
        with (out / f'{n}.jsonl').open('wb') as log:
            workers.append(subprocess.Popen([BIN / 'wide_audit.exe', PVF.parent, packs, batch, out / 'img', *extra],
                           stdout=log, env=dict(os.environ, DNF_DISABLE_DRAW_CACHE='1')))
    assert all(code == 0 for code in [proc.wait() for proc in workers])
    results = [json.loads(line) for log in out.glob('*.jsonl') for line in log.read_text(encoding='utf8').splitlines()]
    assert len(items) == len(results) and items.keys() == dict(results).keys()
    print('总数、读图失败、视角时刻数', len(items), sum('error' in r for p, r in results),
          sum(len(r.get('frames', [])) for p, r in results))


if __name__ == '__main__':
    run(Path(sys.argv[1]).resolve(), int(sys.argv[2]), "--source" in sys.argv)
