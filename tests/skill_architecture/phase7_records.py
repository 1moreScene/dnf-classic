"""只读重验双端数据。输出另建，保留所有原始尝试、无正扣血和严格比较失败。"""
import argparse
import re
import struct
import sys
from pathlib import Path
import run
import phase7
import phase7_party
import phase7_compare as check
import phase6_party
import party
import contact_report
from compare import read

P = phase7.P


def live(path, programs):
    """核实独立服务及双客户端的程序摘要、驱动、记录指纹和宽屏图。"""
    stamp = read(path/'stamp.json')
    binaries = programs/'final-bin'
    assert stamp['executables'] == read(binaries/'identity.json')['executables']
    assert run.manifest(binaries,stamp['executables']) == stamp['executables']
    assert run.manifest(run.ROOT,stamp['inputs']) == stamp['inputs']
    saved = read(path/'results.json')
    assert run.manifest(path,saved['files']) == saved['files']
    for row in saved['sessions']:
        case = row[0]
        assert row == read(path/(case+'.server.json'))
        check.inspect(path,case)
        s = read(path/case/'session.json')
        count = 311 if case.startswith('fight-') else 251
        assert [t for t,_ in s['frames']] == [i * party.STEP_MS for i in range(count)]
        assert len(s['inputs']) == 2*(count-1)
    return dict(stamp=run.digest(path/'stamp.json'),files=len(saved['files']),
                sessions=len(saved['sessions']),failed=saved['failed'])


def health(row, target):
    """从实际怪物记录中读出目标双标识、当前控制者和生命。"""
    return next((m for m in row['battle']['monsters']
                 if struct.pack('<HH',*m['identity']).hex() == target),None)


def damage(path, case):
    """重跑原始 13h、14h 关联检查，并将结算席映射到目标实际掉血那一帧的控制者。"""
    scene = read(path/case/'session.json')
    key = case.removeprefix('fight-')
    roles = read(path/'stamp.json')['roles'][key]
    if key in ('upper_punch','c4'):
        record = contact_report.check(path/'encounters',key)
    else:
        record = phase7_party.melee(scene,roles,contact_report,party)
    assert record == read(path/(case+'.damage.json'))
    frames = scene['frames']
    out = []
    for r in record:
        for item in r.get('damage',r.get('applied')):
            when = item.get('ms',item.get('time'))
            hp = item.get('after',item.get('hp'))
            loss = item['loss']
            amount = item.get('amount',item.get('damage'))
            seat = item['controller']
            target = item['target']
            actor = frames[0][1][1-seat]['others'][0]['actor']
            observed = [(ms,m) for ms,states in frames if ms<=when
                        if (m:=health(states[seat],target)) is not None]
            transitions = [(ms,b['master']) for (_,a),(ms,b) in zip(observed,observed[1:])
                           if a['hp']-b['hp']==loss and b['hp']==hp]
            assert transitions and transitions[-1][1]==actor, (case,r,actor,transitions)
            final = [health(s,target)['hp'] for s in frames[-1][1]]
            assert final[0] == final[1] <= hp and loss > 0 and amount > 0
            out.append(dict(attack_seat=r['seat'],attacker=r['actor'],settlement_seat=seat,master=actor,
                            target=target,damage=amount,loss=loss,hp=hp,final=final[0],ms=transitions[-1][0],
                            reported=when))
    assert {v['attack_seat'] for v in out} == {0,1}
    return out


def clock(path, case):
    """核对地图、出生点、环境输入、运动轨迹及每席的原始随机记录。"""
    data = read(path/case/'session.json')
    source = read(P/'net-before'/case/'session.json')
    assert data['inputs'] == source['inputs']
    for a,b in zip(data['frames'][0][1],source['frames'][0][1],strict=True):
        for k in ('position','start','boss','map_index'):
            assert a[k]==b[k]
    sub = path/(case+'-inputs')
    meta = read(sub/'inputs.json')
    assert meta['files']==run.manifest(sub,meta['files'])
    env = meta['env'].copy()
    for k in ('DNF_H_TRACK','DNF_H_TICK'):
        actual = Path(env[k])
        assert actual.parent==sub
        env[k]=actual.name
    env['trajectory']=run.digest(sub/'track.json')
    env['flush']=read(path/(case+'.flush.json'))
    envelope=read(path/(case+'.udp.json'))
    env['driver']=envelope['driver']
    assert env['driver']==run.digest(run.SUITE/'phase7_interval.py')
    assert env['flush']['driver']==run.digest(run.SUITE/'phase7_flush.py')
    assert env['flush']['transport']==run.digest(run.ROOT/'crates/protocol/src/nudp.rs')
    assert env['flush']['wait_ms']==[140,60] and env['DNF_H_FREEZE']=='1'
    result=[]
    for pid in data['pids'][1:]:
        path_draws=sub/f'draws-{pid}.tsv'
        assert path_draws.name in meta['files']
        lines=[s.split('\t') for s in path_draws.read_text().splitlines()]
        # 内存地址和调用行随构建变化。调用文件、时刻、输入种子、时钟、输出种子和随机结果均保留。
        result.append([(v[0],v[2],*v[4:]) for v in lines])
    return env,result,data


