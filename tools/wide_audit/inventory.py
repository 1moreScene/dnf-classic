"""独立读取 PVF 中的地图归属和所有登记迷宫，按完整房间行与离屏审计对照。"""
import argparse
from collections import Counter, defaultdict
import csv
import hashlib
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive


def field(text, name):
    """取标签正文，保留反引号内的类型和迷宫符号。"""
    found = re.search(re.escape('[' + name + ']') + r'\s+(`[^`]*`|[^\[]*)(?=\s*\[|$)', text)
    return found[1].strip() if found else ''


def ints(text):
    """仅接受脚本中的十进制整数字段。"""
    return tuple(map(int, text.split())) if re.fullmatch(r'[-\d\s]*', text) else ()


def pairs(values):
    """按 X、Y 或楼层、地图编号拆成两列。"""
    assert len(values) % 2 == 0
    return list(zip(values[::2], values[1::2]))


def write(path, header, rows):
    """保存可直接用表格程序打开的清单。"""
    with path.open('w', encoding='utf-8-sig', newline='') as stream:
        writer = csv.writer(stream)
        writer.writerow(header)
        writer.writerows(rows)


def expand(d, text, by_shape, quests, fallback, reserved, selected):
    """复核 MapCatalog::layout 和 room_audit::capture，按互相连通的方向位展开。"""
    tower = ints(field(text, 'death tower map indexes'))
    war = ints(field(text, 'warroom map index'))
    if tower or war:
        floors = pairs(tower[1:]) if tower else []
        if tower:
            assert tower[0] == len(floors)
        for i, (_, m) in enumerate(floors, 1):
            yield (d, '', (), (), str(i), 'tower', '', m)
        for m in war:
            yield (d, '', (), (), '1', 'war', '', m)
        return
    hell = field(text, 'hell dungeon') == '1'
    for index, block in enumerate(text.split('[maze info]')[1:]):
        w, h = ints(field(block, 'size'))
        symbols = ''.join(field(block, 'greed').strip('`').split())
        starts = pairs(ints(field(block, 'start map')))
        bosses = pairs(ints(field(block, 'boss map')))
        specs = {}
        for flag, values in re.findall(r'\[(boss )?map specification\]\s+([-\d\s]+)', block):
            x, y, *maps = ints(values)
            specs[(bool(flag), (x, y))] = maps
        seal = ints(field(block, 'seal door map index'))
        where = ints(field(block, 'seal door pos'))
        cells, pending = {}, [starts[0]]
        while pending:
            x, y = pos = pending.pop()
            if pos in cells:
                continue
            assert 0 <= x < w and 0 <= y < h
            cells[pos] = symbol = symbols[y*w+x]
            for mask, dx, dy, rev in ((1,1,0,4), (4,-1,0,1), (2,0,-1,8), (8,0,1,2)):
                if (ord(symbol) - 65) & mask:
                    assert (ord(symbols[(y+dy)*w+x+dx]) - 65) & rev
                    pending.append((x+dx, y+dy))
        for bi, boss in enumerate(bosses):
            replacement = None
            if len(bosses) > 1:
                replacement = bosses[bi+1 if bi + 1 < len(bosses) else bi-1]
            for pos, symbol in cells.items():
                prefix = (d, str(index), boss, pos, '')
                is_boss = boss == pos
                key = d, '[boss]' if is_boss else '[normal]', symbol
                override = specs.get((is_boss, pos))
                if override:
                    reserved[key].add(tuple(override))
                else:
                    fallback.add(key)
                found = override or by_shape[key]
                assert found, (prefix, key)
                for m in found:
                    selected[d, index, boss, pos, m] = '指定' if override else '图形'
                    yield (*prefix, 'normal', '', m)
                if pos == replacement and pos != boss:
                    for q, m in quests[d]:
                        yield (*prefix, 'quest', str(q), m)
                if hell and seal and seal[0] > 0 and pos == where and pos not in starts and pos != boss:
                    yield (*prefix, 'seal', '', seal[0])


