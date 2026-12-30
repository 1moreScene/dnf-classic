"""核对同版圣职者武器同路径 IMG，选择能够覆盖 LAY 和物件取帧的整套原包。"""
import collections
import functools
import json
import re
import sys
from pathlib import Path

from npk_img_probe import ROOT, filename_key, read_index
from version_manifest import load_sources, sha256
sys.path.insert(0, str(ROOT / 'tests'))
from reference_ani import parse
from reference_npk import parse_img, resolve
from reference_pvf import Archive
from test_pvf import decode

PREFIX = 'sprite/character/priest/equipment/weapon/'


def motions(archive):
    """从装备及装扮扩展武器的 EQU、LAY 取得所有引用帧和 6B400E/6B40DA 所需的末帧。"""
    @functools.cache
    def layers(directory, lay):
        """按真实层目录展开动作，缺省动作沿用既有装备资源缺口报告。"""
        text = decode(archive.read(lay))[1].lower()
        section = text.split('[etc motion]')[1].split('[/etc motion]')[0]
        driver = re.findall(r'`([^`]+)`', section)[12]
        refs = collections.defaultdict(set)
        terminal = None
        for template in set(re.findall(r'`([^`]+\.ani)`', text)):
            ani = template.replace('%s', directory).replace('\\', '/')
            if ani not in archive.by_path:
                continue
            clip = parse(archive.read(ani))
            for frame in clip['frames']:
                ix = frame['image_path_index']
                if ix < 0:
                    continue
                name = clip['image_paths'][ix]['text'].lower().replace('\\', '/')
                if not name:
                    continue
                if not name.startswith('sprite/'):
                    name = 'sprite/' + name
                refs[name].add(frame['image_frame'])
                if template == driver and frame is clip['frames'][-1]:
                    terminal = name, frame['image_frame']
        if not terminal:
            raise ValueError(f'缺少插地武器动作 {directory}')
        return refs, terminal

    refs = collections.defaultdict(set)
    groups = collections.defaultdict(set)
    for number, rel in re.findall(r'(\d+)\s+`([^`]+)`', decode(archive.read('equipment/equipment.lst'))[1]):
        path = 'equipment/' + rel.lower().replace('\\', '/')
        if not path.startswith('equipment/character/priest/'):
            continue
        text = re.sub(r'//[^\n]*|/\*.*?\*/', '', decode(archive.read(path))[1].lower(), flags=re.S)
        folder = path.rsplit('/', 1)[0]
        block = re.search(r'\[expand ani\](.*?)\[/expand ani\]', text, re.S)
        if block:
            text = block[1]
            folder = re.search(r'\[expand path\]\s+`([^`]+)`', text)[1].rstrip('/')
        if not folder.startswith('equipment/character/priest/weapon/'):
            continue
        variation = re.search(r'\[variation\]\s+(\d+)\s+(\d+)', text)
        for name, lay in re.findall(r'\[layer variation\]\s+-?\d+\s+`([^`]+)`\s+<include>\s+`([^`]+)`', text):
            values = tuple(map(int, variation.groups()))
            frames, (last, index) = layers(folder + '/' + name, lay)
            for image, used in frames.items():
                refs[image % values[:image.count('%')]].update(used)
            groups[int(number)].add((last % values[:last.count('%')], index))
    return refs, groups


@functools.cache
def candidates(client):
    """以动作引用完整和每件装备至少一个末帧非空为边界，不假定原文件系统枚举顺序。"""
    refs, groups = motions(Archive.open(client / 'Script.pvf'))
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    origins = collections.defaultdict(list)
    for file in (client / 'ImagePacks2').glob('sprite_character_priest_equipment_weapon*.NPK'):
        with file.open('rb') as source:
            index = read_index(source, file.stat().st_size, key)
            visible = set()
            paths = set()
            for entry in index:
                name = entry['path'].lower().replace('\\', '/')
                if name not in refs:
                    continue
                paths.add(name)
                source.seek(entry['offset'])
                image = parse_img(source.read(entry['bytes']))
                for n in refs[name]:
                    if not resolve(image, n)[1]['empty']:
                        visible.add((name, n))
            if paths:
                origins[frozenset(paths)].append((file, visible))
    chosen, records = {}, []
    for paths, choices in origins.items():
        items = {n: g for n, g in groups.items() if any(k in paths for k, _ in g)}
        if any(k not in paths for g in items.values() for k, _ in g):
            raise ValueError('武器层跨越不同原包')
        all_visible = set().union(*(v for _, v in choices))
        passing = []
        for file, visible in sorted(choices):
            blank = sorted(n for n, g in items.items() if not visible.intersection(g))
            complete = visible == all_visible and not blank
            records.append(dict(source=file.name, sha256=sha256(file), images=len(paths),
                                equipment=len(items), blank=len(blank), selected=complete,
                                missing_visible_frames=len(all_visible - visible)))
            if complete:
                passing.append(file)
        if len(passing) != 1:
            raise ValueError(f'候选包缺少唯一完整来源 {passing}')
        chosen.update(dict.fromkeys(paths, passing[0]))
    if chosen.keys() != refs.keys():
        raise ValueError(f'动作图像缺少来源 {refs.keys() - chosen.keys()}')
    return chosen, dict(equipment=len(groups), images=len(refs), maximum=max(map(max, refs.values())),
                        candidates=sorted(records, key=lambda x: x['source']))


