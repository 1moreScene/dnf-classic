"""逐场验收 H。区分真实包正文、采样时间、投射物归属、怪物轨迹、共享时钟与原始失败。"""
import argparse
from contextlib import nullcontext
from pathlib import Path
import shutil
import struct
from unittest.mock import patch

import phase6_h_build as build
import phase6_h_clock as clock
import phase6_h_net as net
import phase6_h_step as step
import phase6_live as live
import phase6_live_check as check
from phase6_live_check import Peer, Domain
import run

TAGS = build.TAGS
C = build.P / 'controlled'
CONTROL = ('motion','frame','state','mp','hp','position','facing','attack_boxes','passive_object_states')
PEER = ('motion','state','mp','hp','position','facing','received_removals','passive_object_states')


def signatures(events, actors):
    """按实际发包顺序提取角色及光电鳗。只在检验真实归属后把角色 ActorId 映射回座次。"""
    result = []
    for _, t, seat, op, b in events:
        if op in (Peer.STATE, Peer.USE, Peer.CREATE):
            i = int(op == Peer.CREATE)
            if struct.unpack_from('<H', b, i)[0] != Domain.CHARACTER:
                continue
            assert struct.unpack_from('<H', b, i + 2)[0] == actors[seat]
            b = b[:i+2] + struct.pack('<H', seat) + b[i+4:]
        elif op in (Peer.REMOVE, Peer.HIT, Peer.DAMAGE):
            if struct.unpack_from('<H', b)[0] != 0xf001:
                continue
        else:
            continue
        result.append([t,seat,op,b.hex()])
    return result


def draws(folder, data, mode, messages):
    """逐次核对两个进程的时钟和 13h 取值。共享地址只在各自进程内追踪。"""
    saved = run.compare.read(folder / 'random.json')
    assert saved == dict(mode=mode, files=run.manifest(folder, ['draws-*.tsv']))
    assert sorted(saved['files']) == sorted(f'draws-{pid}.tsv' for pid in data['pids'][1:])
    result = []
    for s, pid in enumerate(data['pids'][1:]):
        rows = []
        for line in (folder / f'draws-{pid}.tsv').read_text().splitlines():
            t, key, path, n, prev, elapsed, current, value = line.split('\t')
            rows.append([int(t),key,path.split('crates/game/src/')[-1],int(n),int(prev),int(elapsed),int(current),int(value)])
        assert rows
        hits = [i for i, row in enumerate(rows) if row[0] > 0 and row[2].endswith('global/network.rs')]
        seeds = [int.from_bytes(bytes.fromhex(b)[23:25], 'little') for _,seat,op,b in messages
                 if op == Peer.HIT and seat == s]
        assert [rows[i][7] & 0xffff for i in hits] == seeds, (hits, seeds)
        elapsed = [row for row in rows if row[5]]
        if mode == 'all':
            assert not elapsed
        shared = [row for row in rows if hits and row[1] == rows[hits[0]][1]
                  and rows[hits[0]][0] <= row[0] <= rows[hits[-1]][0]]
        sequence = [[r[0], *r[2:]] for r in shared]
        result.append(dict(total=len(rows), time_added=len(elapsed), hits=[rows[i] for i in hits],
                           shared=sequence, clocks=[r for r in sequence if r[4]]))
    return result


def track_check(folder, data, actors, original, motion):
    """逐帧查两席所有存活怪物。只在独立扣血后停止对该席目标的活体采样。"""
    samples = net.samples(original,motion)
    assert run.compare.read(folder / 'track.json') == samples
    counts = []
    for seat in (0,1):
        count = 0
        for t, rows in data['frames']:
            monsters = rows[seat]['battle']['monsters']
            assert len(monsters) == 4 and {str(m['uid']) for m in monsters} == set(samples[str(t)])
            for m in monsters:
                assert m['index'] == m['level'] == 1 and m['max_hp'] == 44
                if not m['hp']:
                    continue
                expected = samples[str(t)][str(m['uid'])]
                assert m['hp'] == 44 and m['master'] == actors[expected['seat']], (folder,t,seat,m)
                for key in ('position','frame','state'):
                    assert m[key] == expected[key], (folder,t,seat,key,m,expected)
                count += 1
        counts.append(count)
    return counts


