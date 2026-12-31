"""只读核对本机封存记录。原比较器单独保留严格失败，额外检查所有观察帧、子件和初始化抽取。"""
from pathlib import Path
from collections import Counter
from functools import lru_cache
import struct,sys
from unittest.mock import patch
import phase7_origin_trace as trace
import phase7_origin_town as town
from phase7_origin_trace import G,WALL,o,read,Q,run,phase7
import phase6_party as pairs
import phase7_compare as compare

P=phase7.P
TAGS=['before','after']
OLD={'A':P/'net-before','B':o.F/'net-after'}


@lru_cache(None)
def data(d,case):
    """先验证原实录和轨迹的文件摘要与席位，再解析采样。"""
    compare.inspect(d,case)
    x=read(d/case/'session.json')
    assert [r[0] for r in x['frames']]==list(range(0,10001,40))
    if d in OLD.values():
        meta=read(d/'results.json')
        k=case+'/session.json'
        assert run.digest(d/k)==meta['files'][k]
    else:
        inputs=d/(case+'-inputs')
        m=read(inputs/'inputs.json')['files']
        assert run.manifest(inputs,m)==m
        assert x['inputs']==data(OLD['A'],case)['inputs']
        assert run.digest(inputs/'track.json')==run.digest(P/'flush-before'/(case+'-inputs/track.json'))
    return x


@lru_cache(None)
def histories(d,case):
    """沿用原轨迹解析，包括身份和出生点的原归一规则。"""
    return [pairs.moving_trace(data(d,case),i) for i in (0,1)]


def binaries():
    """逐对复核两版程序的源码、变更清单、编译输入和实际指纹。"""
    versions={}
    for group,folder,edits,inputs in [('probe',Q/'probe',o.entries,o.inputs),
        ('town',Q/'town',town.entries,town.inputs),('sealed',o.F/'controlled',o.c.entries,o.c.inputs)]:
        b=o.c.build
        with patch.object(b,'P',folder),patch.object(b.frozen,'sources',o.sources),patch.object(b,'entries',edits),patch.object(b,'inputs',inputs):
            for v in TAGS:
                exe=b.verify(folder/v,v)
                versions[group,v]=dict(executables=exe,inputs=inputs())
    for d in sorted(Q.glob('*/stamp.json')):
        stamp=read(d)
        v=next(t for t in TAGS if t in d.parent.name)
        group='town' if d.parent.name.startswith(('city-','cross-')) else ('sealed' if d.parent.name.startswith(('A3-','B3-','B4-','window-')) else 'probe')
        for key,val in versions[group,v].items():
            assert stamp[key]==val,(d,key)
        assert stamp['roles']==read(OLD['A']/'stamp.json')['roles']
    return {f'{g}-{t}':item['executables'] for (g,t),item in versions.items()}


def draws(d,seat):
    """保留每次抽取的调用源、时点、输入状态、时钟、输出状态与随机值。行号及地址保留在原文件。"""
    data(d,WALL)
    raw=trace.log(d,WALL,seat,'draws')
    zero=[v for v in raw if v[0]=='0']
    assert zero==raw[:len(zero)] and len({v[1] for v in zero})==1
    assert all(v[2]=='crates/game/src/particle_scene.rs' and v[5]=='0' for v in zero)
    assert zero[0][4]==raw[len(zero)][4]=='87654321' and raw[len(zero)][0]=='240'
    assert raw[len(zero)][1]==zero[0][1]
    assert all(x[6]==y[4] for x,y in zip(zero,zero[1:]))
    return [[t,file,*rest] for t,p,file,line,*rest in raw]


