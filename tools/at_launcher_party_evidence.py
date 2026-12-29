"""从两个正式客户端的状态变化和已公布物件汇总 MP、HP 与注销，保留席位和原始日志指纹。"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import struct


def summarize(directory):
    """每个小节以施放者为第一项，观察者为第二项，角色号按真实席位记录。"""
    directory = Path(directory)
    raw = (directory / 'events.jsonl').read_bytes()
    header, start, *samples = [json.loads(row) for row in raw.splitlines()]
    actor = header['caster']
    result = dict(session=directory.name, sha256=sha256(raw).hexdigest(),
                  programs={Path(k).name: v for k, v in header['binaries'].items()},
                  pids=header['pids'], caster=actor, actors=start['actors'],
                  by_seat=[actor, 1-actor], initial=[s['mobs'] for s in start['initial']],
                  skills=[])
    previous = start['initial']
    for sid in header['skills']:
        rows = [(time, pair) for skill, time, pair in samples if sid == skill]
        assert rows, (directory, sid)
        skill = dict(id=sid, before=previous[0]['mp'], assigned=None, mp=[], owners=[], hp=[], hits=[],
                     objects=[{}, {}], removed=[], final=[])
        for t, pair in rows:
            if any(a['mp'] != b['mp'] for a, b in zip(previous, pair, strict=True)):
                skill['mp'].append([t, pair[0]['mp'], pair[1]['mp']])
            if pair[0]['skill_mp'] != previous[0]['skill_mp']:
                skill['assigned'] = [t, pair[0]['skill_mp'], pair[0]['mp']]
            for i, (old, cur) in enumerate(zip(previous, pair, strict=True)):
                side = result['by_seat'][i]
                if cur['peer_hits'] != old['peer_hits'] or cur['hits'] != old['hits']:
                    skill['hits'].append([t, side, cur['peer_hits'], cur['hits']])
                if i == 1 and old['removals'] != cur['removals']:
                    skill['removed'].append([t, cur['removals']])
                prior = {tuple(m[0]): m for m in old['mobs']}
                for uid, _, owner, hp, confirmed in cur['mobs']:
                    old_owner, old_hp, old_confirmed = prior[tuple(uid)][2:]
                    if old_owner != owner:
                        skill['owners'].append([t, side, uid, old_owner, owner])
                    if old_hp != hp or confirmed != old_confirmed:
                        active = [[o[0], o[2]] for o in cur['objects'] if o[3]]
                        skill['hp'].append([t, side, uid, owner, old_hp, hp, confirmed, active])
                for obj, ident, phase, enabled in cur['objects']:
                    ref = f'{ident[0]}/{ident[1]}'
                    record = skill['objects'][i].setdefault(ref, [obj, t, []])
                    phase_info = [phase, enabled]
                    if not record[2] or record[2][-1][1:] != phase_info:
                        record[2].append([t, *phase_info])
            previous = pair
        skill['final'] = [[s['mp'], s['state'], s['live'], s['peer_hits'], s['hits']] for s in previous]
        result['skills'].append(skill)
    result['mobs'] = [s['mobs'] for s in previous]
    result['removals'] = previous[1]['removals']
    result['screens'] = {}
    for file in sorted(directory.glob('*.png')):
        image = file.read_bytes()
        assert image.startswith(b'\x89PNG') and struct.unpack_from('>II', image, 16) == (854, 480)
        result['screens'][file.name] = sha256(image).hexdigest()
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('folders', type=Path, nargs='+')
    args = parser.parse_args()
    for folder in args.folders:
        print(json.dumps(summarize(folder), ensure_ascii=False, separators=(',', ':')))
