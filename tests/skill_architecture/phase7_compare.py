"""核验正式程序实录。保留时序漂移和每场失败，不用后一次覆盖第一次。"""
from unittest.mock import patch
import argparse
import json
import os
import struct
import traceback
import run
import phase7
import phase6_party
import napalm_party
import party


def compare_case(left,right,name):
    """复用原用例断言，运动物件保留原掩码和参数，单独检查手雷蓄力。"""
    if name=='napalm':
        return napalm_party.compare(left/name,right/name)
    if name in phase6_party.PAIRS:
        return phase6_party.compare_pairs(left,right,[name])
    if name in run.compare.read(run.SUITE/'phase7/fixtures/party.json'):
        with patch.object(phase6_party,'SUITE',run.SUITE/'phase7'):
            return phase6_party.compare_pairs(left,right,[name])
    return run.compare.party(left,right,[name])


def free_recording(folder, name):
    """只有正式频道采集器登记的自由时序实录才能分场复放。固定时钟、固定代理仍走严格比较。"""
    return ((folder/'results.json').is_file()
            and not any((folder/(name+suffix)).exists() for suffix in ('.flush.json', '.udp.json'))
            and not (folder/name/'track.json').exists())


def replay_objects(folders, output):
    """保留两场的原始差异，用同一个 Rust 测试程序逐场核对输入、动作和完整物件生命周期。"""
    paths = [(folder/'objects/session.json').resolve() for folder in folders]
    times = list(range(0, party.DURATION_MS+1, party.STEP_MS))
    roles = phase6_party.PAIRS['objects']
    traces = []
    for folder, path in zip(folders, paths, strict=True):
        saved = run.compare.read(folder/'results.json')
        assert 'objects' not in saved['failed']
        assert run.digest(path) == saved['files']['objects/session.json']
        assert run.compare.read(folder/'stamp.json')['roles']['objects'] == roles
        scene = run.compare.read(path)
        assert [t for t, _ in scene['frames']] == times
        assert scene['inputs'] == [[t, seat, {'KeyQ': any(a <= t < b for a, b in role['press'])}]
                                   for t in times[1:] for seat, role in enumerate(roles)]
        traces.append([phase6_party.moving_trace(scene, seat) for seat in range(len(roles))])
    log = run.execute(run.ROOT, output, 'objects-replay',
                      [*run.cargo('test'), '-p', 'dnf-game', '--lib', 'random_shoot_free_recording',
                       '--', '--ignored', '--nocapture'],
                      DNF_RANDOM_SHOOT_SESSIONS=os.pathsep.join(map(str, paths)))
    [results] = [json.loads(line.removeprefix('RANDOM_SHOOT ')) for line in log.splitlines()
                 if line.startswith('RANDOM_SHOOT ')]
    assert [(r['session'],r['seat']) for r in results] == [
        (str(path),seat) for path in paths for seat in range(len(roles))]
    differences = []
    # Rust 逐条复放这四种消息。其余事件（含命中、扣血）仍按原比较器核对顺序与正文。
    peer = party.Peer
    replayed = {op.name for op in (peer.USE, peer.STATE, peer.CREATE, peer.REMOVE)}
    for seat, (old, new) in enumerate(zip(*traces, strict=True)):
        assert [v[1] for v in old['mp']] == [v[1] for v in new['mp']]
        assert ([e for e in old['events'] if e[0] not in replayed] ==
                [e for e in new['events'] if e[0] not in replayed])
        differences.append(dict(seat=seat, maps=[old['map'],new['map']],
            equal={k: old[k] == new[k] for k in ('events','control','remote','payloads')},
            events=[old['events'],new['events']]))
    return dict(mode='free', replay=results, comparison=differences)


def inspect(folder,case):
    """逐包保留发射者、父件、双标识与到达时点，重传单独记录。"""
    scene=run.compare.read(folder/case/'session.json')
    server=run.compare.read(folder/(case+'.server.json'))
    assert server[0]==case and server[-1]==scene['pids'][0] and len(set(scene['pids']))==3
    images=list((folder/case).glob('*.png'))
    assert len(images)==8 and all(struct.unpack_from('>II',p.read_bytes(),16)==(854,480) for p in images)
    records=[]
    for ms,s,seq,actor,op,data,raw,retry in scene['packets']:
        if ms>=0 and op==party.Peer.CREATE:
            b=bytes.fromhex(data)
            records.append([ms,s,seq,actor,struct.unpack_from('<H',b,11)[0],b[1:5].hex(),b[17:21].hex(),b[21],retry])
    return records


def main():
    """一轮与同输入原始程序比较，各场分别留存结论和明细。"""
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument('left')
    ap.add_argument('right')
    ap.add_argument('out')
    ap.add_argument('names',nargs='*')
    ap.add_argument('--strict', action='store_true', help='自由时序也逐项比较两场的动作和报文')
    args=ap.parse_args()
    old,new,d=(phase7.P/k for k in [args.left,args.right,args.out])
    d.mkdir()
    a,b=(run.compare.read(x/'stamp.json') for x in [old,new])
    for key in ['moves','roles','inputs']:
        assert a[key]==b[key]
    failed=[]
    for key in args.names or a['roles']:
        try:
            objs=[inspect(path,key) for path in [old,new]]
            print(key, [[x[4] for x in rows if not x[-1]] for rows in objs],flush=True)
            phase7.write(d/(key+'.objects.json'),objs)
            if key.startswith('fight-'):
                outcomes=[run.compare.read(path/(key+'.damage.json')) for path in [old,new]]
                assert all(outcomes)
                phase7.write(d/(key+'.json'),outcomes)
            elif key == 'objects' and not args.strict and all(free_recording(p,key) for p in (old,new)):
                phase7.write(d/(key+'.json'),replay_objects((old,new),d))
            else:
                phase7.write(d/(key+'.json'),compare_case(old,new,key))
        except Exception:
            traceback.print_exc()
            failed.append(key)
    phase7.write(d/'summary.json',dict(left=args.left,right=args.right,failed=failed))
    assert not failed, failed


if __name__=='__main__':
    main()