def stages(d):
    """独立按角色首次出现、发射器和地图来源分段。"""
    rows=trace.log(d,WALL,1)
    raw=trace.log(d,WALL,1,'draws')
    part=[r for r in rows if int(r[1])<=1]
    seeds=[b for _,s,k,b in part if k=='rng']
    assert seeds==[r[4] for r in raw if r[0]=='0']
    area=None
    marks=[]
    people=[]
    blocks=[]
    count=0
    for j,(_,step,k,v) in enumerate(part):
        if k=='area':
            area=int(v.split()[-1])
        if k=='user':
            a,b,zone,region,snapshot,at=v.split()
            if a!=b:
                people.append([int(region),snapshot,at])
        if k=='rng':
            count+=1
        if k=='map':
            marks.append([count,v.split()[0].split('/')[-1]])
        if k=='appearance' and v.endswith(' true'):
            events=[(kind,msg) for _,_,kind,msg in part[j+1:] if kind in ('rng','attach','ptl','finish')][:6]
            assert v.startswith('Some((3, 1)) ')
            assert [key for key,b in events]==['rng','attach','ptl','rng','rng','finish'],events
            assert '[25, 0, 0]' in events[2][1] and 'ElementalMaster.ani' in events[2][1]
            blocks.append([area if step=='0' else 'dungeon',count,v,events[2][1]])
    assert [s for _,s in marks]==['rayground.ptl','rays.ptl']*9
    assert count in (72,75)
    shift=count-72
    assert [i for i,s in marks]==[*range(6),*range(54+shift,60+shift),*range(63+shift,69+shift)]
    assert [b[:2] for b in blocks]==([[0,54]] if shift else [])+[[2,60+shift],['dungeon',69+shift]]
    assert [r[0] for r in people]==([0,2] if shift else [2])
    return dict(zero=count,remote=people,appearance=blocks,maps=marks,seeds=seeds)


def random_check():
    """按登录时序和版本交叉。每一组与两份旧控制记录逐次对照。"""
    result={}
    base={75:P/'flush-before',72:o.F/'flush-after'}
    original=[draws(base[75],seat) for seat in (0,1)]
    assert original[1][75:]==draws(base[72],1)[72:] and len(original[1][75:])==56
    assert len(original[0])==170 and original[0]==draws(base[72],0)
    fingerprints=set()
    for v in TAGS:
        for delay,count in [(0,75),(2400,72)]:
            d=Q/f'cross-{v}-{delay}'
            r=stages(d)
            assert r['zero']==count and draws(d,1)==draws(base[count],1)
            assert draws(d,0)==original[0]
            ev=read(d/'wall_aura.start.json')['events']
            assert [i[:2] for i in ev]==[[0,0],[1,delay]]
            fingerprints.add(tuple(i[2] for i in ev))
            r.update(positive=draws(d,1)[count:],events=ev)
            result[d.name]=r
            x=histories(d,WALL)
            for a,b in zip(x,histories(base[count],WALL),strict=True):
                assert all(a[key]==b[key] for key in ['control','remote','events','mp'])
    assert len(fingerprints)==1
    return result


def children(d):
    """原比较器未纳入的五个 23022，一并检查完整父子身份、偏移、参数和 17h。"""
    x=data(d,WALL)
    origin=x['frames'][0][1][0]['position']
    parent=None
    ids=[]
    pieces=[]
    removed=[]
    for t,s,seq,uid,op,payload,raw,retry in x['packets']:
        if s or retry or t<0:continue
        b=bytes.fromhex(payload)
        if op==21:
            index=struct.unpack_from('<H',b,11)[0]
            if index==23021:
                assert not parent
                parent=b[17:21]
            elif index==23022:
                assert parent and b[1:5]==parent and b[17:21] not in ids and b[21]==0
                ids.append(b[17:21])
                delta=struct.pack('<hhh',*(a-z for a,z in zip(struct.unpack_from('<hhh',b,23),origin,strict=True)))
                pieces.append((b[:23]+delta+b[29:]).hex())
        if op==23 and b[:4] in ids:
            removed.append(b.hex())
    assert len(ids)==5 and sorted(removed)==sorted(i.hex() for i in ids)
    return [pieces,removed]


def schedule(d):
    """按原场计算真实可靠聚合内，下一发创建与上一发注销是否同行。"""
    packets=data(d,G)['packets']
    shots=[(q,b[34:42]) for t,s,q,uid,op,b,raw,retry in packets
           if not retry and s==0 and op==21 and bytes.fromhex(b)[11:13]==struct.pack('<H',22248)]
    removed={b:q for t,s,q,uid,op,b,raw,retry in packets if not retry and s==0 and op==23}
    assert len(shots)==15 and len(removed)==14
    rows=[]
    for index,((_,old),(seq,new)) in enumerate(zip(shots,shots[1:])):
        rows.append(dict(ms=1840+600*index,old=old,new=new,create=seq,remove=removed[old]))
    assert len(histories(d,G)[0]['observed'])==5+2*sum(r['create']!=r['remove'] for r in rows)
    return rows


