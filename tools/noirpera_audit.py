"""从诺伊佩拉 DGN、七个固定房间与封印房递归核查引用，保留原档缺项。"""
from collections import Counter, defaultdict
import argparse
import hashlib
import json
import re

from audit_death_actions import registry, placements
from pvf_paths import relative
from town_area_resources import Archive, ROOT, parse


def collect(pvf):
    """枚举所有声明可达的动作、召唤、物件和粒子，不把声明可达当作触发成功。"""
    catalogs = {k: registry(pvf, k) for k in ('dungeon', 'map', 'monster', 'passiveobject')}
    native = json.loads((ROOT / 'docs/pvf-script/evidence/noirpera-native-sources.json').read_text())
    if native['pvf_sha256'] != hashlib.sha256(pvf.data).hexdigest():
        raise ValueError('原生引用证据与本机 PVF 版本不符')
    supplemental = defaultdict(set)
    for row in native['creations'] + native['resources']:
        supplemental[row['owner']].add(row['file'])
    # 87256E 使用 46DCDD 所装入的全局 PTL 表 +1C，路径常量位于共享装载器。
    supplemental[catalogs['monster'][1050]].add('passiveobject/common/particle/shootingstarpath.ptl')
    dungeon = catalogs['dungeon'][1502]
    maps = sorted(i for i, p in catalogs['map'].items() if p.startswith('map/noirpera/') and p.endswith('.map'))
    rows = {i: Counter(placements(pvf.read(catalogs['map'][i]).decode('cp949'))) for i in maps}
    dgn = pvf.read(dungeon).decode('cp949')
    events = {tag: list(map(int, body.split())) for tag, body in re.findall(
        r'\[(event monster2?)\](.*?)\[/\1\]', dgn, re.S)}
    gates = list(map(int, re.search(r'\[pathgate object\]([\s\d]+)', dgn)[1].split()))
    variations = defaultdict(set)
    for i in gates:
        owner = catalogs['passiveobject'][i]
        text = pvf.read(owner).decode('cp949')
        names = re.findall(r'`([^`]+)`', re.search(r'\[string data\](.*?)\[/string data\]', text, re.S)[1])
        values = list(map(int, re.search(r'\[int data\](.*?)\[/int data\]', text, re.S)[1].split()))
        for name, variant in zip(names, values[1::2], strict=True):
            if name.lower().endswith('.ani') and variant != -1:
                variations[relative(owner, name)].add((0, variant))
    todo = [(None, dungeon)] + [(dungeon, catalogs['map'][i]) for i in maps]
    todo.extend((dungeon, catalogs['monster'][values[i]]) for values in events.values() for i in range(2, len(values), 5))
    todo.extend((dungeon, catalogs['passiveobject'][i]) for i in gates)
    for groups in rows.values():
        todo.extend((dungeon, catalogs[k][i]) for k, i in groups)
    hell = {}
    groups = {int(i): {'grade': grade, 'members': [list(map(int, values[j:j + 2]))
              for values in [body.split()] for j in range(0, len(values), 2)]}
              for i, grade, body in re.findall(r'\[group index\]\s*(\d+)\s*\[group\]\s*`([A-E])`(.*?)\[/group\]',
                                                pvf.read('etc/hellparty.etc').decode('cp949'), re.S)}
    for i in maps:
        for body in re.findall(r'`\[hellparty\]`(.*?)`\[/hellparty\]`', pvf.read(catalogs['map'][i]).decode('cp949'), re.S):
            values = list(map(int, body.split()))
            hell[i] = [{'group': n, 'weight': w, 'wave': wave, **groups[n]}
                       for n, w, wave in zip(values[::3], values[1::3], values[2::3], strict=True)]
            todo.extend((catalogs['map'][i], catalogs['monster'][member])
                        for row in hell[i] for member, apc in row['members'] if not apc)
    # 6C258C → 6C4FA0 的封印门守护者是原 EXE 创建，不能靠 OBJ 文件名扫描发现。
    native_monsters = [{'owner': catalogs['passiveobject'][30528], 'monster': 1006, 'address': '6C258C'}] if hell else []
    todo.extend((row['owner'], catalogs['monster'][row['monster']]) for row in native_monsters)
    scripts, images, missing, edges, rejected, patterns = {}, set(), set(), set(), {}, {}
    sounds = set()
    tags = defaultdict(Counter)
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
        todo.extend((path, child) for child in sorted(supplemental[path]))
        if path.endswith('.ani'):
            for item in parse(raw, image_table_only=True)['image_paths']:
                if item['text']:
                    name = 'sprite/' + item['text'].lower().replace('\\', '/').removeprefix('sprite/')
                    if '%' in name:
                        resolved = {name % v[:name.count('%')] for v in variations[path]}
                        if not resolved:
                            raise ValueError(f'{path}: 未声明图像变体 {name}')
                        patterns[name] = sorted(set(patterns.get(name, [])) | resolved)
                        images.update(resolved)
                    else:
                        images.add(name)
            try:
                clip = parse(raw)
                sounds.update(parameter['value']['value']['text'] for frame in clip['frames']
                              for parameter in frame['parameters'] if parameter['code'] == 16
                              and parameter['value']['value']['text'])
            except ValueError as error:
                rejected[path] = str(error)
            continue
        text = raw.decode('cp949', 'replace')
        sounds.update(s.strip() for s in re.findall(r'\[[^\]]*sound[^\]]*\]\s*`([^`]*)`', text, re.I) if s.strip())
        sounds.update(s.strip() for s in re.findall(r'\[hit wav\]\s*`([^`]*)`', text, re.I) if s.strip())
        suffix = path.rsplit('.', 1)[-1]
        tags[suffix].update(re.findall(r'(?m)^\[([^/][^\]]*)\]', text))
        for name in re.findall(r'`([^`]+\.(?:act|ai|ptl|ani|atk|til|equ))`', text, re.I):
            target = relative(path, name)
            root = name.lower().replace('\\', '/')
            if target not in pvf.by_path and root in pvf.by_path:
                target = root
            if name.lower().endswith('.equ'):
                target = 'equipment/' + root.removeprefix('equipment/')
            todo.append((path, target))
        for number in re.findall(r'`\[passive object index\]`\s*(\d+)', text):
            todo.append((path, catalogs['passiveobject'][int(number)]))
        for command, group in (('CREATE PASSIVEOBJECT', 'passiveobject'), ('SUMMON MONSTER', 'monster')):
            for body in re.findall(r'\[' + command + r'\](.*?)\[/' + command + r'\]', text, re.S | re.I):
                indices = re.search(r'\[INDEX\]\s*(?:\[RANDOM SELECT\]([\s\d]+)|([0-9]+))', body, re.I)
                if not indices:
                    raise ValueError(f'{path}: 未解析 {command} 编号')
                for n in (indices[1] or indices[2]).split():
                    todo.append((path, catalogs[group][int(n)]))
    return {
        'pvf': {'version': pvf.version, 'sha256': hashlib.sha256(pvf.data).hexdigest()},
        'dungeon': dungeon,
        'event_monsters': events, 'pathgate_objects': gates,
        'hellparty': hell,
        'native_monsters': native_monsters,
        'native_creations': [r for r in native['creations'] if r['owner'] in scripts],
        'native_resources': [r for r in native['resources'] if r['owner'] in scripts],
        'native_sound_tags': sorted({r['tag'] for r in native['sounds'] if r['owner'] in scripts}),
        'hellparty_apcs': {i: p for i, p in registry(pvf, 'aicharacter').items()
                          if any(i == member and apc for rows in hell.values() for row in rows for member, apc in row['members'])},
        'maps': {i: {'path': catalogs['map'][i], 'placements': [[k, n, count] for (k, n), count in sorted(rows[i].items())]} for i in maps},
        'monsters': {i: p for i, p in catalogs['monster'].items() if p in scripts},
        'objects': {i: p for i, p in catalogs['passiveobject'].items() if p in scripts},
        'scripts': dict(sorted(scripts.items())), 'images': sorted(images),
        'image_patterns': dict(sorted(patterns.items())),
        'sound_tags': sorted(sounds),
        'missing': sorted(missing), 'rejected_animations': dict(sorted(rejected.items())), 'edges': sorted(edges),
        'tags': {k: dict(sorted(v.items())) for k, v in sorted(tags.items())},
    }


def main():
    """生成可复查的引用闭包；正文保留在原 PVF，报告不复制素材。"""
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('--output', default='docs/pvf-script/evidence/noirpera-scripts.json')
    args = cli.parse_args()
    report = collect(Archive.open(ROOT / 'dnf-client/Script.pvf'))
    output = ROOT / args.output
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(report, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    print(json.dumps({'maps': len(report['maps']), 'monsters': list(report['monsters']),
                      'objects': list(report['objects']), 'files': dict(Counter(p.rsplit('.', 1)[-1] for p in report['scripts'])),
                      'missing': report['missing']}, ensure_ascii=False, indent=2))


if __name__ == '__main__':
    main()