def controlled(old, new, case):
    """原比较器另加两席全部角色帧、完整轨迹与未略去任何调用的随机记录。"""
    for path in (old,new):
        check.inspect(path,case)
    check.compare_case(old,new,case)
    left,right = [clock(path,case) for path in (old,new)]
    assert left[0]==right[0]
    output=[]
    for seat in (0,1):
        a,b=[phase6_party.moving_trace(r[2],seat) for r in (left,right)]
        for k in ('control','remote','events','map','seed'):
            assert a[k]==b[k],(case,seat,k)
        u,v=left[1][seat],right[1][seat]
        item=dict(seat=seat,frames=len(a['control']),events=len(a['events']),
                  random=[len(u),len(v)],identical=u==v)
        if u!=v:
            item['first_difference']=next((i for i,pair in enumerate(zip(u,v)) if pair[0]!=pair[1]),min(len(u),len(v)))
            item['at_zero']=[sum(x[0]=='0' for x in side) for side in (u,v)]
            item['after_zero_equal']=[r for r in u if r[0]!='0']==[r for r in v if r[0]!='0']
        output.append(item)
    return dict(env=left[0],seats=output)


def isolated():
    """只查本阶段创建的随机库名，不读写玩家数据。检查残留库、授权和活跃连接。"""
    sys.path.insert(0,str(run.ROOT/'tools'))
    import mysql_local
    ids={}
    for parent in (P,P/'accepted',P/'merged',P/'result'):
        for path in parent.glob('*/*.server.json'):
            if path.parent.is_symlink():
                continue
            case,name,addr,pid=read(path)
            assert re.fullmatch('dnf_test_[0-9a-f]{16}',name)
            assert name not in ids and addr[0]=='127.0.0.1' and addr[1]>0 and pid>0
            ids[name]=str(path.relative_to(P))
    with mysql_local.connect() as db,db.cursor() as cursor:
        cursor.execute('SELECT @@port')
        port=cursor.fetchone()[0]
        assert port==3308
        names=tuple(ids)
        for src,col in [('information_schema.schemata','schema_name'),('mysql.db','db'),
                        ('information_schema.processlist','db')]:
            cursor.execute(f'SELECT {col} FROM {src} WHERE {col} IN %s',(names,))
            assert not cursor.fetchall(),src
    return dict(port=port,databases=len(ids),servers=ids)


def main():
    """按原始和受控运行分开记录，保留原对空打未扣血的场次以及同输入重测。"""
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('round',choices=['merged','result'])
    parser.add_argument('out')
    parser.add_argument('--retry',nargs='*',default=[])
    parser.add_argument('--db',action='store_true')
    args=parser.parse_args()
    current=P/args.round
    dest=P/args.out
    dest.mkdir()
    old=P/'net-before'
    new=current/'net-after'
    paths={old:P.parent/'phase6',P/'net-before-r2':P.parent/'phase6',new:current}
    if args.retry:
        paths[current/'net-after-r2']=current
    summary=read(old/'stamp.json')
    for d,bins in paths.items():
        stamp=read(d/'stamp.json')
        assert all(stamp[k]==summary[k] for k in ('inputs','roles','moves'))
        report=live(d,bins)
        phase7.write(dest/(d.name+'.json'),report)
        print(d.name,report['sessions'],report['failed'],flush=True)
    for label,raw in [('before',old),('after',new)]:
        attempts=['fight-antiair'] if label=='before' else args.retry
        money={}
        for k in summary['moves']:
            case='fight-'+k
            directory=raw.with_name(raw.name+'-r2') if case in attempts else raw
            money[case]=damage(directory,case)
        phase7.write(dest/(label+'-damage.json'),money)
        print(label,sum(map(len,money.values())),'次正扣血',flush=True)
    checks={}
    for case in ('corona_baekho','objects','wall_aura','charge'):
        a=P/('charge-before' if case=='charge' else 'flush-before')
        b=current/('charge-after' if args.round=='merged' and case=='charge' else 'flush-after')
        for folder,bins in [(a,P/'controlled/before'),(b,current/'controlled/after')]:
            saved=read(bins/'program.json')
            stamp=read(folder/'stamp.json')
            assert stamp['inputs']==saved['inputs'] and stamp['roles']==summary['roles']
            assert stamp['executables']==saved['executables']==run.manifest(bins,saved['executables'])
            assert saved['sources']==read((paths[old] if folder==a else current)/'final-bin/identity.json')['sources']
        checks[case]=controlled(a,b,case)
        print(case,checks[case]['seats'],flush=True)
    phase7.write(dest/'clock.json',checks)
    if args.db:
        phase7.write(dest/'mysql.json',isolated())


if __name__=='__main__':
    main()
