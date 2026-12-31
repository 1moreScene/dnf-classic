"""复用既有频道隔离与严格对照，单独登记第六阶段新增的职业组合。"""
import argparse
import json
import struct
from pathlib import Path
from unittest.mock import patch

import run
import party


SUITE = Path(__file__).resolve().parent / 'phase6'
PAIRS = run.compare.read(SUITE / 'fixtures/party.json')


stationary_trace = run.compare.seat_trace


def moving_trace(data, seat):
    """按 peer/passive.rs 将运动 15h 的坐标还原为相对发射点，保留掩码和所有运动参数。"""
    peer = party.Peer
    actor = data['frames'][0][1][1-seat]['others'][0]['actor']
    owner = struct.pack('<HH', party.Domain.CHARACTER, actor)
    origin = data['frames'][0][1][seat]['position']
    objects = set()
    remaining, added = [], {}
    for index, packet in enumerate(data['packets']):
        ms, source, seq, uid, op, payload, raw, retry = packet
        body = bytearray.fromhex(payload)
        if source != seat or retry or ms < 0:
            remaining.append(packet)
            continue
        if op == peer.CREATE and body[1:5] == owner and body[21]:
            assert body[0] == 0 and body[9:11] == bytes((1, 0)) and body[21] == 1
            assert len(body) >= 38 and body[22] & 15 == 0
            identity = bytes(body[17:21])
            assert identity not in objects
            objects.add(identity)
            struct.pack_into('<H', body, 3, seat)
            xyz = struct.unpack_from('<iii', body, 26)
            struct.pack_into('<iii', body, 26, *(v-p for v, p in zip(xyz, origin, strict=True)))
        elif op not in (peer.STATE, peer.REMOVE, peer.HIT, peer.DAMAGE) or bytes(body[:4]) not in objects:
            remaining.append(packet)
            continue
        assert uid == actor
        added[index] = ([ms, seq, raw], [peer(op).name, body.hex()], payload)
    # 原比较器继续逐帧检查角色、观察席和定点物件。按包内原始下标插回每个运动物件事件。
    record = stationary_trace(dict(data, packets=remaining), seat)
    if not added:
        return record
    rows = list(zip(record['raw'], record['events'], record['payloads'], strict=True))
    merged = []
    cursor = 0
    for index, (ms, source, seq, uid, op, payload, raw, retry) in enumerate(data['packets']):
        if index in added:
            merged.append(added[index])
        elif (cursor < len(rows) and not retry and source == seat and uid == actor
              and list(rows[cursor][0]) == [ms, seq, raw] and rows[cursor][2] == payload):
            merged.append(rows[cursor])
            cursor += 1
    assert cursor == len(rows) and len(merged) == len(added) + len(rows)
    record['raw'], record['events'], record['payloads'] = map(list, zip(*merged, strict=True))
    return record


def compare_pairs(before, after, pairs):
    """采用同一角色、报文、物件和观察顺序断言。只替换新增场次表及运动 15h 解析。"""
    with patch.object(run.compare, 'SUITE', SUITE), patch.object(run.compare, 'seat_trace', moving_trace):
        return run.compare.party(before, after, pairs)


def main():
    """每次采集到新目录，比较时只切换场次表，校验规则沿用原有双端驱动。"""
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument('--record', type=Path)
    group.add_argument('--compare', type=Path, nargs=2)
    parser.add_argument('--case', choices=PAIRS)
    args = parser.parse_args()
    pairs = [args.case] if args.case else list(PAIRS)
    if args.record:
        for name in pairs:
            party.session(args.record.resolve() / name, PAIRS[name], party.DURATION_MS)
    else:
        print(json.dumps(compare_pairs(*args.compare, pairs), indent=2))


if __name__ == '__main__':
    main()