def order_sources(client, owners):
    """向既有打包器提供唯一可用的武器层来源，其他 IMG 保持枚举结果。"""
    names = [k for k, rows in owners.items() if k.startswith(PREFIX) and len(rows) > 1]
    if not names:
        return
    selected, _ = candidates(client)
    for name in names:
        rows = owners[name]
        rows.sort(key=lambda row: row[0] == selected[name])
        if rows[-1][0] != selected[name]:
            raise ValueError(f'武器来源与目录不符 {name}')


def repack(client, output):
    """原包不写入。用相同 IMG 清单重打项目增量，锁内确认索引及旧包未被并行改写。"""
    import fcntl
    import tempfile
    from avatar_resources import maintenance
    from ui_resources import write_exact

    chosen, _ = candidates(client)
    key = filename_key(ROOT / 'raw-exe/DNF.exe')
    changes = []
    (ROOT / 'artifacts').mkdir(exist_ok=True)
    for manifest, prefix in [('equipment-runtime', 'equipment_'), ('avatar-equipment-runtime', 'avatar_resolved_')]:
        path = output / (manifest + '.json')
        current = json.loads(path.read_bytes())
        for row in current['packages']:
            names = set(row['entries'])
            if not names.intersection(chosen):
                continue
            source, = {chosen[name] for name in names}
            dest = 'ImagePacks2/' + prefix + source.name.lower()
            raw = maintenance.read_bytes(source)
            packed, plan = maintenance.rebuild(raw, key, include=names)
            entries = {e['after']['path'].lower(): e['after']['sha256'] for e in plan['retained']}
            new = dict(output=dest, source_sha256=maintenance.digest(raw), sha256=maintenance.digest(packed),
                       entries=entries)
            if row == new:
                if sha256(output / dest) != new['sha256']:
                    raise ValueError(f'现有包摘要不符 {dest}')
                continue
            old = output / row['output']
            if not old.name.startswith(prefix) or old == output / dest or sha256(old) != row['sha256']:
                raise ValueError(f'不覆盖未核实的包 {old}')
            changes.append((path, row, new, packed))
    if not changes:
        return
    backup = Path(tempfile.mkdtemp(dir=ROOT / 'artifacts', prefix='priest-weapon-'))
    with (ROOT / 'artifacts/priest-parallel.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        docs = {path: json.loads(path.read_bytes()) for path, *_ in changes}
        for path, old, new, _ in changes:
            if sha256(output / old['output']) != old['sha256']:
                raise ValueError(f'旧包已变化 {old["output"]}')
            rows = docs[path]['packages']
            rows[rows.index(old)] = new
        for _, _, new, packed in changes:
            write_exact(output / new['output'], packed)
        for path, doc in docs.items():
            (backup / path.name).write_bytes(path.read_bytes())
            with tempfile.NamedTemporaryFile(dir=output, delete=False) as temp:
                temp.write((json.dumps(doc, indent=2) + '\n').encode())
            Path(temp.name).chmod(path.stat().st_mode & 0o777)
            Path(temp.name).replace(path)
        for _, old, _, _ in changes:
            file = output / old['output']
            file.rename(backup / file.name)
    print(f'已重打 {len(changes)} 个增量包，原项目包备份目录 {backup}', file=sys.stderr)


if __name__ == '__main__':
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--build', action='store_true')
    options = parser.parse_args()
    client = load_sources()['client']
    _, result = candidates(client)
    if options.build:
        repack(client, ROOT / 'dnf-client')
    print(json.dumps(result, ensure_ascii=False, indent=2))