def inspect(bins, folder, orig, decoder, mode, seed, motion, tag):
    """复核数据来源、两席装备和场景，保留未对齐的真实采样。"""
    case = net.spec()
    expected = build.verify(bins / tag, tag)
    recorded = run.compare.read(bins / tag / 'program.json')['inputs']
    dependencies = build.replay_inputs(bins / tag, recorded, net.dependencies())
    with (patch.object(live,'BINS',{v:bins / v for v in TAGS}),
          patch.object(live,'executables',lambda version: expected)):
        stamp, data, actors = check.capture(folder,tag,case,inputs=dependencies)
    assert stamp['version'] == tag and stamp['exe'] == expected
    assert stamp['build'] == run.digest(bins / tag / 'program.json')
    assert stamp['seed'] == seed and stamp['motion'] == motion
    assert stamp['track'] == run.manifest(folder, ['track.json'])
    assert data['inputs'] == orig['before']['inputs'] == orig['after']['inputs']
    assert data['inventory'] == orig['before']['inventory'] == orig['after']['inventory']
    ref = orig['before']['frames'][0][1]
    number = orig[seed]['frames'][0][1][1]['start']['map_random_seed']
    assert int(stamp['env']['DNF_H_SEED']) == number
    first = data['frames'][0][1]
    assert [r['position'] for r in first] == [r['position'] for r in ref]
    for t, rows in data['frames']:
        for s, r in enumerate(rows):
            assert r['start'] == dict(ref[s]['start'],map_random_seed=number)
            assert r['map_path'] == ref[s]['map_path'] and r['boss'] == ref[s]['boss']
            other = rows[1-s]['others'][0]
            assert r['worn'] == other['worn'] == ref[s]['worn'] and not other['equipment']
    events = check.packets(data,actors)
    trace = signatures(events,actors)
    report = dict(name=folder.name, actors=actors, seed=number, images=2*len(data['captures']),
                  database=data['database'], frames=len(data['frames']), messages=trace,
                  hash=run.digest(folder / 'session.json'), programs=stamp['exe'],
                  equipment=[r['worn'] for r in first], retries=sum(p[7] for p in data['packets']))
    if mode == 'step':
        starts = run.compare.read(folder / 'starts.json')
        assert starts == run.manifest(folder,['frames-*.tsv'])
        assert sorted(starts) == sorted(f'frames-{pid}.tsv' for pid in data['pids'][1:])
        pair = []
        for pid in data['pids'][1:]:
            lines = [r.split('\t') for r in (folder / f'frames-{pid}.tsv').read_text().splitlines()]
            series = [[int(t),int(value)] for t,_,_,value in lines]
            assert [t for t,_ in series] == [t for t,_ in data['frames']]
            pair.append(series)
        assert pair[0] == pair[1]
        report['starts'] = pair[0]
    if motion == 'native':
        if mode:
            log = run.compare.read(folder / 'random.json')
            assert log['mode'] == mode and log['files'] == run.manifest(folder, ['draws-*.tsv'])
            assert len(log['files']) == 2
            assert all(int(line.split('\t')[5]) == 0 for f in log['files']
                       for line in (folder/f).read_text().splitlines())
        report['initial'] = [m['position'] for m in first[1]['battle']['monsters']]
        return data, report
    report['living'] = track_check(folder, data, actors, orig, motion)
    found = check.objects(data,events,actors,decoder)
    assert len(found) == 3 and all(o['template'] == check.LIGHT and o['seat'] == 1 for o in found.values())
    assert all(o['xyz'] == [574,253,60] for o in found.values())
    report['objects'] = list(found.values())
    report['action'] = check.actions(data,events,actors,found,1,decoder,False,cast=case['press'][1])
    report['contacts'] = check.contacts(data,events,found,actors,False)
    hits = report['contacts']
    assert len(hits) == (2 if motion == 'before' else 0)
    assert all(h['seat']==1 and h['damage']['seat']==0 and h['damage']['loss']==44 and h['damage']['hp']==0 for h in hits)
    observed = [(s,op,b) for _,s,op,b in trace if op != Peer.DAMAGE]
    reference = orig[motion]
    old_actors = [r['others'][0]['actor'] for r in reversed(reference['frames'][0][1])]
    prev = signatures(check.packets(reference,old_actors),old_actors)
    # H 原报文的 13h 只比较接触、归属及 STUCK。末尾两字节随机值在同条件两版间另行全量核对。
    assert [(s,op,b[:46] if op == Peer.HIT else b) for s,op,b in observed] == [
        (s,op,b[:46] if op == Peer.HIT else b) for _,s,op,b in prev if op != Peer.DAMAGE]
    assert len(trace) == len(prev)
    for (_,rows), (_,old) in zip(data['frames'],reference['frames'],strict=True):
        for seat in (0,1):
            assert all(rows[seat][k] == old[seat][k] for k in CONTROL)
    if mode:
        report['draws'] = draws(folder, data, 'all' if mode == 'step' else mode, trace)
        if mode == 'step' and hits:
            source = report['draws'][1]
            first, second = source['hits']
            seeds = dict(report['starts'])
            assert first[4] == seeds[first[0]]
            # 第二次 13h 前还有一次角色随机抽取。核对它沿用本帧起点且没有第三方插入。
            shared = source['shared']
            slot, = [i for i,row in enumerate(shared) if row[0]==second[0] and row[1].endswith('global/network.rs')]
            prior = shared[slot-1]
            assert prior[0]==second[0] and prior[1].endswith('character/damage.rs')
            assert prior[3] == seeds[second[0]] and prior[5] == second[4]
    return data, report


