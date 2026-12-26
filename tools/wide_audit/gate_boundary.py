"""从 PVF 重建四向门框和角色可走区，复算 Rust 回程记录并找出闭门越线点。

用法 python tools/wide_audit/gate_boundary.py --pvf Script.pvf --rooms 导出目录 --out 输出目录
依赖 NumPy、cryptography 和仓库的 tests/reference_pvf.py。
--rooms 接受 rooms.csv 或导出目录。目录中需有 pvf.sha256 和 rooms.csv、gates.csv
两张表，也可只提供 pvf.sha256 和 Rust 直接生成的初始碰撞 JSONL 分片。
候选 PVF 可沿用旧表的房间组合及门对象，仅用于迷宫拓扑和门编号未变的修订。
此时差异按基线比较记录，不能视为已用新客户端交叉验证。

坐标均为世界坐标。越线量为脚底中心沿出口方向相对门锚的有符号距离。
门宽取 PathGate::area 与通过方向正交的半开跨度。以脚底中心是否越线计，
不要求整个角色越线。门层动画的可见边缘、快捷栏和屏幕裁剪不参与碰撞。
无物件只保留地面和门框，表示几何上限，不承诺物件在实战中均可移除。
"""
import argparse
import csv
import hashlib
import json
import posixpath
import re
import sys
from bisect import bisect_right
from collections import defaultdict
from functools import cache
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'tests'))
from reference_pvf import Archive

DIRECTIONS = ('Left', 'Right', 'Up', 'Down')
LABELS = '左右上下'
CELL_X, CELL_Y, COLUMNS, EXT_ROWS = 16, 12, 14, 10


def section(text, tag):
    """同名标签可以分段出现，合并成一次读取的内容。"""
    return ' '.join(re.findall(r'\[' + tag + r'\](.*?)\[/' + tag + r'\]', text, re.S))


def numbers(text):
    """读取纯数字段中的有符号整数。"""
    return list(map(int, re.findall(r'-?\d+', text)))


def names(text):
    """读取反引号包围的路径，空路径也占一个参数槽。"""
    return re.findall(r'\x60([^\x60]*)\x60', text)


def relative(source, name):
    """在 PVF 的父目录中解析脚本引用。"""
    return posixpath.normpath(posixpath.join(posixpath.dirname(source), name.replace('\\', '/')))


def breakable_ids():
    """复用客户端加载特殊物件时查询的 Rust 工厂清单，声明格式改变时显式报错。"""
    source = (ROOT / 'crates/game/src/passive_object/breakable.rs').read_text(encoding='utf8')
    body = source.split('pub fn breakable(', 1)[1].split('Some(match index {', 1)[1]
    body, _ = body.split('_ => return None', 1)
    result = set()
    for arm in body.strip().rstrip(',').split(','):
        patterns, _ = arm.split('=>')
        for pattern in patterns.split('|'):
            ends = list(map(int, pattern.strip().split('..=')))
            result.update(range(ends[0], ends[-1] + 1))
    return result