def main(pvf, rooms, out):
    """核对目录、索引、DGN、任务、迷宫和截图清单，输出各层差集及证据。"""
    out.mkdir(exist_ok=True, parents=True)
    archive = Archive.open(pvf)

    def read(path):
        """按客户端正文编码读取文本，合并换行以兼容跨行标签值。"""
        return ' '.join(archive.read(path).decode('cp949', errors='replace').split())

    def index(folder, suffix=''):
        """登记表只按编号解析，不从文件名臆造地图编号。"""
        return {int(i): folder + '/' + p.lower().replace('\\', '/')
                for i, p in re.findall(r'(\d+)\s+`([^`]+)`', read(f'{folder}/{folder}{suffix}.lst'))}

    maps = index('map')
    dgn = index('dungeon')
    qst = index('quest')
    jp_maps = {p: m for m, p in index('map', '.jpn').items()} if 'map/map.jpn.lst' in archive.by_path else {}
    jp_dgn = {p: d for d, p in index('dungeon', '.jpn').items()} if 'dungeon/dungeon.jpn.lst' in archive.by_path else {}
    ids = {p: m for m, p in maps.items() if p.endswith('.map')}
    pvp = set(ints(field(read('etc/pvpmapbasicdata.etc'), 'pvp map order')))
    data, by_shape = {}, defaultdict(list)
    for path in sorted(p for p in archive.by_path if p.endswith('.map')):
        s = read(path)
        owners = ints(field(s, 'dungeon'))
        kind = field(s, 'type').strip('`')
        shapes = ''.join(field(s, 'greed').strip('`').split())
        data[path] = owners, kind, shapes, '[pathgate pos]' in s, '[tile]' in s
        if path in ids:
            for d in owners:
                for shape in set(shapes[::2]):
                    by_shape[d, kind, shape].append(ids[path])
    with rooms.open(encoding='utf-8-sig') as stream:
        records = list(csv.DictReader(stream))
    actual = Counter((int(r['副本']), r['迷宫'], tuple(json.loads(r['首领'] or '[]')),
                      tuple(json.loads(r['房间'] or '[]')), r['楼层序号'], r['类型'], r['任务'],
                      int(r['地图'])) for r in records)
    audited = {r[-1] for r in actual}
    quests = defaultdict(list)
    for q, path in qst.items():
        fields = ints(field(read(path), 'appear map'))
        if fields and fields != (-1,)*4:
            d, difficulty, m, chance = fields
            assert difficulty == -1 and 0 <= chance <= 100
            quests[d].append((q, m))
    fallback, reserved, selected = set(), defaultdict(set), {}
    scripts = {d: read(path) for d, path in dgn.items()}
    expected = Counter(row for d, script in scripts.items()
                       for row in expand(d, script, by_shape, quests, fallback, reserved, selected))
    expected_ids = {r[-1] for r in expected}
    write(out/'maze-evidence.csv', ['副本','迷宫','首领','位置','地图','选图','任务条件'],
          ((d, i, b, p, m, kind, field(scripts[d].split('[maze info]')[i+1], 'quest connection'))
           for (d, i, b, p, m), kind in selected.items()))
    write(out/'rooms-diff.csv', ['差异','副本','迷宫','首领','房间','楼层','类型','任务','地图'],
          ((label, *row) for label, diff in [('缺少', expected-actual), ('多出', actual-expected)]
           for row in diff.elements()))
    write(out/'dungeons.csv', ['编号','路径','迷宫数','任务迷宫数','任务替换','复算房间','实测房间'],
          ((d, path, scripts[d].count('[maze info]'), scripts[d].count('[quest connection]'),
            quests[d], sum(n for r,n in expected.items() if r[0]==d), sum(n for r,n in actual.items() if r[0]==d))
           for d,path in dgn.items()))
    write(out/'other-dgn.csv', ['未登记的 DGN 路径','迷宫数','日版索引编号'],
          ((p,read(p).count('[maze info]'),jp_dgn.get(p)) for p in sorted(archive.by_path)
           if p.endswith('.dgn') and p not in dgn.values()))
    rows, extra = [], []
    for path, (owners, kind, shapes, gates, tile) in data.items():
        m = ids.get(path)
        if m in audited:
            continue
        active = sorted(set(owners) & dgn.keys())
        if m in pvp:
            group, proof, hint = '决斗场', 'etc/pvpmapbasicdata.etc [pvp map order]', '决斗场单验'
        elif m is None:
            group = '无索引有在册归属' if active else '无索引且归属未登记' if owners else '无索引无数字归属'
            proof = '未列入 map/map.lst，不能按编号入场'
            hint = '可按路径单验，不能假定存在迷宫入口' if tile else '缺少 [tile]，需单验脚本'
        else:
            group = '有索引未选中'
            keys = [(d, kind, shape) for d in active for shape in shapes[::2]]
            if m in expected_ids:
                proof = '复算发现迷宫应选中，需补测'
            elif any(k in fallback for k in keys):
                raise AssertionError(f'图形匹配遗漏 {path}')
            elif kind not in ('[normal]', '[boss]'):
                proof = '类型不参与普通房或首领房匹配，未被指定'
            elif any(k in reserved for k in keys):
                proof = '同形同类可达格均被指定表覆盖'
            else:
                proof = '无对应类型与首列图形的可达格'
            hint = '按编号独立离屏，不修改正式迷宫'
        rows.append((group, m, path, ' '.join(map(str, owners)), ' '.join(map(str, active)), kind,
                     shapes, gates, tile, proof, hint, jp_maps.get(path)))
        if active and m not in pvp:
            extra.append((active[0], m if m is not None else '', path))
    header = ['类别','地图','路径','MAP归属','在册副本','类型','图形两列','门位','地砖','依据','建议','日版索引编号']
    write(out/'uncovered.csv', header, rows)
    write(out/'indexed.csv', header, (r for r in rows if r[0]=='有索引未选中'))
    (out/'supplement.tsv').write_text(''.join(f'{d}\t{m}\t{p}\n' for d,m,p in extra),encoding='utf8')
    stats = dict(pvf=hashlib.sha256(archive.data).hexdigest(), map_files=len(data),
                 map_ids=len(maps), nonfiles=sorted(set(maps)-set(ids.values())),
                 dgn_files=sum(p.endswith('.dgn') for p in archive.by_path), dgn_ids=len(dgn),
                 mazes=sum(s.count('[maze info]') for s in scripts.values()),
                 quest_mazes=sum(s.count('[quest connection]') for s in scripts.values()),
                 quest_ids=len(qst), replacements=sum(len(v) for v in quests.values()),
                 covered_maps=len(audited), actual=actual.total(), expected=expected.total(),
                 expected_kinds=Counter(r[5] for r in expected.elements()),
                 missing=(expected-actual).total(), unexpected=(actual-expected).total(),
                 uncovered=Counter(r[0] for r in rows), reasons=Counter(r[-3] for r in rows),
                 regional_index=Counter(r[0] for r in rows if r[-1] is not None))
    text = json.dumps(stats, ensure_ascii=False, indent=2)
    (out/'summary.json').write_text(text+'\n',encoding='utf8')
    print(text)


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('--pvf',type=Path,default=ROOT/'dnf-client/Script.pvf')
    cli.add_argument('--rooms',type=Path,default=ROOT/'artifacts/gate-verified/rooms.csv')
    cli.add_argument('--out',type=Path,default=ROOT/'artifacts/all-map-inventory')
    args = cli.parse_args()
    main(args.pvf,args.rooms,args.out)
