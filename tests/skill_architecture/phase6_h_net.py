"""隔离库和三进程逐场重放 H 的按键。交叉两条轨迹和两个房间种子，另可使用原 AI。"""
import argparse
import os
from pathlib import Path
from unittest.mock import patch

import phase6_guard as guard
import phase6_h_build as build
import phase6_live as live
import run
import party


def spec():
    """原始两场的输入顺序、角色配置、装备与技能必须相同。"""
    stamps = [run.compare.read(build.P / 'live' / ('h-' + v) / 'stamp.json') for v in build.TAGS]
    assert stamps[0]['case'] == stamps[1]['case']
    return stamps[0]['case']


def samples(history, motion):
    """用施法席每帧看到的位置及动作帧。面向按最近非零横向位移推定，未移动时朝右。"""
    baseline = history['before']['frames']
    roster = [baseline[0][1][1-s]['others'][0]['actor'] for s in range(2)]
    result, previous, masters = {}, {}, {}
    for (t, rows), (other, controls) in zip(history[motion]['frames'], baseline, strict=True):
        assert t == other
        for m in controls[1]['battle']['monsters']:
            if m['hp'] > 0:
                masters[m['uid']] = roster.index(m['master'])
        for m in rows[1]['battle']['monsters']:
            uid = m['uid']
            if m['hp'] <= 0:
                continue
            assert m['state'] in ('Waiting', 'Moving') and m['index'] == 1 and m['level'] == 1
            xyz = m['position']
            old = previous.get(uid)
            right = True if not old else old['right']
            if old and xyz[0] != old['position'][0]:
                right = xyz[0] > old['position'][0]
            previous[uid] = dict(position=xyz, right=right, state=m['state'], frame=m['frame'])
        assert len(previous) == 4
        # 目标在原记录中死亡后，按最后存活位置等待本场真实结算。文件中不含 HP、报文或判交结果。
        result[str(t)] = {str(uid): dict(row, seat=masters[uid]) for uid, row in previous.items()}
    return result


class Clock(guard.FixedKeys):
    """把已经对齐的双席逻辑时间交给测试中的轨迹采样器。"""

    def keys(self, t, seat, row):
        """同一帧只更新一次，绝不根据命中与否改变按键。"""
        if seat == 0:
            Path(os.environ['DNF_H_TICK']).write_text(str(t))
        return super().keys(t, seat, row)


def dependencies():
    """复用上一轮驱动并附加本次构建和采样脚本。"""
    before = run.compare.read(build.P / 'live/h-before/stamp.json')['inputs']
    assert run.manifest(run.ROOT, before) == before
    return {**before, **build.inputs(), **run.manifest(run.ROOT,['tests/skill_architecture/phase6_h_net.py'])}


def collect(binaries, dest, tag, seed, motion):
    """逐场独占临时存档和频道，保留前后程序哈希及每张宽屏截图。"""
    dest.mkdir()
    exe = build.verify(binaries / tag, tag)
    inputs = dependencies()
    original = {v: build.history(v) for v in build.TAGS}
    assert original['before']['inputs'] == original['after']['inputs']
    case = spec()
    first = original['before']['frames'][0][1]
    spawn = {str(r['job']): first[1-s]['others'][0]['actor'] for s, r in enumerate(case['roles'])}
    number = original[seed]['frames'][0][1][0]['start']['map_random_seed']
    variables = dict(DNF_H_SEED=str(number), DNF_H_TICK=str(dest / 'tick'))
    variables.update({'DNF_H_SPAWN_' + k: str(v) for k,v in spawn.items()})
    variables.update({'DNF_TEST_' + k.upper(): str(binaries / tag / ('dnf-' + k)) for k in ('server','client')})
    assert 'DNF_H_TRACK' not in os.environ
    if motion != 'native':
        live.dump(dest / 'track.json', samples(original, motion))
        variables['DNF_H_TRACK'] = str(dest / 'track.json')
    (dest / 'tick').write_text('0')
    live.dump(dest / 'stamp.json', dict(version=tag, case=case, exe=exe, inputs=inputs, env=variables,
              motion=motion, seed=seed, build=run.digest(binaries / tag / 'program.json'),
              track=run.manifest(dest, ['track.json'])))
    with (patch.dict(os.environ, variables), patch.object(live, 'BINS', {v: binaries / v for v in build.TAGS}),
          patch.object(party, 'prepare', guard.prepare), patch.object(live, 'Input', Clock)):
        live.collect(dest, case, None)
    assert inputs == dependencies() and exe == build.verify(binaries / tag, tag)
    live.dump(dest / 'hashes.json', run.manifest(dest, ['session.json', 'stamp.json', '*.png']))
    data = run.compare.read(dest / 'session.json')
    assert data['inputs'] == original['before']['inputs']
    print('saved', dest.name, number, [(p[0],p[1],p[4],p[5]) for p in data['packets']
          if p[0] >= 0 and not p[7] and p[4] in (0x13,0x14)], flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('build', type=Path)
    parser.add_argument('dest', type=Path)
    parser.add_argument('tag', choices=build.TAGS)
    parser.add_argument('seed', choices=build.TAGS)
    parser.add_argument('motion', choices=(*build.TAGS, 'native'))
    args = parser.parse_args()
    collect(args.build.resolve(), args.dest.resolve(), args.tag, args.seed, args.motion)
