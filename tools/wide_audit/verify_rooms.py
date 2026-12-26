"""核对正式包的全量房间检查，不接受原包补测代替缺失资源。"""
import json
import sys
from pathlib import Path
from room_report import load


def verify(root, later):
    """逐组合复核全部出口，不用画面中心机位代替实际门口机位。"""
    base = load(root)
    delayed = load(later)
    assert (root/'pvf.sha256').read_bytes() == (later/'pvf.sha256').read_bytes()
    assert (root/'elapsed.txt').read_text().strip() == '0'
    assert (later/'elapsed.txt').read_text().strip() == '1000'
    assert base and all('key' in r and 'error' not in r and not r.get('layout_error') for r in base + delayed)
    keys = {r['key'] for r in base}
    pixels = {r['key']: r for r in map(json.loads, (root/'pixels.jsonl').read_bytes().splitlines())}
    assert set(pixels) == keys
    count = 0
    vertical = guarded = samples = separated = 0
    snapshots = {}
    for rows, widths in ((base, {640, 844, 854, 1067}), (delayed, {1067})):
        render = {r['key']: r['render'] for r in rows if 'render' in r}
        assert set(render) == keys
        for key, meta in render.items():
            assert meta['wide'], key
            doors = meta['doors']
            for door in doors:
                gate = door['gate']
                if gate['destination'] is None:
                    continue
                side = gate['direction'] in ('Left', 'Right')
                if side:
                    assert meta['span'] >= 1067, (key, '侧门外仍有补列')
                if rows is base:
                    checks = door['standing']
                    assert checks, (key, '缺少职业足迹')
                    for test in checks:
                        points = test['returns']
                        assert [p['uid'] for p in points] == [1, 2, 3, 4, 65535], key
                        samples += len(points)
                        if not all(p['connected'] for p in points):
                            separated += 1
                            # 不得通过删除墙或整批清空地表障碍获得连通性。
                            assert test.get('reconnect_by_id'), (key, gate, '没有可复核的动态物件')
                        # 侧门向房间内延伸，中心可能在门柱上。上下门需要从中间通过。
                        if not side:
                            assert test['tiles'] and test['after_keeper'], (key, gate, test)
                            if test['center']:
                                assert all(p['inside'] for p in points), (key, gate, points)
                            else:
                                assert test['objects'], (key, gate)
                    if not side:
                        vertical += 1
                        guarded += any(not test['center'] for test in checks)
            needed = {(i, w) for i, door in enumerate(doors)
                      if door['gate']['destination'] is not None for w in widths}
            seen = set()
            for view in meta['views']:
                w = view['width']
                assert w in widths
                if rows is base and w in (844, 854, 1067):
                    measurement = pixels[key]['observations'][view['file']]
                    # 单个同色像素可能来自原画，出现连片底色时必须复核。
                    assert measurement['missing'] <= 1, view['file']
                    # 即使地图本身足宽，普通列或扩展行也可能在镜头下卷后露底。
                    # 与图册的整图复核口径相同，累计达到一行就必须先查明来源。
                    assert measurement['clear'] < w, (view['file'], measurement['clear'])
                for c in view['checks']:
                    i = c['index']
                    if (i, w) not in needed:
                        continue
                    seen.add((i, w))
                    x, y, dw, dh = doors[i]['area']
                    ox, oy = view['origin']
                    cx, cy = c['center']
                    assert (cx, cy) == (x+ox+dw//2, y+oy+dh//2), (key, w, i)
                    assert 0 <= cx < w and 0 <= cy < 480, (key, w, i)
                    assert c['hit'] and c['pixels'] > 0, (key, w, i)
                    if w == 1067:
                        if rows is base:
                            snapshots[key, i] = (cx, cy)
                        else:
                            assert snapshots[key, i] == (cx, cy)
                    count += 1
            assert seen == needed, (key, needed - seen)
    print(f'{len(keys)} 组画面，{len(snapshots)} 个出口，{count} 次投影、命中与可见性检查通过')
    print(f'{vertical} 个上下门中心足迹通过，其中 {guarded} 个需解除守门机关，核对了 {samples} 个回程落点')
    print(f'{separated} 条初始分区记录存在可单独解释分区的动态物件类型，实际解除条件另验')


if __name__ == '__main__':
    verify(*map(Path, sys.argv[1:]))
