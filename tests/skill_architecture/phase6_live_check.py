"""只读对照实录。沿用原版 05h 解码器，物件、归属和伤害均取自真实收发与双端快照。"""
import argparse
from itertools import groupby
from pathlib import Path
import struct

import phase6_guard as guard
import phase6_live as live
import phase6_stock as stock
import run
from party import Peer, Domain, STEP_MS, check_frame
from reference_state_exe import OriginalStateArguments

HAWK, LIGHT, DISK = 22254, 23010, 50400
USE_ITEM, MASTERY = 0x18, 0x11
THROW = 'doublegunhawkthrow.ani'
CATCH = 'doublegunhawkcatch.ani'


def changes(series):
    """保留每次变化的第一份样本，不合并两次相同动作之间的中断。"""
    return [(next(rows)[0], value) for value, rows in groupby(series, key=lambda item: item[1])]


def capture(folder, version, spec, *, inputs=None):
    """同时查验文件摘要、进程实际路径、席位、地图与采集连续性。"""
    stamp = run.compare.read(folder / 'stamp.json')
    assert stamp['case'] == spec and stamp['version'] == version
    assert stamp['exe'] == live.executables(version)
    expected = run.manifest(run.ROOT, stamp['inputs']) if inputs is None else inputs
    assert stamp['inputs'] == expected
    assert run.compare.read(folder / 'hashes.json') == run.manifest(folder, ['session.json', 'stamp.json', '*.png'])
    data = run.compare.read(folder / 'session.json')
    assert data['programs'] == [str(live.BINS[version] / ('dnf-' + k)) for k in ('server', 'client', 'client')]
    assert len(set(data['pids'])) == 3 and data['database'].startswith('dnf_test_')
    assert data['actors'] == [[i + 1, r['job'], r['growth']] for i, r in enumerate(spec['roles'])]
    times = list(range(0, spec['duration'] + 1, STEP_MS))
    assert [t for t, _ in data['frames']] == times
    assert [(t, s) for t, s, _ in data['inputs']] == [(t, s) for t in times[1:] for s in (0, 1)]
    assert [t for t, _ in data['inventory']] == ['prepared', *times, 'disconnected']
    assert {p.name for p in folder.glob('*.png')} == {f'{s}-{t}.png' for t in data['captures'] for s in (0, 1)}
    for p in folder.glob('*.png'):
        check_frame(p)
    first = data['frames'][0][1]
    actors = [first[1-s]['others'][0]['actor'] for s in (0, 1)]
    assert len(set(actors)) == 2
    for t, rows in data['frames']:
        assert len(rows) == 2
        for s, r in enumerate(rows):
            assert r['phase'] == 'Ready' and r['local_seat'] == s and r['others'][0]['actor'] == actors[1-s]
            assert r['map_path'] == first[0]['map_path'] and r['map_index'] == first[0]['map_index']
            assert r['start']['map_random_seed'] == first[0]['start']['map_random_seed']
    return stamp, data, actors


def inventory(data, stock_case):
    """按数据库主键核对每一帧的堆栈及断开后的独立读数，不用物件个数推算消耗。"""
    samples = data['inventory']
    assert samples[-1][1] == samples[-2][1] and samples[0][1] == samples[1][1]
    result = {}
    for uid, job, _ in data['actors']:
        for slot, item in ([(74, 3037), (3, 6001)] if stock_case else [(74, 3037)]):
            key = [uid, job, 0, slot, item]
            path = []
            for t, rows in samples:
                assert len(rows) == (4 if stock_case else 2)
                count, = [row[5] for row in rows if row[:5] == key]
                path.append((t, count))
            trace = changes(path)
            result[f'{job}/{item}'] = trace
            if item == 6001:
                assert [v for _, v in trace] == [3, 2]
                assert stock.CASE['disks'][uid-1] <= trace[1][0] < 9200
            elif job == 3:
                assert trace == [('prepared', 5 if stock_case else 30)]
            else:
                assert [v for _, v in trace] == ([5, 3, 1] if stock_case else [30, 28])
                assert 400 <= trace[1][0] < 2160
                if stock_case:
                    assert 49000 <= trace[2][0] < 50560
    return result