class Scripts:
    """只缓存小型 OBJ 和 TIL。房间按脚本和当次迷宫选择的门、墙重建。"""

    def __init__(self, file):
        """建立与本轮归档绑定的脚本索引。"""
        self.archive = Archive.open(file)
        self.sha = hashlib.sha256(self.archive.data).hexdigest()
        self.breakable = breakable_ids()
        paths = self.read('passiveobject/passiveobject.lst')
        self.objects = {int(n): 'passiveobject/' + p.replace('\\', '/')
                        for n, p in re.findall(r'(?m)^(\d+)\s+\x60([^\x60]+)\x60', paths)}

    def read(self, path):
        """按本地 PVF 编码读取，路径和标签只比较小写形式。"""
        return self.archive.read(path).decode('cp949').lower()

    @cache
    def tile(self, path):
        """保留格子原值，门框合并完成后才判断通行。"""
        chunks = self.read(path).split('[pass type]')[1:]
        values = [v for chunk in chunks for v in numbers(chunk.split('[')[0])]
        if not values or len(values) % COLUMNS:
            raise ValueError(f'无效 TIL 通行表 {path}')
        return np.array(values, dtype=np.int32).reshape(-1, COLUMNS)

    @cache
    def attachments(self, index):
        """pathgate_object 的 TIL 参数为格子偏移，开关状态仅筛选 ANI。"""
        path = self.objects[index]
        text = self.read(path)
        offsets = numbers(section(text, 'int data'))
        files = names(section(text, 'string data'))
        if len(offsets) != 2 * len(files):
            raise ValueError(f'门附件与偏移不匹配 {path}')
        return [(self.tile(relative(path, file)), *offsets[j*2:j*2+2])
                for j, file in enumerate(files) if file.endswith('.til')]

    @cache
    def obstacle(self, index, special):
        """按默认场景、地面队伍 0 读取被动物件阻挡。特殊物件另查工厂或耐久。"""
        if special and index not in self.objects:
            return None
        text = self.read(self.objects[index])
        if special and index not in self.breakable and not re.search(r'\[hp max\]\s*[1-9]', text):
            return None
        if re.search(r'\[for (school|tournament)\]\s*[1-9]', text):
            return None
        size = re.search(r'\[width\]\s*(-?\d+)\s*(-?\d+)', text)
        rule = re.search(r'\[pass type\]\s*\x60([^\x60]*)\x60', text)
        if not size or not rule:
            return None
        kind = rule.group(1)
        if kind in ('[pass only red team]', '[pass only blue team]'):
            if re.search(r'\[team\]\s*0\b', text):
                return None
        elif kind not in ('[do not pass]', '[pass only float type]'):
            return None
        width, depth = map(int, size.groups())
        return (width, depth) if width and depth else None

    def geometry(self, room, verify):
        """按当前 MAP 重读锚点，使用导出组合的四向 OBJ，不依赖其旧坐标。"""
        path = room['路径']
        text = self.read(path)

        def tiles(tag):
            """加载普通砖或整排扩展砖。"""
            return [self.tile(relative(path, name)) for name in names(section(text, tag))]

        normal, extra = tiles('tile'), tiles('extended tile')
        count = len(normal)
        if not count:
            raise ValueError(f'{path} 没有普通地砖')
        bands = [layer(normal, len(normal[0]))]
        bands.extend(layer(extra[i:i+count], EXT_ROWS)
                     for i in range(0, len(extra)-count+1, count))
        surface = np.vstack(bands)
        raw = text.split('[pathgate pos]')[1].split()[:8]
        anchors = list(zip(map(int, raw[::2]), map(int, raw[1::2])))
        for gate in json.loads(room['通道']):
            direction = gate['direction']
            point = anchors[DIRECTIONS.index(direction)]
            if verify and list(point) != gate['position']:
                raise ValueError(f"{room['组合']} {direction} 脚本位置与导出不一致")
            for tile, ox, oy in self.attachments(gate['object']):
                apply_gate(surface, direction, point, tile, ox, oy)
        obstacles = []
        for index, x, y, special in placements(text):
            size = self.obstacle(index, special)
            if size:
                w, h = size
                left, top = x - w // 2, y - h // 2
                obstacles.append((left, top, left+w, top+h))
        virtual = numbers(section(text, 'virtual movable area'))
        return surface, obstacles, np.array(virtual).reshape(-1, 4).tolist(), anchors


def placements(text):
    """与普通 MAP 行及 SpecialPassiveObject::read 对齐，跳过箱中内容和封印记录。"""
    normal = numbers(section(text, 'passive object'))
    for index, x, y, _ in np.array(normal).reshape(-1, 4).tolist():
        yield index, x, y, False
    fields = section(text, 'special passive object').split()
    i = 0
    while i < len(fields):
        index, x, y, _, count = map(int, fields[i:i+5])
        i += 5
        for _ in range(count):
            kind = fields[i].strip(chr(96))
            if kind == '[hellparty]':
                i = fields.index('\x60[/hellparty]\x60', i+1) + 1
            elif kind in ('[monster]', '[item]', '[trap]', '[quest]'):
                i += 6
            else:
                raise ValueError(f'未知的特殊物件条目 {kind}')
        yield index, x, y, True


def layer(tiles, height):
    """按第一块普通砖的行数或扩展砖十行取值，缺失格子按通行类型 2 处理。"""
    return np.hstack([np.pad(t[:height], ((0, max(0, height-len(t))), (0, 0)), constant_values=2)
                      for t in tiles])


