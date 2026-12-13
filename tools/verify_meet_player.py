"""临时账号登录本地服务端，经正式选图和移动流程检查洛兰树桩的遮挡和通行。"""
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tests'))
from test_dungeon_session import DungeonSession, gate_events


def walk(case):
    """从角色选择开始，用真实按键输入走入树桩后方再离开，不修改出生点或地图分派。"""
    case.create()
    events = gate_events() + [
        dict(type='click', control='worldmap-start'), dict(type='wait_server'),
        dict(type='tick', milliseconds=1000), dict(type='wait_server'),
        dict(type='tick', milliseconds=2400), dict(type='pointer_leave'),
        dict(type='checkpoint', name='spawn')]
    for key, segments in [('ArrowUp', 6), ('ArrowLeft', 22)]:
        events.append(dict(type='physical_key_state', key=key, down=True))
        for i in range(segments):
            events.extend(dict(type='tick', milliseconds=30) for _ in range(4))
            if key == 'ArrowLeft' and i >= 2:
                events.append(dict(type='checkpoint', name=str(i), screenshot=str(case.root / f'{i}.png')))
        events.extend([dict(type='physical_key_state', key=key, down=False), dict(type='tick', milliseconds=80)])
    # 从树后绕到左侧，依次检验左边、空中水平移动、绕行与从右侧持续挤压。
    def segment(key, count, name, jump=False):
        """按正式按键和物理步进取样，保留碰撞后的连续坐标。"""
        events.append(dict(type='physical_key_state', key=key, down=True))
        for i in range(count):
            if jump and i in (5, 11):
                events.append(dict(type='physical_key_state', key='KeyC', down=i == 5))
            events.append(dict(type='tick', milliseconds=30))
            if i % 4 == 0 or i == count - 1:
                sample = dict(type='checkpoint', name=f'{name}-{i}')
                if i == count - 1:
                    sample['screenshot'] = str(case.root / f'{name}.png')
                events.append(sample)
        events.extend([dict(type='physical_key_state', key=key, down=False), dict(type='tick', milliseconds=80)])

    segment('ArrowDown', 13, 'approach')
    segment('ArrowRight', 42, 'west')
    segment('ArrowRight', 46, 'jump', jump=True)
    segment('ArrowUp', 13, 'around')
    segment('ArrowRight', 66, 'cross')
    segment('ArrowDown', 13, 'return')
    segment('ArrowLeft', 78, 'east')
    events.extend([dict(type='key', key='Escape'), dict(type='wait_server')])
    data, _ = case.ui(events)
    case.assertEqual(data['flow']['page'], 'select')
    return data['checkpoints']


def verify(case, points):
    """逐点核对两个独立实例，保存穿过物件之前、期间、之后的客户端画面。"""
    rows = []
    for i in range(2, 22):
        state = points[str(i)]['dungeon']
        left, right = [o['visibility']['alpha'] for o in state['objects'] if o['id'] == 273]
        case.assertEqual(left, 255)
        rows.append([i, state['position'], left, right])
    values = [r[-1] for r in rows]
    case.assertEqual((values[0], min(values), values[-1]), (255, 85, 255))
    case.assertTrue(any(85 < a < 255 for a in values[:values.index(85)]))
    case.assertTrue(any(85 < a < 255 for a in values[values.index(85):]))
    inside = [row for row in rows if row[-1] == 85]
    out = ROOT / 'artifacts/dungeon/meet-player'
    out.mkdir(parents=True, exist_ok=True)
    (out / 'walk.json').write_text(json.dumps(rows, indent=2), 'utf8')
    for name, row in [('before', rows[0]), ('behind', inside[len(inside)//2]), ('after', rows[-1])]:
        (out / f'walk-{name}.png').write_bytes((case.root / f'{row[0]}.png').read_bytes())
    print(out / 'walk.json', values)
    samples = {}
    for key in ('approach', 'west', 'jump', 'around', 'cross', 'return', 'east'):
        frames = sorted((int(name.split('-')[1]), point['dungeon']['position'])
                        for name, point in points.items() if name.startswith(key + '-'))
        samples[key] = [position for _, position in frames]
        (out / f'{key}.png').write_bytes((case.root / f'{key}.png').read_bytes())
    (out / 'obstacle.json').write_text(json.dumps(samples, indent=2), 'utf8')
    print(out / 'obstacle.json', {k: values[-1] for k, values in samples.items()})
    # MAP 4 的 273 为 80×15，角色为 40×10；含边界相交，横向中心距 60 已不可进入。
    case.assertEqual(points['spawn']['dungeon']['footprint'], [40, 10])
    trees = [o['collision'] for o in points['spawn']['dungeon']['objects'] if o['id'] == 273]
    case.assertEqual([o['footprint']['position'] for o in trees], [[513, 194, 0], [669, 289, 0]])
    for tree in trees:
        case.assertEqual(tree['pass_type'], 'DoNotPass')
        case.assertEqual((tree['footprint']['width'], tree['footprint']['depth']), (80, 15))
    case.assertEqual(samples['west'][-1], [608, 287, 0])
    case.assertEqual(samples['east'][-1], [730, 287, 0])
    case.assertGreater(max(p[2] for p in samples['jump']), 0)
    case.assertTrue(all(p[0] == 608 for p in samples['jump']))
    case.assertGreater(samples['cross'][-1][0], 730)
    case.assertTrue(all(p[0] >= 730 for p in samples['east']))
    case.assertTrue(all(p[0] <= 608 for p in samples['west']))


def main():
    """服务端随机选择首图，未取得含两处树桩的 MAP 4 时使用新临时会话。"""
    for _ in range(12):
        case = DungeonSession('test_play')
        case.setUp()
        try:
            points = walk(case)
            if points['spawn']['dungeon']['map_index'] == 4:
                verify(case, points)
                return
        finally:
            case.tearDown()
    raise RuntimeError('12 次会话均未抽到 MAP 4，未能完成行走验证')


if __name__ == '__main__':
    main()
