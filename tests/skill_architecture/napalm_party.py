"""复用真实频道，核对男女弹药状态 28 → 8、四字节 1Ah、运动和定点 15h、子物件 17h。"""
import argparse
from itertools import groupby
import json
from pathlib import Path
import struct

import run
import party

# 以本机双端首次复现的按键时间为样本，分别覆盖提前松键和持续蓄力。
ROLES = [
    {'job': 2, 'growth': 20, 'skills': [[53, 1]], 'press': [[400, 920]]},
    {'job': 5, 'growth': 20, 'skills': [[53, 1]], 'press': [[1600, 2400]]},
]


def receive(session, seat):
    """保留报文原文。运动 15h 的位置是掩码后的三个 DWORD，定点子物件用三个 WORD。"""
    record = run.compare.seat_trace(session, seat)
    events = record['events']
    assert [name for name, _ in events] == ['USE', 'STATE', 'STATE', 'EFFECT', 'CREATE', 'STATE']
    assert bytes.fromhex(events[1][1])[4:] == bytes([28, 2, 0, 1, 53])
    assert bytes.fromhex(events[2][1])[4:] == bytes([8, 2, 0, 1, 1])
    release = bytes.fromhex(events[3][1])
    assert len(release) == 13 and struct.unpack_from('<BI', release, 4) == (53, 4)
    origin = session['frames'][0][1][seat]['position']
    packet = bytearray.fromhex(record['payloads'][4])
    projectile, child = [(22209, 22210), (22258, 22259)][seat]
    assert packet[21] and struct.unpack_from('<H', packet, 11)[0] == projectile
    struct.pack_into('<H', packet, 3, seat)
    relative = [v - p for v, p in zip(struct.unpack_from('<iii', packet, 26), origin, strict=True)]
    struct.pack_into('<iii', packet, 26, *relative)
    events[4][1] = packet.hex()
    # 既有比较只追到角色直接创建的对象。这里再沿母弹身份追一次爆炸和对应的注销。
    created = None
    order = {}
    for index, (ms, source, seq, actor, op, body, raw, retry) in enumerate(session['packets']):
        if retry or source != seat or actor != record['actor'] or ms < 0:
            continue
        order[ms, seq, raw] = index
        data = bytearray.fromhex(body)
        if op == party.Peer.CREATE and data[1:5] == packet[17:21]:
            assert created is None and not data[21] and struct.unpack_from('<H', data, 11)[0] == child
            created = data[17:21]
            offset = [v - p for v, p in zip(struct.unpack_from('<hhh', data, 23), origin, strict=True)]
            struct.pack_into('<hhh', data, 23, *offset)
        elif op != party.Peer.REMOVE or data != created:
            continue
        events.append([party.Peer(op).name, data.hex()])
        record['payloads'].append(body)
        record['raw'].append([ms, seq, raw])
    assert [name for name, _ in events[6:]] == ['CREATE', 'REMOVE']
    # 还原聚合包内的真实顺序，同一毫秒内不能把爆炸排序到角色回站立之后。
    rows = sorted(zip(record['raw'], events, record['payloads'], strict=True), key=lambda r: order[tuple(r[0])])
    record['raw'], record['events'], record['payloads'] = map(list, zip(*rows, strict=True))
    record['release'] = struct.unpack_from('<i', release, 9)[0]
    record['offset'] = relative
    record['gap'] = record['observed'][2][0] - record['observed'][1][0]
    record['objects'] = [key for key, _ in groupby(v[3] for v in record['remote'])]
    assert record['objects'] == [[], [projectile], [projectile, child], [projectile]], (seat, record['objects'])
    return record


def compare(before, after):
    """角色动作与物件列表可能同帧到达。分别核对全部跃迁，另存组合状态及原始采样差。"""
    sessions = [run.compare.read(path / 'session.json') for path in (before, after)]
    times = list(range(0, party.DURATION_MS + 1, party.STEP_MS))
    inputs = [[t, seat, {'KeyQ': any(lo <= t < hi for lo, hi in role['press'])}]
              for t in times[1:] for seat, role in enumerate(ROLES)]
    for session in sessions:
        assert [t for t, _ in session['frames']] == times and session['inputs'] == inputs
    out = {}
    for seat in range(len(ROLES)):
        a, b = [receive(data, seat) for data in sessions]
        for field in ('control', 'events', 'objects', 'offset', 'release'):
            assert a[field] == b[field], (seat, field)
        for columns in ((1, 2), (4,)):
            changes = [[key for key, _ in groupby(tuple(v[i] for i in columns) for v in r['remote'])]
                       for r in (a, b)]
            assert changes[0] == changes[1], (seat, columns, changes)
        out[seat] = {k: [a[k], b[k]] for k in ('actor', 'map', 'seed', 'gap', 'observed', 'mp')}
        out[seat].update(wire_detail=run.compare.wire_detail(a, b), control_frames=len(a['control']),
                         events=a['events'], release=a['release'], offset=a['offset'],
                         observer_detail=run.compare.observer_detail(a, b),
                         packet_ms=[[x[0], y[0]] for x, y in zip(a['raw'], b['raw'], strict=True)],
                         same_observed_order=[r[1:4] for r in a['observed']] == [r[1:4] for r in b['observed']],
                         observer_sample_differences_ms=[x[0] for x, y in zip(a['remote'], b['remote'], strict=True)
                                                         if x != y])
    return out


def main():
    """采集目录必须不存在。比较时不重启客户端，不覆盖任一份原始记录。"""
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument('--record', type=Path)
    group.add_argument('--compare', type=Path, nargs=2)
    args = parser.parse_args()
    if args.record:
        party.session(args.record.resolve(), ROLES, party.DURATION_MS)
    else:
        print(json.dumps(compare(*args.compare), indent=2))


if __name__ == '__main__':
    main()