def apply_gate(surface, direction, point, tile, ox, oy):
    """按 CNRDMap::apply_pathgate 原位取最大值，左右门的外列延伸到地图端点。"""
    height, width = surface.shape
    left = int(point[0] / CELL_X) - ox
    top = int(point[1] / CELL_Y) - oy
    first, last = max(0, top), min(height, top + len(tile))
    if last <= first:
        return
    for i in range(COLUMNS):
        x = left + i
        if not 0 <= x < width:
            continue
        start = 0 if i == 0 and direction == 'Left' else x
        end = width if i == COLUMNS-1 and direction == 'Right' else x+1
        target = surface[first:last, start:end]
        np.maximum(target, tile[first-top:last-top, i, None], out=target)


class Grid:
    """以足迹跨格、物件或虚拟区边界为断点。每个区间内任意整数点判定相同。"""

    def __init__(self, surface, obstacles, virtual, footprint):
        """构建含物件与无物件两份位图，边界遵循 4905E0 和 4F8700。"""
        rows, cols = surface.shape
        width, height = cols*CELL_X, rows*CELL_Y
        a, b = footprint[0]//2, footprint[1]//2
        c, d = footprint[0]-a, footprint[1]-b
        xs, ys = {0, width}, {0, height}
        for l, t, r, v in obstacles:
            xs.update([l-c, r+a+1])
            ys.update([t-d, v+b+1])
        if virtual:
            for l, t, w, h in virtual:
                xs.update([l, l+w])
                ys.update([t, t+h])
        else:
            for i in range(CELL_X, width, CELL_X):
                xs.update([i-c, i+a])
            for j in range(CELL_Y, height, CELL_Y):
                ys.update([j-d, j+b])
        self.xs = sorted(i for i in xs if 0 <= i <= width)
        self.ys = sorted(j for j in ys if 0 <= j <= height)
        x = np.array(self.xs[:-1])
        y = np.array(self.ys[:-1])[:, None]
        if virtual:
            ok = np.zeros((len(y), len(x)), dtype=bool)
            for l, t, w, h in virtual:
                ok |= (x >= l) & (x < l+w) & (y >= t) & (y < t+h)
        else:
            # 地图只限制角色中心。足迹扫描包含最右和最下的格子，地图以外的部分裁掉。
            blocked = np.isin(surface, (1, 2, 4)).cumsum(0).cumsum(1)
            sums = np.pad(blocked, ((1, 0), (1, 0)))
            l, r = ((x-a)//CELL_X).clip(0, cols), ((x+c)//CELL_X+1).clip(0, cols)
            t, v = ((y-b)//CELL_Y).clip(0, rows), ((y+d)//CELL_Y+1).clip(0, rows)
            ok = (sums[v, r] + sums[t, l] - sums[t, r] - sums[v, l]) == 0
        self.terrain = ok
        self.occupied = ok.copy()
        for l, t, r, v in obstacles:
            i = max(0, bisect_right(self.xs, l-c)-1)
            j = max(0, bisect_right(self.ys, t-d)-1)
            self.occupied[j:bisect_right(self.ys, v+b), i:bisect_right(self.xs, r+a)] = False

    def contains(self, mask, x, y):
        """按半开区间读取脚底中心坐标。"""
        if not (0 <= x < self.xs[-1] and 0 <= y < self.ys[-1]):
            return False
        return bool(mask[bisect_right(self.ys, y)-1, bisect_right(self.xs, x)-1])

    def reachable(self, mask, point):
        """从指定脚底坐标按四邻域扩展，不允许借障碍物的对角穿过。"""
        if not point or not self.contains(mask, *point):
            return np.zeros_like(mask)
        height, width = mask.shape
        padded = np.pad(mask, 1).ravel().tolist()
        step = width + 2
        x, y = point
        start = bisect_right(self.ys, y)*step + bisect_right(self.xs, x)
        result = np.zeros(len(padded), dtype=bool)
        pending = [start]
        while pending:
            i = pending.pop()
            if padded[i]:
                padded[i] = False
                result[i] = True
                pending.extend((i-1, i+1, i-step, i+step))
        return result.reshape(height+2, width+2)[1:-1, 1:-1]

    def spawn(self, seed, rect, foot):
        """复算 spawn_seeded 和 character_spawn_position 的逐三像素轮廓校正。"""
        pos = []
        for i, size in enumerate(foot):
            count = rect[i+2] - size + 1
            offset = 0
            if count > 0:
                # game/src/random.rs 的 SeededRandom 每次抽取拼接三个字段。
                value = 0
                for bits in (0x7ff, 0x3ff, 0x3ff):
                    seed = (seed * 0x41c64e6d + 0x3039) & 0xffffffff
                    value = (value << 10) ^ ((seed >> 16) & bits)
                offset = value % count
            pos.append(rect[i] + size//2 + offset)
        x, y = pos
        if self.contains(self.occupied, x, y):
            return pos
        for radius in range(3, 201, 3):
            for step in range(0, radius+1, 3):
                for u, v in ((radius, step), (step, radius)):
                    for dx, dy in ((u, v), (u, -v), (-u, v), (-u, -v)):
                        if self.contains(self.occupied, x+dx, y+dy):
                            return [x+dx, y+dy]
        return None

    def measure(self, mask, direction, point):
        """区分门轴直穿、横向偏移跨线和绕到外侧。距离按脚底中心计算。"""
        x, y = point
        l, t, w, h = area(direction, point)
        dx = (np.minimum(self.xs[1:], l+w) - np.maximum(self.xs[:-1], l)).clip(0)
        dy = (np.minimum(self.ys[1:], t+h) - np.maximum(self.ys[:-1], t)).clip(0)
        pixels = int(dy @ mask @ dx)
        side = direction in '左右'
        if side:
            origin, center = x, y
            edges, rows, span = self.xs, self.ys, dy
            lo, hi = t, t+h
        else:
            origin, center = y, x
            edges, rows, span = self.ys, self.xs, dx
            lo, hi = l, l+w
            mask = mask.T
        sign = -1 if direction in '左上' else 1
        columns = np.flatnonzero(mask[span > 0].any(0))
        distance, witness = None, None
        if columns.size:
            j = int(columns[-1] if sign > 0 else columns[0])
            coord = edges[j+1]-1 if sign > 0 else edges[j]
            distance = sign*(coord-origin)
            candidates = (min(max(center, lo, rows[i]), hi-1, rows[i+1]-1)
                          for i in np.flatnonzero((span > 0) & mask[:, j]))
            across = min(candidates, key=lambda n: abs(n-center))
            witness = [coord, across] if side else [across, coord]
        # 相邻三个整数点均可达才算沿同一直线跨过锚线。仅在一侧可达归入绕行。
        first = bisect_right(edges, origin-1)-1
        last = bisect_right(edges, origin+1)-1
        crossing, straight = 0, False
        if 0 <= first <= last < mask.shape[1]:
            through = mask[:, first:last+1].all(1)
            crossing = int(span @ through)
            i = bisect_right(rows, center)-1
            straight = bool(0 <= i < len(through) and through[i])
        # 左上边界包含，右下边界不包含。站在右门锚线恰好已在触发区外。
        beyond = False
        if witness is not None:
            beyond = not inside([l, t, w, h], witness) and distance >= 0
        return dict(门区可达像素=pixels, 整门宽最大越锚=distance, 最深点=witness,
                    可越锚横截像素=crossing, 中心线可直穿=straight,
                    可到触发区外侧=beyond)


def area(direction, point):
    """491601 为左右与上下通道分别创建不同尺寸的触发区。"""
    x, y = point
    if direction == '左':
        return [x, y-53, 120, 106]
    if direction == '右':
        return [x-120, y-53, 120, 106]
    return [x-70, y-20, 140, 40]


def inside(rect, point):
    """PathGate::contains 使用左闭右开的触发区。"""
    l, t, w, h = rect
    x, y = point
    return l <= x < l+w and t <= y < t+h


def collision_rows(root):
    """直接读取 room_audit 的初始碰撞分片，复用同一组合的唯一渲染记录。"""
    rooms, gates = {}, defaultdict(list)
    seen = set()
    for src in sorted(root.glob('[0-9]*.jsonl')):
        for line in src.read_bytes().splitlines():
            item = json.loads(line)
            key = item['key']
            seen.add(key)
            if 'error' in item:
                raise ValueError(f"{key} 建图失败 {item['error']}")
            if 'render' not in item:
                continue
            if key in rooms:
                raise ValueError(f'{key} 重复渲染')
            rooms[key] = dict(组合=key, 路径=item['path'], 通道=json.dumps(item.get('gates', [])))
            for i, door in enumerate(item['render']['doors']):
                gate = door['gate']
                if gate['destination'] is None:
                    continue
                if not door['standing']:
                    raise ValueError(f'{key} 缺少碰撞记录，请指定初始分片')
                direction = LABELS[DIRECTIONS.index(gate['direction'])]
                gates[key].append(dict(副本=item['d'], 地图=item['map'], 组合=key, 序号=i,
                                       方向=direction, 对象=gate['object'],
                                       世界锚点=json.dumps(gate['position']),
                                       世界触发区XYWH=json.dumps(door['area']),
                                       足迹与返回落点=json.dumps(door['standing'])))
    if seen != rooms.keys():
        raise ValueError('部分房间缺少碰撞分片')
    return rooms, gates


def read_rows(path):
    """按组合和通道序号匹配 Rust 导出的房间及非墙出口。"""
    root = path if path.is_dir() else path.parent
    if (root / 'rooms.csv').exists():
        with (root / 'rooms.csv').open(encoding='utf-8-sig') as stream:
            rooms = {r['组合']: r for r in csv.DictReader(stream)}
        with (root / 'gates.csv').open(encoding='utf-8-sig') as stream:
            gates = defaultdict(list)
            for row in csv.DictReader(stream):
                gates[row['组合']].append(row)
    else:
        rooms, gates = collision_rows(root)
    for key, room in rooms.items():
        actual = sorted(gates.get(key, []), key=lambda r: int(r['序号']))
        expected = [(i, gate) for i, gate in enumerate(json.loads(room['通道']))
                    if gate['destination'] is not None]
        if len(actual) != len(expected):
            raise ValueError(f'{key} 门数量不符')
        for row, (i, gate) in zip(actual, expected):
            direction = LABELS[DIRECTIONS.index(gate['direction'])]
            if (int(row['序号']), row['方向'], int(row['对象'])) != (i, direction, gate['object']):
                raise ValueError(f'{key} 第 {i} 个门的对象或方向不符')
        if actual:
            yield room, actual
    if gates.keys() - rooms.keys():
        raise ValueError('存在没有房间记录的门')


def audit(scripts, path, verify):
    """重建第一扇门首个角色的连通区，逐一比较中心和所有返回点。"""
    for room, entries in read_rows(path):
        surface, obstacles, virtual, anchors = scripts.geometry(room, verify)
        groups = {}
        for row in entries:
            direction = row['方向']
            anchor = anchors[LABELS.index(direction)]
            rect = area(direction, anchor)
            l, t, w, h = rect
            center = [l+w//2, t+h//2]
            for sample in json.loads(row['足迹与返回落点']):
                foot = tuple(sample['footprint'])
                positions = sample['returns']
                number = int(row['地图'])
                if foot not in groups:
                    grid = Grid(surface, obstacles, virtual, foot)
                    start = grid.spawn(number*positions[0]['uid'], rect, foot)
                    groups[foot] = (grid, grid.reachable(grid.occupied, start),
                                    grid.reachable(grid.terrain, start))
                grid, initial, cleared = groups[foot]
                tiles = grid.contains(grid.terrain, *center)
                standing = grid.contains(grid.occupied, *center)
                connected = grid.contains(initial, *center)
                diff = []
                if list(anchor) != json.loads(row['世界锚点']) or rect != json.loads(row['世界触发区XYWH']):
                    diff.append('坐标')
                for label, field, value in (('地砖与门框', 'tiles', tiles),
                                            ('物件', 'center', standing),
                                            ('中心连通', 'connected', connected)):
                    if value != sample[field]:
                        diff.append(label)
                results = []
                lost, gained, outside, disconnected = [], [], [], []
                for old in positions:
                    uid = old['uid']
                    p = grid.spawn(number*uid, rect, foot)
                    reachable = bool(p and grid.contains(initial, *p))
                    hit = bool(p and inside(rect, p))
                    if (p, hit, reachable) != (old['point'], old['inside'], old['connected']):
                        diff.append(f'回程{uid}')
                    if old['inside'] and old['connected'] and not (hit and reachable):
                        lost.append(uid)
                    if old['inside'] and not hit:
                        outside.append(uid)
                    if old['connected'] and not reachable:
                        disconnected.append(uid)
                    if hit and reachable and not (old['inside'] and old['connected']):
                        gained.append(uid)
                    results.append(dict(uid=uid, point=p, inside=hit, connected=reachable))
                after = grid.measure(cleared, direction, anchor)
                before = grid.measure(initial, direction, anchor)
                yield dict(副本=row['副本'], 地图=number, 组合=row['组合'], 序号=row['序号'],
                           方向=direction, 对象=row['对象'], 足迹=list(foot), 锚点=list(anchor),
                           触发区=rect, 地砖与门框中心可站立=tiles, 计入物件中心可站立=standing,
                           **{'无物件'+k: v for k, v in after.items()},
                           **{'初始'+k: v for k, v in before.items()},
                           找不到落点数=sum(p['point'] is None for p in results),
                           新增区外返回=outside, 新增不连通返回=disconnected,
                           失去区内连通返回=lost, 新增区内连通返回=gained, 导出差异=' '.join(diff),
                           返回点=json.dumps(results, separators=(',', ':')))


def summary(rows):
    """分开报告无物件上限、初始状态、与旧记录的差异。"""
    counts = dict(门记录=len(rows), 返回采样=sum(len(json.loads(r['返回点'])) for r in rows),
                  与导出有差异=sum(bool(r['导出差异']) for r in rows),
                  找不到落点=sum(r['找不到落点数'] for r in rows),
                  新增区外返回=sum(len(r['新增区外返回']) for r in rows),
                  新增不连通返回=sum(len(r['新增不连通返回']) for r in rows),
                  失去区内连通返回=sum(len(r['失去区内连通返回']) for r in rows),
                  新增区内连通返回=sum(len(r['新增区内连通返回']) for r in rows))
    for label in ('无物件', '初始'):
        counts[label] = dict(
            整门宽越锚=sum((r[label+'整门宽最大越锚'] or 0) > 0 for r in rows),
            中心线可直穿=sum(r[label+'中心线可直穿'] for r in rows),
            任一横截可直穿=sum(r[label+'可越锚横截像素'] > 0 for r in rows),
            可到触发区外侧=sum(r[label+'可到触发区外侧'] for r in rows),
            门区不可达=sum(r[label+'门区可达像素'] == 0 for r in rows))
    return counts


def main():
    """同一 PVF 时核对 Rust 结果，候选归档额外报告选点退化。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--pvf', required=True, type=Path)
    parser.add_argument('--rooms', required=True, type=Path)
    parser.add_argument('--out', required=True, type=Path)
    parser.add_argument('--require-boundary', action='store_true',
                        help='门宽内任一点越过锚线或进入触发区外侧时返回失败')
    args = parser.parse_args()
    if not args.rooms.is_dir() and not (args.rooms.is_file() and args.rooms.name == 'rooms.csv'):
        parser.error('--rooms 需要传入导出目录或其中的 rooms.csv')
    root = args.rooms if args.rooms.is_dir() else args.rooms.parent
    source_sha = (root / 'pvf.sha256').read_text().strip().lower()
    scripts = Scripts(args.pvf)
    same = scripts.sha == source_sha
    rows = list(audit(scripts, root, same))
    if not rows:
        raise ValueError('未找到有效出口')
    counts = summary(rows)
    result = dict(PVF=scripts.sha, 导出PVF=source_sha, 同版互证=same, 全部=counts,
                  分方向={d: summary([r for r in rows if r['方向'] == d]) for d in LABELS})
    args.out.mkdir(parents=True, exist_ok=True)
    with (args.out / 'gate_boundary.csv').open('w', newline='', encoding='utf-8-sig') as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0].keys())
        writer.writeheader()
        writer.writerows(rows)
    (args.out / 'gate_boundary.json').write_text(
        json.dumps(result, ensure_ascii=False, indent=2), encoding='utf8')
    print('同版互证' if same else '候选对比，沿用原房间组合和 OBJ 编号')
    print(json.dumps(counts, ensure_ascii=False))
    crossed = any(counts[label][key] for label in ('初始', '无物件')
                  for key in ('整门宽越锚', '可到触发区外侧'))
    return int(bool((same and counts['与导出有差异']) or counts['找不到落点']
                    or counts['无物件']['门区不可达'] or (args.require_boundary and crossed)))


if __name__ == '__main__':
    raise SystemExit(main())
