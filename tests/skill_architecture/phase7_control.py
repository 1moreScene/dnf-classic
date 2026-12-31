"""对照阶段七两版。复用经校验的原轨迹采样器，仅注入首房、出生、时钟及怪物运动。"""
import os
import sys
import difflib
from pathlib import Path
from unittest.mock import patch
import phase7,run
import phase6_h_build as build
import phase6_h_clock as clock
import phase6_h_net as net
import phase7_followup
import party

P=phase7.P
C=P/'controlled'
REF=P/'net-before'
CASES=['corona_baekho','wall_aura','objects']
INPUTS=['tests/skill_architecture/phase7_control.py','tests/skill_architecture/phase7_followup.py',
        'tests/skill_architecture/phase6_h_net.py','tests/skill_architecture/phase6_h_clock.py',
        'tests/skill_architecture/phase6_h_build.py',clock.TEST,build.TRACK,'Cargo.lock','Cargo.toml','rust-toolchain.toml']


def baseline(case):
    """对照正式旧程序原件，不读写光电鳗试验输出。"""
    record=run.compare.read(REF/'results.json')
    name=case+'/session.json'
    assert run.digest(REF/name)==record['files'][name]
    return run.compare.read(REF/name)


def inputs():
    """输入含首房轨迹、原始按键和外部试验模块。"""
    return run.manifest(run.ROOT,INPUTS+[str((REF/(k+'/session.json')).relative_to(run.ROOT)) for k in CASES])


def entries(root):
    """从原始记录逐场选合法地图，复用相同出生和时钟，登记完整源码差异。"""
    with patch.object(build,'history',lambda _:baseline(CASES[0])):
        result,_=clock.entries(root)
    result[build.CLIENT]=result[build.CLIENT].replace('getJob(&active.player.skill_environment)',
                'dnf_game::global::object::getJob(&active.player.skill_environment)')
    ref=baseline(CASES[0])['frames'][0][1][0]
    for label,value in [('start',ref['start']['position']),('boss',ref['boss']),('map_index',ref['map_index'])]:
        old=f'let {label} = {value};'
        assert result[build.SERVER].count(old)==1
        new=f'let {label} = serde_json::from_str(&std::env::var("P7_{label.upper()}")?)?;'
        result[build.SERVER]=result[build.SERVER].replace(old,new)
    diff=''.join(''.join(difflib.unified_diff((root/path).read_text().splitlines(True),
        text.splitlines(True),path,path)) for path,text in result.items())
    return result,diff


def capture(version,case,folder):
    """实际角色按键和扣血由原程序处理，轨迹只带控制席、坐标、面向、动作和帧。"""
    history=baseline(case)
    left=history['frames'][0][1][0]
    stamp=run.compare.read(REF/'stamp.json')
    roles=stamp['roles'][case]
    actor_ids=[history['frames'][0][1][1-seat]['others'][0]['actor'] for seat in range(2)]
    assert len({s['job'] for s in roles})==2
    source={'before':dict(history,frames=[[ms,[rows[1],rows[0]]] for ms,rows in history['frames']])}
    # 采样器原先以第二席视角取样，改为本次实际施放席。控制席仍按未交换前座位登记。
    track=net.samples(source,'before')
    for row in track.values():
        for item in row.values():
            item['seat']=1-item['seat']
    notes=folder/(case+'-inputs')
    notes.mkdir()
    phase7.write(notes/'track.json',track)
    tick=notes/'tick'
    tick.write_text('0')
    env={f'DNF_H_SPAWN_{r["job"]}':str(actor_ids[i]) for i,r in enumerate(roles)}
    env.update(DNF_H_SEED=str(left['start']['map_random_seed']),DNF_H_TRACK=str(notes/'track.json'),
        DNF_H_TICK=str(tick),DNF_H_FREEZE='1',P7_START=str(left['start']['position']),
        P7_BOSS=str(left['boss']),P7_MAP_INDEX=str(left['map_index']))
    def keys(t,seat,row):
        """在采集器写两席下一帧之前推进一次固定逻辑时刻。"""
        if seat==0:tick.write_text(str(t))
        return dict(KeyQ=any(lo<=t<hi for lo,hi in roles[seat]['press']))
    init=party.combat.PartyCombat.setUp
    def isolate(room):
        """确认临时库、监听端口和服务进程属于当前控场。"""
        init(room)
        assert room.address[0]=='127.0.0.1' and room.root.is_relative_to(folder)
        db=party.mysql_database._fixture(room.root/'characters.json')[1]
        phase7.write(folder/(case+'.server.json'),[case,db,room.address,room.process.pid])
    with patch.dict(os.environ,env),patch.object(party.combat.PartyCombat,'setUp',isolate):
        party.session(folder/case,roles,party.DURATION_MS,keys)
    assert not party.mysql_database._active
    data=run.compare.read(folder/case/'session.json')
    assert data['inputs']==history['inputs']
    for i in [0,1]:
        a,b=history['frames'][0][1][i],data['frames'][0][1][i]
        for k in ['position','map_index','boss','start']:assert a[k]==b[k],(case,i,k,a[k],b[k])
    phase7.write(notes/'inputs.json',dict(env=env,files=run.manifest(notes,['track.json','*.tsv'])))
    print('完成',version,case,flush=True)


def main():
    """临时树使用本阶段专用缓存，两个版本绝不复用已输出的程序和记录。"""
    cmd=sys.argv[1]
    if not C.exists():
        C.mkdir()
        (C/'target').symlink_to(P/'dev-target')
        (C/'entry').symlink_to(P/'entry')
    with (patch.object(build,'P',C),patch.object(build.frozen,'sources',phase7_followup.sources),
          patch.object(build,'inputs',inputs),patch.object(build,'entries',entries)):
        if cmd=='build':
            for version in build.TAGS:
                dest=C/version
                if not (dest/'program.json').exists():build.build(dest,version)
                print(version,build.verify(dest,version),flush=True)
            return
        bins=C/cmd
        exe=build.verify(bins,cmd)
        dest=P/sys.argv[2]
        dest.mkdir()
        rt=dest/'runtime'
        rt.mkdir()
        for n in ('dnf-client','config'):(rt/n).symlink_to(run.ROOT/n)
        phase7.write(dest/'stamp.json',dict(executables=exe,inputs=inputs(),moves=[],roles=run.compare.read(REF/'stamp.json')['roles']))
        with (patch.object(party.characters,'SERVER',bins/'dnf-server'),patch.object(party.characters,'CLIENT',bins/'dnf-client'),patch.object(party.characters,'ROOT',rt)):
            for case in sys.argv[3:] or CASES:capture(cmd,case,dest)
        assert exe==build.verify(bins,cmd)


if __name__=='__main__':
    main()
