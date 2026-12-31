"""比较完整逻辑帧和真实频道记录，不用本机墙钟或随机的 ActorId 代替技能行为。"""
from hashlib import sha256
from itertools import groupby
import json
import struct

from party import DURATION_MS, STEP_MS, SUITE, Domain, Peer
from reference_state_exe import OriginalStateArguments


def read(path):
    """载入一份完整 JSON 轨迹。"""
    return json.loads(path.read_bytes())


def frames(base, other):
    """旧、新实例使用同一输入时间轴，逐字段比较并给出首个分歧。"""
    traces = {}
    for path in sorted(base.glob('*.json')):
        candidate = other / path.name
        before = read(path)
        after = read(candidate)
        for a, b in zip(before, after, strict=True):
            if a != b:
                keys = [k for k in a.keys() | b.keys() if a.get(k) != b.get(k)]
                raise AssertionError((candidate, a['ms'], keys, str(a.get(keys[0]))[:160], str(b.get(keys[0]))[:160]))
        traces[path.stem] = dict(frames=len(before), rendered=sum('pixels' in r for r in before),
                                 sounds=sum(len(r.get('audio', [])) for r in before),
                                 messages=sum(len(r.get('messages', [])) for r in before),
                                 sha256=sha256(candidate.read_bytes()).hexdigest())
    assert traces and len(traces) == len(list(other.glob('*.json')))
    return traces


def screenshots(base, other, traces):
    """逐帧像素之外再核对抽取的宽屏 PNG，发现缺图、多图和画布尺寸错误。"""
    files = {p.relative_to(base) for p in (base/'frames').glob('*/*.png')}
    assert files == {p.relative_to(other) for p in (other/'frames').glob('*/*.png')}
    assert {p.parent.name for p in files} == {k for k, v in traces.items() if v['rendered']}
    result = {}
    for path in sorted(files):
        original, current = (root.joinpath(path).read_bytes() for root in (base, other))
        assert current == original and struct.unpack_from('>II', current, 16) == (854, 480), path
        result[str(path)] = sha256(current).hexdigest()
    return result


def seat_trace(data, seat):
    """只比较相应角色及其创建物的报文。按 05、19、1A 的真实发送者过滤掉 AI 其它身份。"""
    samples = data['frames']
    actor = samples[0][1][1-seat]['others'][0]['actor']
    owner = struct.pack('<HH', Domain.CHARACTER, actor)
    normalized = struct.pack('<HH', Domain.CHARACTER, seat)
    objects = set()
    events = []
    original = []
    payloads = []
    for t, source, seq, uid, opcode, payload, raw, retry in data['packets']:
        if source != seat or retry or t < 0:
            continue
        body = bytes.fromhex(payload)
        if opcode in (Peer.STATE, Peer.USE, Peer.EFFECT) and body[:4] == owner:
            canonical = normalized + body[4:]
        elif opcode == Peer.CREATE and body[1:5] == owner:
            objects.add(body[17:21])
            # 角色出生点由 ActorId 和地图决定。只替换归属和位置原点，保留实际偏移及全部尾参数。
            pos = samples[0][1][seat]['position']
            coords = struct.unpack_from('<hhh', body, 23)
            delta = struct.pack('<hhh', *(p-q for p, q in zip(coords, pos, strict=True)))
            canonical = body[:1]+normalized+body[5:23]+delta+body[29:]
        elif opcode in (Peer.STATE, Peer.REMOVE, Peer.HIT, Peer.DAMAGE) and body[:4] in objects:
            canonical = body
        elif opcode in (Peer.HIT, Peer.DAMAGE) and body[:4] == owner:
            canonical = normalized + body[4:]
        else:
            continue
        assert uid == actor
        events.append([Peer(opcode).name, canonical.hex()])
        original.append([t, seq, raw])
        payloads.append(payload)
    assert events and any(e[0] == Peer.USE.name for e in events)
    local, remote = [], []
    for ms, rows in samples:
        left, right = rows[seat], rows[1-seat]['others'][0]
        assert right['actor'] == actor
        local.append([ms, left['state'], left['motion'], left['frame'], left['attack_boxes'], left['mp'], left['passive_objects']])
        remote.append([ms, right['state'], right['motion'], right['passive_objects'], right['mp']])
    # 观察端接收线程由系统调度，保留每次跃迁的实际时刻，独立核对顺序。
    observed = [next(g) for _, g in groupby(remote, key=lambda row:row[1:4])]
    resource = [next(g) for _, g in groupby(remote, key=lambda row:row[4])]
    assert len(observed) >= 3 and observed[-1][1] == 'Standing'
    return dict(events=events, raw=original, payloads=payloads, control=local, observed=observed, actor=actor,
                remote=remote, mp=[[v[0],v[4]] for v in resource],
                map=samples[0][1][seat]['map_index'], seed=samples[0][1][seat]['start']['map_random_seed'])


def observer_detail(old, new):
    """区分起手、动作、物件与 MP 的采样差，保留所有原始时间，不做移帧补偿。"""
    samples = list(zip(old['remote'], new['remote'], strict=True))
    assert all(x[0] == y[0] for x, y in samples)
    fields = {
        field: [x[0] for x, y in samples if x[i] != y[i]]
        for i, field in enumerate(('state', 'motion', 'objects', 'mp'), start=1)
    }
    return dict(first_action_ms=[side['observed'][1][0] for side in (old, new)],
                differences_ms=fields)