def packets(data, actors):
    """保留聚合包内的数组顺序。物件域与角色域分开，可靠重发留在原始记录中。"""
    events = []
    for i, (t, seat, seq, actor, op, body, raw, retry) in enumerate(data['packets']):
        if t < 0 or retry:
            continue
        assert actor == actors[seat] and struct.unpack_from('<BH', bytes.fromhex(raw)) == (2, op)
        events.append((i, t, seat, op, bytes.fromhex(body)))
    return events


def decode_state(body, original):
    """仅在长度吻合时调用本地同版 4FC870。"""
    assert len(body) == 7 + struct.unpack_from('<H', body, 5)[0]
    return (body[4], original.decode(body[7:]) if body[7:] else [])


def light(body):
    """由 93CFE0 的省略位定位角度与寿命，核对光电鳗的运动 15h 和附加数据。"""
    assert body[21] == 1
    mask, x, y, z = struct.unpack_from('<Iiii', body, 22)
    cursor = 38 + 4 * sum(not mask & (1 << bit) for bit in range(21, 8, -1))
    angles = []
    for bit in range(8, 4, -1):
        if mask & (1 << bit):
            angles.append(0)
        else:
            angles.append(struct.unpack_from('<h', body, cursor)[0])
            cursor += 2
    assert len(body) == cursor + 19
    assert struct.unpack_from('<iBBiIH', body, cursor) == (3000, 100, 100, 0, 2, 1000)
    return [x, y, z], angles


def actor_row(rows, seat, view):
    """在控制席读本机，在对端只读该角色的观察快照。"""
    return rows[seat] if seat == view else rows[view]['others'][0]


def lifecycle(frames, seat, identity, template):
    """两席分别核对创建、去程、回程、攻击开关与注销，中途重建会多出一段。"""
    result = []
    for view in (seat, 1-seat):
        samples = []
        for t, rows in frames:
            items = actor_row(rows, seat, view)['passive_object_states']
            found = [obj for obj in items if obj[1] == identity]
            assert len(found) <= 1
            if found:
                index, _, state, active = found[0]
                assert index == template and active
                samples.append((t, state if template == HAWK else 'active'))
            else:
                samples.append((t, None))
        trace = changes(samples)
        expected = [None, 2, 3, None] if template == HAWK else [None, 'active', None]
        assert [v for _, v in trace] == expected, (seat, view, identity, trace)
        result.append([t for t, _ in trace[1:]])
    return result


def objects(data, events, actors, original):
    """由 15h 反查两席同一身份，核对物件换向、注销和投掷精通。"""
    found = {}
    for i, t, s, op, b in events:
        if op != Peer.CREATE:
            continue
        owner = struct.pack('<HH', Domain.CHARACTER, actors[s])
        assert b[1:5] == owner and b[5:11] == bytes.fromhex('ffff00000100')
        kind, param = struct.unpack_from('<Hi', b, 11)
        key = b[17:21]
        identity = list(struct.unpack('<HH', key))
        assert key not in found and identity[0] == 0xf000 + s
        life = lifecycle(data['frames'], s, identity, kind)
        removed = [(j, u) for j, u, v, code, body in events if code == Peer.REMOVE and v == s and body == key]
        assert removed and i < removed[0][0]
        obj = dict(id=identity, seat=s, actor=actors[s], template=kind, parameter=param,
                   life=life, create=[i, t], removals=removed)
        found[key] = obj
        if kind == HAWK:
            assert len(removed) == 1 and b[21] == 0 and len(b) == 56
            assert struct.unpack_from('<I', b, 29) == (20,)
            obj.update(number=b[33], stage=b[34], xyz=struct.unpack_from('<hhh', b, 23))
            (j, u, v, body), = [(j, u, v, body) for j, u, v, code, body in events
                                if code == Peer.STATE and body[:4] == key]
            state, (angle,) = decode_state(body, original)
            assert state == 3 and v == s and i < j < removed[0][0]
            obj.update(turn=[j, u], angle=angle)
        elif kind == LIGHT:
            assert len(removed) == 1 and param == 1
            xyz, angles = light(b)
            obj.update(xyz=xyz, angles=angles)
        else:
            assert kind == DISK and b[21] == 1 and param == 0
            use, = [j for j, _, v, code, body in events if v == s and code == USE_ITEM
                    and len(body) == 12 and body[:8] == owner + struct.pack('<I', 6001)]
            bonus, = [j for j, _, v, code, body in events if v == s and code == MASTERY
                      and body == key + struct.pack('<h', 10)]
            assert use < i < bonus < removed[0][0]
            obj.update(item=use, mastery=bonus)
    for _, _, s, op, body in events:
        if op == Peer.REMOVE:
            assert found[body]['seat'] == s
    return found


