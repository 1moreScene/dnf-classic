"""将房间地面与门框的足迹边界、三版门位和回程点叠在同版实拍截图上。"""
import csv
import json
import sys
from pathlib import Path

import numpy as np
from gate_boundary import Grid, LABELS, Scripts, read_rows


def spans(grid, mask):
    """把每行连续的可达区转成矩形，合并相邻且相同的行。"""
    current, result = {}, []
    for i, row in enumerate(mask):
        changed = np.flatnonzero(np.diff(row, prepend=False, append=False))
        intervals = [(grid.xs[a], grid.xs[b]) for a, b in changed.reshape(-1, 2)]
        for left, right in intervals:
            if (left, right) not in current:
                result.append([left, grid.ys[i], right-left, 0])
                current[left, right] = result[-1]
            rect = current[left, right]
            rect[3] = grid.ys[i+1]-rect[1]
        current = {bounds: current[bounds] for bounds in intervals}
    return result


def render(folder, archive, original, previous):
    """对照相同物件组合与门序号。旧门只换算坐标，不使用旧相机位置。"""
    scripts = Scripts(archive)
    assert scripts.sha == (folder/'pvf.sha256').read_text().strip()
    source = Scripts(original)
    with previous.open(encoding='utf-8-sig') as stream:
        old = {(r['组合'], r['序号']): json.loads(r['世界锚点']) for r in csv.DictReader(stream)}
    result = []
    for room, entries in read_rows(folder):
        surface, obs, virt, anchors = scripts.geometry(room, True)
        raw = source.read(room['路径']).split('[pathgate pos]')[1].split()[:8]
        first = json.loads(entries[0]['足迹与返回落点'])[0]
        grid = Grid(surface, obs, virt, first['footprint'])
        start = first['returns'][0]['point']
        gates = []
        for g in entries:
            n = LABELS.index(g['方向'])
            rect = json.loads(g['世界触发区XYWH'])
            views = {}
            for width in ('640', '844', '854', '1067'):
                cx, cy = json.loads(g['中心'+width])
                file = g['截图'+width]
                assert (folder/file).is_file()
                views[width] = [file, cx-rect[0]-rect[2]//2, cy-rect[1]-rect[3]//2]
            gates.append(dict(direction=g['方向'], obj=g['对象'], at=anchors[n], zone=rect,
                              before=old[g['组合'], g['序号']], source=list(map(int, raw[2*n:2*n+2])),
                              points=[p['point'] for p in json.loads(g['足迹与返回落点'])[0]['returns']],
                              views=views))
        result.append(dict(id=entries[0]['地图'], key=room['组合'], gates=gates,
                           terrain=spans(grid, grid.reachable(grid.terrain, start)),
                           initial=spans(grid, grid.reachable(grid.occupied, start))))
    template = Path(__file__).with_suffix('.html').read_text(encoding='utf8')
    payload = json.dumps(result, ensure_ascii=False, separators=(',', ':')).replace('<', '\\u003c')
    (folder/'boundary.html').write_text(template.replace('/*DATA*/', payload), encoding='utf8')
    print(len(result), sum(len(row['gates']) for row in result))


if __name__ == '__main__':
    render(*map(Path, sys.argv[1:]))