def differences(a, b):
    """列出原始收发差、截图差和观察席采样差。按怪物身份检查两个角色各自看到的轨迹。"""
    result = {k:check.delta(a[k], b[k]) for k in ('frames','packets','inventory','inputs')}
    for name,fields in [('control',CONTROL),('peer',PEER)]:
        result[name] = [{k:check.delta(*[[check.actor_row(rows,s,s if name=='control' else 1-s)[k]
                          for _,rows in d['frames']] for d in (a,b)]) for k in fields} for s in (0,1)]
    result['monster'] = []
    for seat in (0,1):
        paths = []
        for d in (a,b):
            paths.append([[(m['uid'],m['position'],m['state'],m['frame'],m['hp'])
                          for m in rows[seat]['battle']['monsters']] for _,rows in d['frames']])
        result['monster'].append(check.delta(*paths))
    return result


def compare(bins, root, dest, original, decoder, mode, seed, motion):
    """按全量技能正文和次序对照两版，同一控制条件的 13h 末尾随机值和 14h 也必须一致。"""
    name = '-'.join(k for k in (mode,seed,motion) if k)
    folders = [root/(name.removeprefix('step-')+'-'+v) for v in TAGS]
    pairs = [inspect(bins,f,original,decoder,mode,seed,motion,v) for f,v in zip(folders,TAGS,strict=True)]
    (a,ra),(b,rb) = pairs
    assert a['database'] != b['database'] and a['inputs'] == b['inputs']
    assert ra['programs']['dnf-client'] != rb['programs']['dnf-client']
    assert ra['programs']['dnf-server'] != rb['programs']['dnf-server']
    assert ra['equipment'] == rb['equipment'] and ra['seed'] == rb['seed']
    left,right = [r['messages'] for r in (ra,rb)]
    delta = differences(a,b)
    delta['timed'] = check.delta(left,right)
    delta['bodies'] = check.delta([p[1:] for p in left],[p[1:] for p in right])
    delta['strict'] = all(a[k] == b[k] for k in ('frames','packets','inventory','inputs'))
    screens = [{k:v for k,v in run.compare.read(f/'hashes.json').items() if k.endswith('.png')} for f in folders]
    common = screens[0].keys() & screens[1].keys()
    delta['images'] = dict(same=sorted(p for p in common if screens[0][p]==screens[1][p]),
                           different=sorted(p for p in common if screens[0][p]!=screens[1][p]),
                           unpaired=sorted(screens[0].keys() ^ screens[1].keys()))
    report = dict(sessions=[ra,rb], delta=delta)
    live.dump(dest / (name+'.json'),report)
    print(root.name,name,'完整正文差',delta['bodies']['count'],'含时刻差',delta['timed']['count'],
          '整场',delta['strict'],'相同图',len(delta['images']['same']),'/',len(common),flush=True)
    if motion != 'native':
        assert not any(v['count'] for seat in delta['control'] for v in seat.values())
        if mode in ('all','step','local'):
            for r in (ra,rb):
                assert [v[0] for v in r['draws'][1]['hits']] == ([4760,7440] if motion=='before' else [])
        if mode == 'step' or motion == 'after':
            assert [p[1:] for p in left] == [p[1:] for p in right]
        else:
            # 初始化一次和只固定系统时钟两轮均留作失败样本。必须精确检出第二条 13h、14h 的正文差。
            diffs = [(x,y) for x,y in zip(left,right,strict=True) if x[1:]!=y[1:]]
            assert [x[1:3] for x,y in diffs] == [[1,Peer.HIT],[0,Peer.DAMAGE]]
            for x,y in diffs:
                assert x[1:3] == y[1:3]
                assert x[3][:44] == y[3][:44] == [m[3][:44] for m in left if m[2]==Peer.HIT][-1]
                if x[2] == Peer.HIT:
                    assert x[3][:46] == y[3][:46]
                else:
                    assert x[3][52:] == y[3][52:]
    return report


