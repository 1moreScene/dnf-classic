"""从女枪炮师宽屏回放和双方的本地客户端流重建可复核的验收摘要。"""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import struct

from at_launcher_frames import verify as ancient
from at_launcher_grenade_frames import verify as grenade, verify_touch
from at_launcher_overheat_frames import verify as laser
from at_launcher_party_evidence import summarize


def scene(folder):
    """按留帧目录的实际画布核对所有女枪炮师技能帧，每个文件只计一次。"""
    detail = ancient(folder)
    scopes = {
        '97': detail['frames'],
        '39,41,62,71,93': laser(folder),
        '45,75': sum(r['frames'] for r in grenade(folder)),
        '45,75 touch': sum(map(len, verify_touch(folder).values())),
    }
    heavy = 0
    for i in (0, 1):
        for skill, suffix in [(12, ''), (12, '-up'), (13, ''), (36, ''), (40, ''), (73, '')]:
            prefix = f'{skill}-3-0-{i}{suffix}'
            data = json.loads((folder / f'{prefix}.json').read_text())
            assert data['job'] == 5 and data['end'] == [0] * 4 and not data['layers_end']
            for frame in data['frames']:
                assert (folder / f"{prefix}-{frame['t']}.png").is_file()
                heavy += 1
    scopes['12,13,36,40,73'] = heavy
    widths = Counter()
    images = {}
    for path in sorted(folder.rglob('*.png')):
        raw = path.read_bytes()
        width, height = struct.unpack_from('>II', raw, 16)
        assert raw.startswith(b'\x89PNG\r\n\x1a\n') and height == 480
        assert width == (1067 if path.name.startswith('97-1067-') else 854), path
        widths[width] += 1
        images[path.relative_to(folder).as_posix()] = sha256(raw).hexdigest()
    assert len(images) == sum(scopes.values()), (len(images), scopes)
    return dict(scopes=scopes, widths=widths, frames=len(images), timing=detail['runs'],
                digest=sha256(json.dumps(images, sort_keys=True).encode()).hexdigest())


def party(folder):
    """保留两端相同的身份和攻击时序，单列技能环、摇杆与冷却实测结果。"""
    record = summarize(folder)
    assert len(set(record['pids'])) == 3
    total = 0
    for skill in record['skills']:
        _, reported, actual = skill['assigned']
        assert reported == actual and actual < skill['before']
        left, right = skill['objects']
        assert {k: v[0] for k, v in left.items()} == {k: v[0] for k, v in right.items()}
        assert all(s[1:3] == ['Standing', []] for s in skill['final'])
        total += len(left)
        assert skill['removed'][-1][1] == total
    assert record['removals'] == total
    touch = folder / 'touch.json'
    if touch.is_file():
        events = json.loads(touch.read_bytes())
        rings = events['last']['rings']
        assert events['simultaneous'] and events['last']['mode'] == 'idle'
        assert all(not r['locked'] and not r['pressed'] for r in rings)
        record['pad'] = {k: events[k] for k in ('presses', 'simultaneous', 'charged')}
        record['pad']['remaining_ms'] = {s['id']: s['remaining_ms'] for r in rings for s in r['slots'] if s}
        record['pad']['sha256'] = sha256(touch.read_bytes()).hexdigest()
    return record


def main():
    """指定同一次测试所用的留帧目录和三组会话，输出只记录参与验证的运行数据。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('frames', type=Path)
    parser.add_argument('sessions', type=Path, nargs=3)
    args = parser.parse_args()
    runs = [party(p) for p in args.sessions]
    assert all(r['programs'] == runs[0]['programs'] for r in runs)
    assert {r['caster'] for r in runs if 'pad' not in r} == {0, 1}
    assert sum('pad' in r for r in runs) == 1
    print(json.dumps(dict(scene=scene(args.frames), sessions=runs), ensure_ascii=False, separators=(',', ':')))


if __name__ == '__main__':
    main()