def reproduce():
    """交叉复现。观察者帧增加全量等值断言，原事件断言的失败由 phase7_compare 独立保留。"""
    controls={}
    pieces=children(OLD['A'])
    assert children(OLD['B'])==pieces
    for d in OLD.values():
        for case in [G,WALL]:
            controls[case]=histories(d,case)
            for left,right in zip(histories(OLD['A'],case),histories(OLD['B'],case),strict=True):
                assert left['events']==right['events'] and left['control']==right['control']
    output={}
    for group,counts in {'A2':[63,63],'B2':[64,63],'A3':[63,63],'B3':[63,64],
                         'B4':[64,63],'tail':[64,64],'window':[64,64]}.items():
        plan='B' if group in ['tail','window'] else group[0]
        cases=[G] if group in ['tail','window','B4'] else [WALL,G]
        for version,n in zip(TAGS,counts,strict=True):
            d=Q/f'{group}-{version}'
            for case in cases:
                x=histories(d,case)
                y=histories(OLD[plan],case)
                if case==WALL:
                    assert children(d)==pieces
                for seat,(a,b) in enumerate(zip(x,y,strict=True)):
                    assert a['control']==b['control']
                    assert len(a['remote'])==len(b['remote'])==251
                    if group in ['A3','B3','B4','window']:
                        assert a['remote']==b['remote'] and a['mp']==b['mp']
                    expected=list(b['events'])
                    if case==G and seat==0 and n==64:
                        assert a['raw'][-1][0]==10000
                        expected.append(['STATE','00f01200030000'])
                    assert a['events']==expected
                    output[f'{d.name}/{case}/{seat}']=dict(history=plan,events=len(a['events']),
                        observed=len(a['observed']),strict_event_match=a['events']==b['events'],
                        frames=len(a['remote']),detail=run.compare.observer_detail(a,b))
                if group in ['A3','B3','B4','window']:
                    meta=read(d/(case+('.window.json' if group=='window' else '.replay.json')))
                    assert meta['delay']==read(Q/(plan+'3-before')/(case+'.replay.json'))['delay']
                    for (t,ms,*_),(s,msgs) in zip(meta['sent'],meta['records'],strict=True):
                        assert t+40*(s is not None and t in meta['delay'][s])==ms
        for case in cases:
            a,b=(histories(Q/f'{group}-{v}',case) for v in TAGS)
            assert all(x['remote']==y['remote'] for x,y in zip(a,b,strict=True))
    return dict(cross=output,wall_children=pieces,overlap={n:schedule(d) for n,d in OLD.items()})


def main():
    """可复查已保留的严格结果。此命令不重采，也不改变已有比较结论。"""
    exe=binaries()
    random=random_check()
    rows=trace.evidence()
    check=reproduce()
    pairs_out={}
    for key in ['cross-0','cross-2400','cross-before','cross-after','A2','B2','A3','B3','B4','tail','window','free-ready']:
        d=Q/(key+'-cmp')
        meta=read(d/'summary.json')
        assert meta['failed']==([G] if key in ['B2','B3','B4','free-ready'] else [])
        for f in d.glob('*.objects.json'):
            case=f.name.split('.')[0]
            if case not in meta['failed']:
                result=compare.compare_case(P/meta['left'],P/meta['right'],case)
                assert result==read(d/(case+'.json'))
        pairs_out[key]=meta
    report=dict(programs=exe,random=random,chains=rows,replay=check,strict=pairs_out)
    if len(sys.argv)>1:
        target=Q/sys.argv[1]
        assert target.parent==Q and not target.exists()
        phase7.write(target,report)
    print('诊断证据完整。原比较失败仍保留',[(k,m['failed']) for k,m in pairs_out.items() if m['failed']])


if __name__=='__main__':
    main()
