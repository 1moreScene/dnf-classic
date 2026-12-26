"""用实装 NPK 的 MainHUD 估算满快捷栏下门的遮挡，输出每种宽度一行。

用法：python tools/wide_audit/hud_clearance.py 新审核目录 --baseline 基线目录 -o 对比.csv
两目录均取 room_report.py 的 gates.csv。省略 --baseline 时只报告本次画面。
触发区按屏内部分计算，屏外像素单列。门层像素仅有总数和外接框，报告可见下限与上限。
开关差异只测 1067 一秒时的开关截图，另两种宽度按门中心平移估计。
差异不包括两种状态共用的装饰，若框内其他门同时变化，也可能混入其像素。
"""
import argparse
import csv
import hashlib
import json
import sys
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from functools import lru_cache
from pathlib import Path

import numpy as np
from PIL import Image, ImageChops

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'tests'))
from reference_npk import decode_pixels, parse_img

WIDTHS = (844, 854, 1067)
HEIGHT = 480


def mainhud():
    """只读客户端资源清单指定的 IMG 段，校验后按 UI 代码中的原点合成满栏遮挡掩码。"""
    client = ROOT / 'dnf-client'
    manifest = json.loads((client / 'game-ui-resources.json').read_bytes())
    (pack, entry), = [(p, e) for p in manifest['packages'] for e in p['entries']
                      if e['path'].lower() == 'sprite/interface/mainhud.img']
    with (client / pack['output']).open('rb') as stream:
        stream.seek(entry['offset'])
        raw = stream.read(entry['bytes'])
    if hashlib.sha256(raw).hexdigest() != entry['sha256']:
        raise ValueError('MainHUD 与资源清单不符')
    img = parse_img(raw)
    mask = np.zeros((HEIGHT, 640), dtype=bool)

    def sprite(index, x, y):
        """MainHUD 的背景用 ARGB8888，血蓝球用 ARGB4444，以半透明为遮挡分界。"""
        f = img['frames'][index]
        data = decode_pixels(raw, img, index)[1]
        h, w = f['height'], f['width']
        if f['color'] == 16:
            alpha = np.frombuffer(data, np.uint8).reshape(h, w, 4)[:, :, 3]
        elif f['color'] == 15:
            alpha = (np.frombuffer(data, '<u2').reshape(h, w) >> 12) * 17
        else:
            raise ValueError(f'未识别的 MainHUD 帧格式 {index}')
        x += f['trim_x']
        y += f['trim_y']
        mask[y:y+h, x:x+w] |= alpha >= 128

    def control(index, x, y):
        """按按钮自身画布填充底图镂空，避免将可点击控件判成透明地面。"""
        f = img['frames'][index]
        mask[y:y+f['canvas_height'], x:x+f['canvas_width']] = True

    # game_ui/hud.rs 的背景、血蓝球、疲劳、经验与等级切换控件。
    sprite(0, 0, 392)
    sprite(1, 12, 407)
    sprite(2, 572, 407)
    control(3, 280, 441)
    control(4, 72, 474)
    control(30, 60, 468)
    # game_ui/navigation.rs::buttons 和 quickslot.rs::build_skill_slots。
    for i in range(5):
        control(5 + i * 3, 280 + i * 17, 449)
    for start, y in ((84, 441), (378, 441), (378, 405)):
        for i in range(6):
            x = start + i * 30
            mask[y:y+28, x:x+28] = True
    return {w: np.pad(mask, ((0, 0), ((w-640)//2, w-640-(w-640)//2))) for w in WIDTHS}


def down_gates(root):
    """保留组合和门序号，防止同一张地图的不同迷宫、门物件互相覆盖。"""
    rows = {}
    with (root / 'gates.csv').open(encoding='utf-8-sig', newline='') as stream:
        for r in csv.DictReader(stream):
            if r['方向'] != '下':
                continue
            key = r['组合'], int(r['序号'])
            if key in rows:
                raise ValueError(f'下门记录重复 {key}')
            rows[key] = r
    return rows


@lru_cache(None)
def delayed_checks(folder):
    """一秒后门动画范围可能改变，从对应的截图目录读取同一帧的移除门层测量。"""
    checks = {}
    for file in sorted(folder.glob('[0-9]*.jsonl')):
        for line in file.read_bytes().splitlines():
            row = json.loads(line)
            for view in row.get('render', {}).get('views', []):
                if view['width'] == 1067:
                    for check in view['checks']:
                        checks[view['file'], check['index']] = check
    return checks


def changes(path, check):
    """用同机位开门和关门截图对照，不将开关画面相同的门框当作开门提示。"""
    closed = path.with_name(path.stem + '_c.png')
    if not path.is_file() or not closed.is_file():
        return '缺少开关截图', None
    if not check or not check['pixels']:
        return '缺少一秒门层范围', None
    l, t, r, b = check['bounds']
    box = l, t, r + 1, b + 1
    with Image.open(path) as a, Image.open(closed) as c:
        if a.size != c.size or a.size != (1067, HEIGHT):
            raise ValueError(f'开关截图尺寸不符 {path}')
        delta = ImageChops.difference(a.crop(box).convert('RGB'), c.crop(box).convert('RGB'))
    yy, xx = np.where(np.asarray(delta).any(axis=2))
    return '', (xx + l - check['center'][0], yy + t - check['center'][1])


def measure(r, width, mask, delta):
    """分列触发区、开门装饰可见像素范围，以及一秒开关动作可辨像素。"""
    x, y = json.loads(r[f'中心{width}'])
    _, _, w, h = json.loads(r['世界触发区XYWH'])
    left, top = x - w // 2, y - h // 2
    zone = mask[max(0, top):max(0, top+h), max(0, left):max(0, left+w)]
    blocked = int(zone.sum())
    if not zone.size:
        state = '屏外'
    elif blocked == zone.size:
        state = '全盖'
    else:
        state = '部分' if blocked else '无遮挡'
    center = int(mask[y, x]) if 0 <= x < width and 0 <= y < HEIGHT else '屏外'
    n = int(r[f'差异像素{width}'])
    low = high = 0
    if n:
        l, t, b, d = json.loads(r[f'可见范围{width}'])
        box = mask[t:d+1, l:b+1]
        covered = int(box.sum())
        low, high = max(0, n-covered), min(n, box.size-covered)
    row = dict(中心X=x, 中心Y=y, 中心遮挡=center, 触发区=state, 触发区屏外=w*h-zone.size,
               触发区遮挡=blocked, 触发区可见=zone.size-blocked, 门层像素=n,
               门层可见下限=low, 门层可见上限=high, 开关测量='实图' if width == 1067 else '投影估计',
               开关状态=delta[0], 开关屏内='', 开关可见='')
    if delta[1] is not None:
        dx, dy = delta[1]
        xx, yy = x+dx, y+dy
        inside = (0 <= xx) & (xx < width) & (0 <= yy) & (yy < HEIGHT)
        visible = int((~mask[yy[inside], xx[inside]]).sum())
        row.update(开关屏内=int(inside.sum()), 开关可见=visible,
                   开关状态='无差异' if not dx.size else '屏外' if not inside.any()
                   else '全盖' if not visible else '部分' if visible < inside.sum() else '无遮挡')
    return row


def audit(root, masks):
    """先索引一秒测量，再并行读各对 PNG，三个宽度共用一次解码。"""
    gates = down_gates(root)
    tasks = []
    for key, r in gates.items():
        if not r.get('截图1067一秒'):
            continue
        path = (root / r['截图1067一秒']).resolve()
        check = delayed_checks(path.parent.parent).get((path.stem, key[1]))
        if check and check['center'] != json.loads(r['中心1067']):
            raise ValueError(f'开关截图中心不符 {path}')
        tasks.append((key, path, check))
    with ThreadPoolExecutor(max_workers=6) as pool:
        results = {key: pool.submit(changes, path, check) for key, path, check in tasks}
        rows = {}
        for key, r in gates.items():
            delta = results[key].result() if key in results else ('缺少一秒截图', None)
            for width in WIDTHS:
                rows[key, width] = measure(r, width, masks[width], delta)
    return gates, rows


def report(root, baseline, output, require_clear=False):
    """对照同一组合的触发区和开关差异，保留新增、移除及未解决的部分遮挡。"""
    masks = mainhud()
    gates, rows = audit(root, masks)
    if not gates:
        raise ValueError('本次审核没有下门')
    old, before = ({}, {}) if not baseline else audit(baseline, masks)
    summary = {width: Counter() for width in WIDTHS}
    data = []
    for key in dict.fromkeys([*gates, *old]):
        r = gates.get(key) or old[key]
        for width in WIDTHS:
            item = {k: r[k] for k in ('副本', '地图', '组合', '序号', '对象')}
            now, prev = rows.get((key, width)), before.get((key, width))
            status = '' if not baseline else '仅基线' if not now else '新增' if not prev else '已对照'
            item.update(宽度=width, 对照=status, 截图=r[f'截图{width}'])
            item.update(now or dict.fromkeys(prev, ''))
            if baseline:
                for k in ('中心遮挡', '触发区', '触发区可见', '开关状态', '开关可见'):
                    item['基线'+k] = prev[k] if prev else ''
                item['原全盖现状'] = now['触发区'] if now and prev and prev['触发区'] == '全盖' else ''
            data.append(item)
            if now:
                totals = summary[width]
                totals['中心遮挡'] += now['中心遮挡'] == 1
                totals['触发区'+now['触发区']] += 1
                totals['开关'+now['开关状态']] += 1
                if item.get('原全盖现状'):
                    totals['原全盖→'+item['原全盖现状']] += 1
    output.parent.mkdir(parents=True, exist_ok=True)
    with output.open('w', encoding='utf-8-sig', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=data[0].keys())
        writer.writeheader()
        writer.writerows(data)
    print(f'{len(gates)} 个下门组合，{len(data)} 行，输出至 {output}')
    for width, counts in summary.items():
        print(width, dict(counts))
    if require_clear:
        # 屏外部分和快捷栏覆盖是两种情况，另列前者，不允许门中心在屏外。
        problems = [(key, width) for (key, width), result in rows.items()
                    if result['中心遮挡'] != 0 or result['触发区'] != '无遮挡'
                    or result['开关状态'] != '无遮挡']
        if problems or old.keys() - gates.keys():
            raise ValueError(f'不可见或被挡的下门 {problems[:10]}，缺失 {len(old.keys() - gates.keys())} 个')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument('root', type=Path, help='含 gates.csv 的本次审核目录')
    parser.add_argument('--baseline', type=Path, help='可选的旧审核目录')
    parser.add_argument('-o', '--output', type=Path, help='默认写入本次审核目录下的 hud_clearance.csv')
    parser.add_argument('--require-clear', action='store_true', help='中心、屏内触发区、开关变化被盖或下门缺失时失败')
    args = parser.parse_args()
    destination = args.output or args.root / 'hud_clearance.csv'
    if destination.suffix.lower() != '.csv' or destination.name.lower() == 'gates.csv':
        parser.error('请指定独立的输出 CSV，不可覆盖 gates.csv')
    report(args.root, args.baseline, destination, args.require_clear)
