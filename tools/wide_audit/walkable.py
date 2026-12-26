"""逐房比较两版 MAP 出口在 TIL 上的地面连通性。仅检查离散格子，不含角色足迹、虚拟区域或障碍物。"""
import argparse
import csv
import hashlib
import json
import re
import sys
from collections import Counter
from functools import lru_cache
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / 'tests'))
from reference_pvf import Archive

DIRECTIONS = ('Left', 'Right', 'Up', 'Down')
CELL_X, CELL_Y, COLUMNS, EXT_ROWS = 16, 12, 14, 10


def area(direction, x, y):
    """依 crates/game/src/dungeon/entry.rs 的 491601 和 92AD50 计算半开触发区。"""
    if direction == 'Left':
        return x, y - 53, x + 120, y + 53
    if direction == 'Right':
        return x - 120, y - 53, x, y + 53
    return x - 70, y - 20, x + 70, y + 20


def grid(path, source, read_tile):
    """按 CNRDMap::pass_type 展开普通图块和整排扩展图块，缺少的行视为阻挡。"""
    def group(tag):
        """同名标签中的 TIL 路径相对于当前 MAP。"""
        paths = []
        for section in re.findall(rf"\[{tag}\](.*?)\[/{tag}\]", source, re.S):
            paths.extend(re.findall(r"\x60([^\x60]+)\x60", section))
        return [read_tile(path.rsplit('/', 1)[0] + '/' + p) for p in paths]

    ordinary, extra = group('tile'), group('extended tile')
    count = len(ordinary)
    blocked = bytes(COLUMNS)
    if not count:
        raise ValueError(f'{path} 没有普通地砖')
    result = []
    bands = [(ordinary, len(ordinary[0]))]
    bands.extend((extra[i:i + count], EXT_ROWS) for i in range(0, len(extra) - count + 1, count))
    for tiles, height in bands:
        for y in range(height):
            result.append(b''.join(tile[y] if y < len(tile) else blocked for tile in tiles))
    return result


def components(rows):
    """按四邻接标出地面分区，禁止穿越两个阻挡格之间的对角线。"""
    w = len(rows[0]) + 2
    cells = [0] * w
    for row in rows:
        cells.extend((0, *row, 0))
    cells.extend([0] * w)
    label = 1
    for i, value in enumerate(cells):
        if value != 1:
            continue
        label += 1
        cells[i] = label
        stack = [i]
        while stack:
            j = stack.pop()
            for p in (j - 1, j + 1, j - w, j + w):
                if cells[p] == 1:
                    cells[p] = label
                    stack.append(p)
    return [cells[i + 1:i + w - 1] for i in range(w, len(cells) - w, w)]


def inspect_map(archive, path, read_tile):
    """直接读取该版 MAP 的四个门位，统计与触发区有交集的格和中心落点。"""
    source = archive.read(path).decode('cp949')
    points = list(map(int, source.split('[pathgate pos]')[1].split()[:8]))
    rows = components(grid(path, source, read_tile))
    w, h = len(rows[0]), len(rows)
    gates = {}
    for k, direction in enumerate(DIRECTIONS):
        x, y = points[2*k:2*k+2]
        l, t, r, b = area(direction, x, y)
        groups = Counter(rows[j][i] for j in range(max(0, t//CELL_Y), min(h, (b-1)//CELL_Y+1))
                         for i in range(max(0, l//CELL_X), min(w, (r-1)//CELL_X+1)))
        groups.pop(0, None)
        cx, cy = (l+r)//2//CELL_X, (t+b)//2//CELL_Y
        center = 0 <= cx < w and 0 <= cy < h and rows[cy][cx] != 0
        gates[direction] = dict(anchor=[x, y], cells=sum(groups.values()), center=center,
                                zones=sorted(groups))
    return gates


def scan(file, rooms):
    """只从 CSV 取房间组合和有效方向，独立打开归档并解析该档登记的 MAP 位置。"""
    archive = Archive.open(file)
    paths = {int(n): 'map/' + path for n, path in re.findall(
        r"(?m)^(\d+)\s+\x60([^\x60]+)\x60", archive.read('map/map.lst').decode('cp949'))}

    @lru_cache(None)
    def read_tile(path):
        """原 4905E0 在队伍 0、地面高度 0 时，类型 1、2、4 不能通过。"""
        text = archive.read(path).decode('cp949')
        values = bytes(int(n) not in (1, 2, 4) for chunk in text.split('[pass type]')[1:]
                       for n in re.findall(r'-?\d+', chunk.split('[')[0]))
        if not values or len(values) % COLUMNS:
            raise ValueError(path)
        return [values[i:i+COLUMNS] for i in range(0, len(values), COLUMNS)]

    cache = {}
    results = {}
    for key, (m, directions) in rooms.items():
        if m not in cache:
            cache[m] = inspect_map(archive, paths[m].replace('\\', '/'), read_tile)
        gates = {d: cache[m][d] for d in directions}
        results[key] = dict(gates=gates, connected=bool(set.intersection(
            *(set(g['zones']) for g in gates.values()))))
    return hashlib.sha256(archive.data).hexdigest(), results


def main():
    """按地图和门型去重，分别报告历史问题及新增的门区失效、连通性退化。"""
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ('original', 'current', 'rooms'):
        parser.add_argument(arg, type=Path)
    parser.add_argument('output', nargs='?', type=Path)
    args = parser.parse_args()
    rooms = {}
    with args.rooms.open(encoding='utf-8-sig') as stream:
        for row in csv.DictReader(stream):
            dirs = tuple(g['direction'] for g in json.loads(row['通道']) if g['destination'] is not None)
            if dirs:
                key = row['组合']
                entry = (int(row['地图']), dirs)
                if rooms.setdefault(key, entry) != entry:
                    raise ValueError(key)
    if not rooms:
        raise ValueError('没有有效出口记录')
    original, before = scan(args.original, rooms)
    current, after = scan(args.current, rooms)
    report = dict(original=original, current=current, rooms=len(rooms),
                  gates=sum(len(dirs) for _, dirs in rooms.values()), records=[])
    for key, (m, dirs) in rooms.items():
        a, b = before[key], after[key]
        lost = [d for d in dirs if a['gates'][d]['cells'] and not b['gates'][d]['cells']]
        blocked = [d for d in dirs if a['gates'][d]['center'] and not b['gates'][d]['center']]
        report['records'].append(dict(key=key, map=m, before=a, after=b, lost=lost,
                                      center_blocked=blocked, disconnected=a['connected'] and not b['connected']))
    if args.output:
        if args.output.resolve() in {p.resolve() for p in (args.original, args.current, args.rooms)}:
            raise ValueError('不能覆盖输入文件')
        args.output.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding='utf8')
    print(__doc__)
    print('有效组合', report['rooms'], '出口', report['gates'])
    for version, data in [('修订前', before), ('修订后', after)]:
        print(version, '门区无落点', sum(not g['cells'] for r in data.values() for g in r['gates'].values()),
              '门区中心被阻挡', sum(not g['center'] for r in data.values() for g in r['gates'].values()),
              '无共同通行区', sum(not r['connected'] for r in data.values()))
    for label, title in [('lost', '新增无落点地图'), ('center_blocked', '新增中心阻挡地图'),
                         ('disconnected', '新增不连通地图')]:
        print(title, sorted({r['map'] for r in report['records'] if r[label]}))
    return int(any(not r['connected'] or any(not g['center'] or not g['cells']
                                          for g in r['gates'].values()) for r in after.values()))


if __name__ == '__main__':
    raise SystemExit(main())