def main():
    """逐次写入全新目录。对照未齐全的试跑只可用于排查。"""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output',type=Path)
    parser.add_argument('--trial',action='store_true')
    args = parser.parse_args()
    dest = args.output.resolve()
    dest.mkdir()
    shutil.copy2(__file__, dest)
    decoder = check.OriginalStateArguments()
    original = {v:build.history(v) for v in TAGS}
    reports = {}
    for mode in (None,'all','local','step'):
        bins, root = (C/'build-4',C/'net-3') if mode else (C/'build-3',C/'net-2')
        if mode == 'step':
            bins, root = C/'build-5',C/'net-4'
        context = step.fixed() if mode == 'step' else (clock.fixed(mode) if mode else nullcontext())
        with context:
            for motion in (*TAGS,'native'):
                if mode == 'step' and motion == 'native':
                    continue
                for seed in TAGS:
                    if mode == 'local' and (motion,seed) != ('before','before'):
                        continue
                    suffix = '-'.join(k for k in (mode,seed,motion,'after') if k)
                    if args.trial and not (root/suffix.removeprefix('step-')/('random.json' if mode else 'hashes.json')).exists():
                        continue
                    reports[mode,seed,motion] = compare(bins,root,dest,original,decoder,mode,seed,motion)
    if args.trial:
        return
    assert len(reports) == 17
    all_runs = [r for p in reports.values() for r in p['sessions']]
    assert len({r['database'] for r in all_runs}) == len(all_runs) == 34
    for motion in TAGS:
        # 互换房间种子，仍须保留相同轨迹下的完整技能报文。
        groups = [[m[1:] for m in r['messages']] for s in TAGS for r in reports['step',s,motion]['sessions']]
        assert all(g==groups[0] for g in groups)
    starts = [r['starts'] for r in all_runs if 'starts' in r]
    assert len(starts)==8 and all(row == starts[0] for row in starts)
    for r in reports['local','before','before']['sessions']:
        assert r['draws'][1]['clocks']
    with (dest/'sessions.tsv').open('x') as out:
        print('场次','种子','角色','临时库','帧','宽屏图','13h 目标与随机值','14h 原伤/实扣/剩余','会话摘要',sep='\t',file=out)
        for r in all_runs:
            hits = [struct.unpack_from('<H',bytes.fromhex(b),6) + (int.from_bytes(bytes.fromhex(b)[23:25],'little'),)
                    for _,_,op,b in r['messages'] if op==Peer.HIT]
            losses = [struct.unpack_from('<iii',bytes.fromhex(b),22) for _,_,op,b in r['messages'] if op==Peer.DAMAGE]
            print(r['name'],r['seed'],r['actors'],r['database'],r['frames'],r['images'],hits,losses,r['hash'],sep='\t',file=out)
    print('独立临时库',len(all_runs),'时点',sum(r['frames'] for r in all_runs),'宽屏图',sum(r['images'] for r in all_runs))


if __name__ == '__main__':
    main()
