"""比较原始与实装 PVF 中的城镇通路、可移动区域和返回落点。不写入任何归档。"""
import argparse
import json
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / 'tests'))
from reference_pvf import Archive

WIDE_WIDTH = (480 * 20 + 8) // 9


def regions(archive):
    """从 town.lst 和各城镇的 [area] 读取实际区域，禁止编号重复或重定向。"""
    result = {}
    index = archive.read('town/town.lst').decode('cp949')
    for town, file in re.findall(r'(?m)^(\d+)\s+\x60([^\x60]+)\x60', index):
        script = archive.read('town/' + file).decode('cp949')
        for area, path in re.findall(r'\[area\]\s+(\d+)\s+\x60([^\x60]+)\x60', script):
            key = int(town), int(area)
            if key in result:
                raise ValueError(f'重复区域 {key}')
            result[key] = 'map/' + path.lower().replace('\\', '/')
    if not result:
        raise ValueError('城镇列表为空')
    return result


def records(text, tag, size):
    """展开成对标签内的整数记录，拒绝截断。"""
    for block in re.findall(rf'\[{tag}\](.*?)\[/{tag}\]', text, re.S):
        values = list(map(int, block.split()))
        if len(values) % size:
            raise ValueError(f'[{tag}] 缺少参数')
        for i in range(0, len(values), size):
            yield tuple(values[i:i+size])


def ground(archive, path, text):
    """按 CNRDMap 的 TIL 边界裁剪 92AD50 半开矩形。每行用一个整数按位保存可走像素。"""
    def tiles(tag):
        """相对地图目录读取所有图块路径。"""
        return [path.rsplit('/', 1)[0] + '/' + tile
                for block in re.findall(rf'\[{tag}\](.*?)\[/{tag}\]', text, re.S)
                for tile in re.findall(r'\x60([^\x60]+)\x60', block)]

    ordinary, extra = tiles('tile'), tiles('extended tile')
    first = archive.read(ordinary[0]).decode('cp949')
    values = [n for part in first.split('[pass type]')[1:] for n in part.split('[')[0].split()]
    if not values or len(values) % 14 or len(extra) % len(ordinary):
        raise ValueError(f'{path} 图块记录不完整')
    width = len(ordinary) * 14 * 16
    height = (len(values) // 14 + 10 * (len(extra) // len(ordinary))) * 12
    walk = [0] * height
    for x, y, w, h in records(text, 'virtual movable area', 4):
        left, right = max(0, x), min(width, x+w)
        if left >= right or w <= 0 or h <= 0 or y >= height or y+h <= 0:
            raise ValueError(f'{path} 无效通行区域 {(x, y, w, h)}')
        bits = (1 << right) - (1 << left)
        for row in range(max(0, y), min(height, y+h)):
            walk[row] |= bits
    if not any(walk):
        raise ValueError(f'{path} 缺少可用的虚拟通行区域')
    return width, walk


def connected(walk):
    """从首个可走像素按四邻域扩展，验证增补区域没有被隔离的地面。"""
    first = next(i for i, bits in enumerate(walk) if bits)
    seen = [0] * len(walk)
    seen[first] = walk[first] & -walk[first]
    stack = [first]
    while stack:
        y = stack.pop()
        bits = seen[y]
        while True:
            more = (bits | (bits << 1) | (bits >> 1)) & walk[y]
            if more == bits:
                break
            bits = more
        seen[y] = bits
        for j in (y-1, y+1):
            if 0 <= j < len(walk) and bits & walk[j] & ~seen[j]:
                seen[j] |= bits & walk[j]
                stack.append(j)
    return seen == walk


def gates(path, text, walk, revised):
    """逐像素比对各门有效范围。同一目的地按 4902D0 只使用第一段的整数中心返回。"""
    groups, count = {}, 0
    for x, y, w, h, town, area in records(text, 'town movable area', 6):
        key = town, area
        if x < 0 or w <= 0 or h <= 0:
            raise ValueError(f'{path} 无效入口 {key}')
        if key not in groups:
            groups[key] = set()
            cx, cy = x+w//2, y+h//2
            if revised and not (0 <= cy < len(walk) and walk[cy] & (1 << cx)):
                raise ValueError(f'{path} 反向落点 {key} 不可达 {(cx, cy)}')
        cells = {(i, j) for j in range(max(y, 0), min(len(walk), y+h))
                 for i in range(x, x+w) if walk[j] & (1 << i)}
        if not cells:
            raise ValueError(f'{path} 门 {count} 没有可触发位置')
        groups[key].update(cells)
        count += 1
    for x, y, w, h, *_ in records(text, 'guild agit entrance info', 6):
        cx, cy = x+w//2, y+h//2
        if revised and not (0 <= cy < len(walk) and walk[cy] & (1 << cx)):
            raise ValueError(f'{path} 公会基地返回点不在地面上')
    return groups, count


def verify(source, installed):
    """读取两份归档本身，核对 50 个区域的实际变更范围，再复查修订场景。"""
    old, new = Archive.open(source), Archive.open(installed)
    original = regions(old)
    if original != regions(new):
        raise ValueError('城镇区域编号或路径变化')
    patch = json.loads(Path(__file__).with_name('town_changes.json').read_bytes())
    changed = {p for p in original.values() if old.read(p) != new.read(p)}
    expected = {p for p in patch if p.endswith('.map')}
    if expected != changed:
        raise ValueError(f'城镇地图变更范围不匹配 {expected ^ changed}')
    for path in patch:
        if path.endswith('.til'):
            a, b = old.read(path), new.read(path)
            if a == b or a[a.index(b'[pass type]'):] != b[b.index(b'[pass type]'):]:
                raise ValueError(f'{path} 未更新或改变了通行表')

    total, destinations = 0, 0
    for path in sorted(changed):
        before, after = (arc.read(path).decode('cp949') for arc in (old, new))
        w0, walk0 = ground(old, path, before)
        w1, walk1 = ground(new, path, after)
        if w1 < WIDE_WIDTH or w1 <= w0 or len(walk1) != len(walk0) or not connected(walk1):
            raise ValueError(f'{path} 宽度不足、高度变化或行走区域断开')
        previous, n0 = gates(path, before, walk0, False)
        actual, n1 = gates(path, after, walk1, True)
        if n0 != n1 or previous.keys() != actual.keys():
            raise ValueError(f'{path} 门数量或目标变化')
        for key, cells in previous.items():
            dx = min(actual[key])[0] - min(cells)[0]
            # 右侧的门随最后一列平移，左门和下门保持全部原坐标。
            expected_dx = w1-w0 if min(cells)[0] >= w0-14*16 else 0
            if dx != expected_dx or {(x+dx, y) for x, y in cells} != actual[key]:
                raise ValueError(f'{path} 门 {key} 的触发像素变化')
        total += n1
        destinations += len(actual)
    return dict(areas=len(original), revised=len(changed), gates=total, routes=destinations)


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('source', type=Path, help='原始 Script.pvf')
    cli.add_argument('installed', type=Path, help='实装 Script.pvf')
    args = cli.parse_args()
    print(json.dumps(verify(args.source, args.installed)))