def wire_detail(old, new):
    """逐条核对完整内层消息，正文另列差异字节的零基下标，含消息头变化和长度检查。"""
    header_digits = 7 * 2  # 每个消息头七字节，各占两位十六进制。
    details = []
    for event, left, right, a, b in zip(old['events'], old['raw'], new['raw'],
                                        old['payloads'], new['payloads'], strict=True):
        different = [i for i, (x, y) in enumerate(zip(bytes.fromhex(a), bytes.fromhex(b), strict=True)) if x != y]
        details.append(dict(event=event[0], exact=left[2] == right[2],
                            same_header=left[2][:header_digits] == right[2][:header_digits], payload_offsets=different))
    return details


def single_action(data, trace, seat, role, original):
    """独立核实单次出手的 19h 和两份 05h、两端主体与扣蓝，再取控制席相对位移。"""
    action = role['action']
    events = trace['events']
    assert [name for name, _ in events] == ['USE', 'STATE', 'STATE'], (seat, events)
    use, enter, leave = (bytes.fromhex(payload)[4:] for _, payload in events)
    skill, rank, remaining, _ = struct.unpack('<BBiB', use)
    assert [skill, rank] == role['skills'][0], (seat, skill, rank)
    # 用同版 4FC6C0 生成预期字节，区分无参以及携带两个零的鬼斩请求。
    arguments = original.encode(action['arguments'])
    assert enter == struct.pack('<BH', action['state'], len(arguments)) + arguments, (seat, enter)
    assert leave == struct.pack('<BH', 0, 0), (seat, leave)
    expected = (f"JobSpecific({action['state']})", action['motion'])
    for samples in (trace['control'], trace['remote']):
        changes = [value for value, _ in groupby((v[1], v[2]) for v in samples)]
        assert changes[0][0] == 'Standing' and changes == [changes[0], expected, changes[0]], (seat, changes)
    assert any(v[4] for v in trace['control'] if v[1] == expected[0]), (seat, '缺失攻击框')
    start = next(v for v in trace['control'] if v[1] == expected[0])
    assert start[0] == role['press'][0][0], (seat, start)
    assert start[5] == remaining < trace['control'][0][5], (seat, remaining, start)
    assert len(trace['mp']) >= 2 and trace['mp'][1][1] == remaining, (seat, remaining, trace['mp'])
    # 前踢只由控制席读取方向并设置速度。观察席按实际到包时间恢复，收尾时两席位置应相同。
    samples = data['frames']
    origin = samples[0][1][seat]['position']
    last = samples[-1][1]
    assert last[seat]['position'] == last[1-seat]['others'][0]['position'], (seat, '角色落点不同')
    return [[v-u for v, u in zip(rows[seat]['position'], origin, strict=True)] for _, rows in samples]


def party(base, other, pair_names=None):
    """默认核对输入表列出的所有双端场次。旧存档须显式指定它已采集的场次。"""
    fixtures = read(SUITE / 'fixtures/party.json')
    pairs = set(fixtures if pair_names is None else pair_names)
    assert pairs and pairs <= fixtures.keys(), pairs
    for folder in (base, other):
        recorded = {p.parent.name for p in folder.glob('*/session.json')}
        assert pairs <= recorded, (folder, '缺少双端场次', pairs - recorded)
    original = OriginalStateArguments()
    results = {}
    for pair in sorted(pairs):
        a, b = (read(folder / pair / 'session.json') for folder in (base, other))
        times = list(range(0, DURATION_MS + 1, STEP_MS))
        # 第一个 Ready 帧确定时间原点，下一帧才接受按键。早期存档没有记录固定按键序列。
        inputs = [[t, seat, {'KeyQ': any(lo <= t < hi for lo, hi in role['press'])}]
                  for t in times[1:] for seat, role in enumerate(fixtures[pair])]
        for session in (a, b):
            assert [ms for ms, _ in session['frames']] == times, (pair, '双端时间轴缺帧')
            if 'inputs' in session or any('action' in role for role in fixtures[pair]):
                assert session['inputs'] == inputs, (pair, '本次按键与输入表不同')
        for seat, role in enumerate(fixtures[pair]):
            old, new = (seat_trace(v, seat) for v in (a, b))
            assert old['events'] == new['events'], (pair, seat, old['events'], new['events'])
            for x, y in zip(old['control'], new['control'], strict=True):
                assert x == y, (pair, seat, x, y)
            assert [v[1:4] for v in old['observed']] == [v[1:4] for v in new['observed']], (old['observed'],new['observed'])
            # 观察端资源同步可能与动作切换分属两帧，独立比较全部数值跃迁。
            assert [v[1] for v in old['mp']] == [v[1] for v in new['mp']], (pair,seat,old['mp'],new['mp'])
            differences = [x[0] for x,y in zip(old['remote'],new['remote'],strict=True) if x != y]
            results[f'{pair}-{seat}'] = dict(events=old['events'], frames=len(old['control']),
                observer_detail=observer_detail(old, new), wire_detail=wire_detail(old, new),
                observer_sample_differences_ms=differences, mp_before=old['mp'], mp_after=new['mp'],
                packet_ms=[[x[0],y[0]] for x,y in zip(old['raw'],new['raw'],strict=True)],
                before=old['observed'], after=new['observed'], exact_wire=([v[2] for v in old['raw']]==[v[2] for v in new['raw']]),
                actor=[old['actor'],new['actor']], map=[old['map'],new['map']], seed=[old['seed'],new['seed']])
            if 'action' in role:
                before = single_action(a, old, seat, role, original)
                after = single_action(b, new, seat, role, original)
                assert before == after, (pair, seat, '控制席相对位移不同')
                results[f'{pair}-{seat}']['displacement'] = before[-1]
    assert len(results) == 2 * len(pairs)
    return results