def actions(data, events, actors, found, seat, original, stock_case, cast=(3040, 4600)):
    """从真实输入核对角色动作、状态正文和消费。回枪期间不允许额外按键或重复起手。"""
    frames = data['frames']
    hawk = data['actors'][seat][1] == 5
    owner = struct.pack('<HH', Domain.CHARACTER, actors[seat])
    own = [o for o in found.values() if o['seat'] == seat]
    presses = [t for t, s, k in data['inputs'] if s == seat and k['KeyQ']]
    disks = [t for t, s, k in data['inputs'] if s == seat and k.get('Digit1')]
    assert disks == ([stock.CASE['disks'][seat]] if stock_case else [])
    uses = []
    states = []
    for i, t, s, op, b in events:
        if op == Peer.USE and s == seat:
            assert b[:4] == owner and len(b) == 11 and b[5] == 1
            uses.append((t, b[4], struct.unpack_from('<i', b, 6)[0]))
        if op == Peer.STATE and b[:4] == owner:
            assert s == seat
            states.append((i, t, *decode_state(b, original)))
    spent = [(t, p[seat]['mp'] - r[seat]['mp'], r[seat]['mp'])
             for (_, p), (t, r) in zip(frames, frames[1:]) if p[seat]['mp'] > r[seat]['mp']]
    assert [v for _, _, v in uses] == [v for _, _, v in spent]
    assert frames[-1][1][1-seat]['others'][0]['received_removals'] == len(own)
    motions = []
    for view in (seat, 1-seat):
        final = actor_row(frames[-1][1], seat, view)
        assert final['state'] == 'Standing' and not final['passive_object_states']
        motions.append(changes((t, actor_row(rows, seat, view)['motion'].split('/')[-1]) for t, rows in frames))
    out = dict(uses=uses, states=states, mp=spent, motions=motions, keys=presses)
    assert sum(o['template'] == DISK for o in own) == int(stock_case)
    if not hawk:
        assert presses == ([] if stock_case else list(range(*cast, STEP_MS)))
        assert [skill for _, skill, _ in uses] == ([177] if stock_case else [17])
        assert [cost for _, cost, _ in spent] == ([1] if stock_case else [16])
        assert [state for _, _, state, _ in states] == [10, 10, 0]
        if stock_case:
            assert states[0][3][:3] == [0, 1, 6001] and states[1][3] == [1] and not states[2][3]
        if not stock_case:
            assert states[0][3][:3] == [0, 0, 17] and states[1][3] == [1, 1060]
            assert len(own) == 3 and all(o['template'] == LIGHT for o in own)
            assert [o['angles'][1] for o in own] == [0, 120, 240]
            assert all(o['xyz'] == own[0]['xyz'] and o['life'][0] == [cast[1], cast[1] + 3000] for o in own)
            for v in motions:
                assert [m for _, m in v if 'cast' in m] == ['cast1.ani', 'cast2.ani']
        return out
    assert presses == [400, 2160, 4040] + ([9200, 49000] if stock_case else [])
    assert [skill for _, skill, _ in uses] == ([51, 177, 51] if stock_case else [51])
    assert [cost for _, cost, _ in spent] == ([111, 1, 111] if stock_case else [111])
    assert [t for t, cost, _ in spent if cost == 111] == ([400, 49000] if stock_case else [400])
    flights = [o for o in own if o['template'] == HAWK]
    stages = [0, 1, 2] + ([0] if stock_case else [])
    assert [(o['stage'], o['number']) for o in flights] == [(v, n) for v in stages for n in (0, 1)]
    expected = [(41, [0, 1, 4]), (0, []), (41, [1])] * 2 + [(41, [0, 1, 4]), (0, [])]
    if stock_case:
        assert [s for _, _, s, _ in states[8:11]] == [10, 10, 0]
        assert states[8][3][:3] == [0, 1, 6001] and states[9][3] == [1] and not states[10][3]
        expected += [(s, a) for _, _, s, a in states[8:11]] + [(41, [0, 1, 4]), (0, []), (41, [1]), (0, [])]
        assert not any(9200 <= t < 49000 for _, t, _, _ in states)
    assert [(s, a) for _, _, s, a in states] == expected
    catches = [i for i, _, s, a in states if s == 41 and a == [1]]
    for view, motion in enumerate(motions):
        throws = [(t, m) for t, m in motion if 'gunhawk' in m]
        assert [m for _, m in throws] == [THROW, CATCH, THROW, CATCH, THROW] + ([THROW, CATCH] if stock_case else [])
        at = [t for t, m in throws if m == CATCH]
        launch = [t for t, m in throws if m == THROW]
        if view == 0:
            assert launch == [t for t in presses if t != 9200]
        for j, o in enumerate(flights):
            n = j // 2
            start, turn, end = o['life'][view]
            assert launch[n] < start < turn < end
            if o['stage'] != 2:
                k = n if n < 2 else 2
                assert o['turn'][0] < catches[k] < o['removals'][0][0]
                assert at[k] == end
                if view == 0:
                    assert not any(any(keys.values()) for t, s, keys in data['inputs']
                                   if s == seat and start <= t <= end)
                    assert frames[end//STEP_MS-1][1][seat]['state'] == 'Standing'
    return out


def contacts(data, events, found, actors, primary):
    """原序关联完整碰撞资料，核对结算席、生命跳变和两席终值。单独保留没有结算的碰撞。"""
    tracks = {}
    for view in (0, 1):
        for t, rows in data['frames']:
            for m in rows[view]['battle']['monsters']:
                key = struct.pack('<HH', *m['identity'])
                tracks.setdefault(key, [{}, {}])[view][t] = (m['hp'], m['master'], m['position'])
    hits, applied = {}, {}
    for i, t, s, op, b in events:
        if op not in (Peer.HIT, Peer.DAMAGE):
            continue
        src, target = b[:4], b[4:8]
        obj = found[src]
        if op == Peer.HIT:
            assert len(b) == 25 and s == obj['seat'] and obj['create'][0] < i < obj['removals'][0][0]
            assert b[:22] not in hits
            hits[b[:22]] = dict(packet=i, t=t, owner=actors[s], seat=s, source=obj['id'],
                                template=obj['template'], target=struct.unpack('<HH', target),
                                contact=struct.unpack_from('<f5h', b, 8), stuck=b[22],
                                position=tracks[target][s][t][2])
        else:
            hit = hits[b[:22]]
            assert len(b) == 40 and not hit['stuck'] and hit['packet'] < i and target not in applied
            raw, loss, hp = struct.unpack_from('<iii', b, 22)
            assert raw >= loss > 0 and tracks[target][s][t][1] == actors[s]
            hit['damage'] = dict(packet=i, time=t, seat=s, master=actors[s], raw=raw, loss=loss, hp=hp, views=[])
            applied[target] = hit['damage']
    for key, pair in tracks.items():
        for view, samples in enumerate(pair):
            path = changes((t, row[0]) for t, row in samples.items())
            if key not in applied:
                assert len(path) == 1
                continue
            d = applied[key]
            assert len(path) == 2 and path[0][1] - d['loss'] == path[1][1] == d['hp']
            assert path[0][0] == 0 and data['frames'][-1][0] in samples
            if view == d['seat']:
                assert samples[path[1][0]][1] == d['master']
            d['views'].append(path)
        assert list(pair[0].values())[-1][0] == list(pair[1].values())[-1][0]
    if primary:
        mage = [h for h in hits.values() if h['template'] == LIGHT and 'damage' in h]
        assert [(h['target'], h['damage']['loss'], h['damage']['hp']) for h in mage] == [
            ((529, 10002), 44, 0), ((529, 10000), 44, 0)]
        assert all(h['source'] == [0xf001, 1] and h['seat'] == h['damage']['seat'] == 1 for h in mage)
    return list(hits.values())


def inspect(folder, spec, version, original, stock_case):
    """按测试类别逐场单独验收，既保留单场结果，也保留所有同席可靠包和帧的原始差异。"""
    stamp, data, actors = capture(folder, version, spec)
    frames = data['frames']
    first = frames[0][1]
    events = packets(data, actors)
    found = objects(data, events, actors, original)
    for op in (USE_ITEM, MASTERY):
        assert sum(code == op for _, _, _, code, _ in events) == 2 * int(stock_case)
    report = dict(session=folder.name, programs=data['programs'], database=data['database'], actors=actors,
                  initial=[r['position'] for r in first], seed=first[0]['start']['map_random_seed'],
                  map=first[0]['map_path'], frames=len(frames), images=2*len(data['captures']),
                  retries=sum(p[-1] for p in data['packets']), inventory=inventory(data, stock_case),
                  objects=list(found.values()), contacts=contacts(data, events, found, actors, primary=not stock_case),
                  actions=[actions(data, events, actors, found, s, original, stock_case) for s in (0, 1)])
    print(folder.name, report['map'], report['seed'], report['inventory'], flush=True)
    return stamp, data, report


def delta(before, after):
    """记录完整差异数和首个位置，两个序列末尾多出的项目也算差异。"""
    diff = [i for i, (a, b) in enumerate(zip(before, after)) if a != b]
    diff.extend(range(min(len(before), len(after)), max(len(before), len(after))))
    return dict(count=len(diff), first=diff[:1], lengths=[len(before), len(after)])


def compare_pair(root, case, original, out):
    """同一组独立输入只作一次配对。整场报文、截图、观察延迟与技能请求的结论分别列示。"""
    stock_case = case != 'a'
    spec = stock.CASE if stock_case else run.compare.read(live.SPEC)['return_contact']
    folders = [root / f'{case}-{v}' for v in live.BINS]
    (sa, a, ra), (sb, b, rb) = [
        inspect(path, spec, version, original, stock_case) for path, version in zip(folders, live.BINS)]
    assert sa['inputs'] == sb['inputs'] and a['inputs'] == b['inputs'] and a['actors'] == b['actors']
    assert a['database'] != b['database'] and ra['actors'] == rb['actors']
    if not stock_case:
        assert sa['replay'] is None and sb['replay'] == run.digest(folders[0] / 'session.json')
    assert a['inventory'][0] == b['inventory'][0] and a['inventory'][-1] == b['inventory'][-1]
    return compare_views(folders, a, b, ra, rb, case, out)


def compare_views(folders, a, b, ra, rb, case, out):
    """对全部实跑使用同一份观察清单，单列坐标、伤害与控制权的差异。"""
    same_map = ra['map'] == rb['map'] and ra['initial'] == rb['initial']
    result = dict(sessions=[ra, rb], same_map_and_spawn=same_map, inputs=len(a['inputs']),
                  controls=[], peers=[], complete_frames=delta(a['frames'], b['frames']),
                  recorded_packets=delta(a['packets'], b['packets']), db_samples=delta(a['inventory'], b['inventory']))
    for seat in (0, 1):
        for mode, fields in [('controls', ['motion', 'frame', 'state', 'mp', 'hp', 'position', 'facing',
                                           'attack_boxes', 'passive_object_states']),
                             ('peers', ['motion', 'state', 'mp', 'hp', 'position', 'facing',
                                        'received_removals', 'passive_object_states'])]:
            view = seat if mode == 'controls' else 1-seat
            result[mode].append({key: delta(*[[actor_row(rows, seat, view)[key] for _, rows in d['frames']]
                                               for d in (a, b)]) for key in fields})
    signatures = []
    for d, report in [(a, ra), (b, rb)]:
        ids = {struct.pack('<HH', *o['id']) for o in report['objects']}
        ids.update(struct.pack('<HH', Domain.CHARACTER, actor) for actor in report['actors'])
        signatures.append([(s, op, body.hex()) for _, _, s, op, body in packets(d, report['actors'])
                           if op in (MASTERY, Peer.CREATE, Peer.REMOVE, USE_ITEM, Peer.USE)
                           or (op == Peer.STATE and body[:4] in ids)])
    result['skill_messages'] = delta(*signatures)
    hashes = [run.compare.read(f / 'hashes.json') for f in folders]
    screens = {p for h in hashes for p in h if p.endswith('.png')}
    joint = sorted(p for p in screens if all(p in h for h in hashes))
    result['images'] = dict(common=len(joint), identical=[p for p in joint if hashes[0][p] == hashes[1][p]],
                            not_paired=sorted(screens - set(joint)))
    result['strict'] = a['frames'] == b['frames'] and a['packets'] == b['packets'] and a['inventory'] == b['inventory']
    if 'cross' in ra:
        result.update(both_hit=all(r['damage'] for r in (ra, rb)), both_cross=all(r['cross'] for r in (ra, rb)))
    live.dump(out / (case + '.json'), result)
    print(case, 'same map', same_map, 'skill bodies', result['skill_messages'], 'strict', result['strict'], flush=True)
    if case in ('a', 'c', 'h'):
        assert same_map and signatures[0] == signatures[1]
        assert all(item['count'] == 0 for seat in result['controls'] for item in seat.values())
    return [a['database'], b['database']]


def interrupted(frames, events, actors, original):
    """单列已录到的受击打断，验证两席都没有生成物件。这种场次不计入碰撞通过。"""
    owner = struct.pack('<HH', Domain.CHARACTER, actors[1])
    states = [(t, *decode_state(b, original)) for _, t, s, op, b in events
              if s == 1 and op == Peer.STATE and b[:4] == owner]
    assert [state for _, state, _ in states] == [10, 3, 0] and states[0][2][:3] == [0, 0, 17]
    assert [(s, b[4]) for _, _, s, op, b in events if op == Peer.USE] == [(1, 17)]
    i, t, s, data = next((i, t, s, b) for i, t, s, op, b in events if op == Peer.DAMAGE and b[4:8] == owner)
    assert s == 1 and states[0][0] < t <= states[1][0]
    assert struct.unpack_from('<H', data)[0] == 0x211
    raw, loss, hp = struct.unpack_from('<iii', data, 22)
    for view in (0, 1):
        rows = [actor_row(f, 1, view) for _, f in frames]
        assert rows[0]['hp'] - loss == rows[-1]['hp'] == hp and raw >= loss > 0
        assert not any(r['passive_object_states'] for r in rows)
        assert any(r['state'] == 'Knockback' for r in rows) and rows[-1]['state'] == 'Standing'
    return dict(states=states, interrupted_by=struct.unpack_from('<HH', data), damage_packet=i, time=t, loss=loss)


def guard_pair(root, case, original, out):
    """按预设的三种走位核对不足额分支及所有光电鳗。未命中、不同出生点和跨席结算各自列出。"""
    spec = guard.CASE
    if case in 'ef':
        spec = dict(spec, walk=[[480, 4200, 1320], [240, 3640, 1200]], press=[[400, 440], [3640, 5200]])
    if case in 'gh':
        spec = dict(spec, walk=[[480, 3040, 1320], [240, 3200, 1200]], press=[[400, 440], [3200, 4760]])
    result = []
    sessions = []
    previous = None
    for version in live.BINS:
        folder = root / f'{case}-{version}'
        stamp, data, actors = capture(folder, version, spec)
        keys = guard.FixedKeys(spec, None)
        assert all(keys.keys(t, s, None) == k for t, s, k in data['inputs'])
        current = (data['inputs'], stamp['inputs'])
        if previous is not None:
            assert current == previous
        previous = current
        frames = data['frames']
        first = frames[0][1]
        assert all(rows == [[1, 5, 0, 74, 3037, 1], [2, 3, 0, 74, 3037, 30]] for _, rows in data['inventory'])
        events = packets(data, actors)
        found = objects(data, events, actors, original)
        assert not any(op == Peer.USE and seat == 0 for _, _, seat, op, _ in events)
        for _, _, _, op, b in events:
            if op == Peer.STATE and b[:4] == struct.pack('<HH', Domain.CHARACTER, actors[0]):
                assert decode_state(b, original)[0] != 41
        for t, rows in frames:
            for view in (0, 1):
                r = actor_row(rows, 0, view)
                assert not r['passive_object_states'] and 'gunhawk' not in r['motion'] and r['state'] != 'JobSpecific(41)'
            if t <= spec['walk'][0][0]:
                assert rows[0]['mp'] == first[0]['mp'] and rows[0]['state'] == 'Standing'
        if not found:
            action = interrupted(frames, events, actors, original)
        else:
            assert len(found) == 3 and all(o['template'] == LIGHT and o['seat'] == 1 for o in found.values())
            action = actions(data, events, actors, found, 1, original, False, cast=spec['press'][1])
        monster_events = [(i, t, s, op, b.hex()) for i, t, s, op, b in events
                          if op in (Peer.HIT, Peer.DAMAGE) and struct.unpack_from('<H', b)[0] == 0x211]
        skill_events = [e for e in events if e[3] in (Peer.HIT, Peer.DAMAGE)
                        and struct.unpack_from('<H', e[4])[0] != 0x211]
        hits = contacts(data, skill_events, found, actors, primary=False)
        applied = [h for h in hits if 'damage' in h]
        cross = [h['damage']['packet'] for h in applied if h['damage']['seat'] != h['seat']]
        report = dict(session=folder.name, actors=actors, database=data['database'], map=first[0]['map_path'],
                      seed=first[0]['start']['map_random_seed'], initial=[r['position'] for r in first],
                      frames=len(frames), images=2*len(data['captures']), objects=list(found.values()),
                      contacts=hits, damage=len(applied), cross=cross, mage=action, monster_events=monster_events)
        print(folder.name, report['map'], actors, '13h', len(hits), '14h', len(applied), '跨席', cross, flush=True)
        result.append(report)
        sessions.append(data)
    left, right = result
    folders = [root / f'{case}-{version}' for version in live.BINS]
    return compare_views(folders, *sessions, left, right, case, out)


def main():
    """新建只写一次的报告目录。错误也保留检查程序与已完成报告。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--root', type=Path, default=live.P / 'live')
    args = parser.parse_args()
    args.output.mkdir()
    (args.output / Path(__file__).name).write_bytes(Path(__file__).read_bytes())
    original = OriginalStateArguments()
    databases = []
    for case in ('a', 'b', 'c'):
        databases.extend(compare_pair(args.root, case, original, args.output))
    for case in 'defgh':
        databases.extend(guard_pair(args.root, case, original, args.output))
    assert len(set(databases)) == 16
    # 两版本都要求采到跨席，不把漏打、打断或另一个职业的 14h 当作成功。
    guards = [run.compare.read(args.output / (case + '.json'))['sessions'] for case in 'defgh']
    for index in (0, 1):
        assert any(r[index]['cross'] for r in guards)
    assert not guards[0][1]['contacts'] and not guards[-1][1]['contacts']
    assert 'interrupted_by' in guards[3][0]['mage']
    live.dump(args.output / 'checks.json', run.manifest(run.ROOT, [
        'tests/skill_architecture/phase6_live_check.py', 'tests/skill_architecture/phase6_guard.py',
        'tests/reference_state_exe.py',
        'tests/reference_physics_exe.py', 'tools/exe_disasm.py', 'raw-exe/DNF.exe',
        'tests/skill_architecture/run.py', 'tests/skill_architecture/phase6_stock.py',
        'tests/skill_architecture/phase6_live.py', 'tests/skill_architecture/phase6/return_contact.json']))
    print('核验完成，16 个隔离库，保留八组原始差异')


if __name__ == '__main__':
    main()
