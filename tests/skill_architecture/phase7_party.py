"""使用独立频道、数据库和双客户端采集第七阶段正式程序的输入与输出。"""
import argparse
import json
import os
from pathlib import Path
import struct
import traceback
from unittest.mock import patch

P = Path(__file__).resolve().parents[2] / 'artifacts/skill-architecture/phase7'


def main():
    """在导入角色夹具前选定程序，逐场验证真实端口与隔离库的创建和回收。"""
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('version',choices=['before','after'])
    parser.add_argument('out')
    parser.add_argument('cases',nargs='*')
    args=parser.parse_args()
    bins=P.parent/'phase6/final-bin' if args.version=='before' else P/'final-bin'
    for side in ('client','server'):
        os.environ['DNF_TEST_'+side.upper()]=str(bins/('dnf-'+side))
    import phase7,run,party,phase6_party,napalm_party,contact,contact_report
    base=phase7.baseline()
    data=run.compare.read(bins/'identity.json')
    files={name:run.digest(bins/name) for name in ('dnf-client','dnf-server')}
    assert data['executables']==files
    assert data['sources']==(base['sources'] if args.version=='before' else run.manifest(run.ROOT,phase7.CODE))
    assert party.characters.SERVER==bins/'dnf-server' and party.characters.CLIENT==bins/'dnf-client'
    dest=P/args.out
    dest.mkdir()
    root=dest/'runtime'
    root.mkdir()
    for name in ('dnf-client','config'):
        (root/name).symlink_to(run.ROOT/name)
    old=run.compare.read(run.SUITE/'fixtures/party.json')
    added=run.compare.read(run.SUITE/'phase7/fixtures/party.json')
    roles=added|phase6_party.PAIRS|old|{'napalm':napalm_party.ROLES}
    moves=run.compare.read(run.SUITE/'contact/approach.json')
    for key in ('lift_swing','knee','antiair'):
        moves[key]=[dict(start=t,distance=65,followup=[]) for t in (240,4200)]
    inputs=run.manifest(run.ROOT,['tests/skill_architecture/**/fixtures/party.json',
        'tests/skill_architecture/*party.py','tests/skill_architecture/drivers/*.py','tests/skill_architecture/contact/*',
        'tests/test_party*.py','tests/test_characters.py','tests/mysql_database.py'])
    phase7.write(dest/'stamp.json',dict(executables=files,inputs=inputs,roles=roles,moves=moves))
    setup=party.combat.PartyCombat.setUp
    sessions=[]
    def isolate(room):
        """记录实际监听地址与随机库名，禁止连接常驻游戏服务。"""
        setup(room)
        name=party.mysql_database._fixture(room.root/'characters.json')[1]
        assert room.address[0]=='127.0.0.1' and room.address[1]>0 and room.root.is_relative_to(root)
        assert name not in [s[1] for s in sessions]
        sessions.append([case,name,room.address,room.process.pid])
        phase7.write(dest/(case+'.server.json'),sessions[-1])
    failed=[]
    for case in args.cases or [*roles,*('fight-'+k for k in moves)]:
        fight=case.startswith('fight-')
        key=case.removeprefix('fight-')
        print('开始',case,flush=True)
        try:
            with patch.object(party.characters,'ROOT',root),patch.object(party.combat.PartyCombat,'setUp',isolate):
                party.session(dest/case,roles[key],12400 if fight else party.DURATION_MS,
                              contact.Approach(moves[key]) if fight else None)
            assert not party.mysql_database._active
            session=run.compare.read(dest/case/'session.json')
            assert session['pids'][0]==sessions[-1][-1]
            if fight:
                if key in ('c4','upper_punch'):
                    view=dest/'encounters'
                    view.mkdir(exist_ok=True)
                    (view/key).symlink_to(dest/case)
                    damage=contact_report.check(view,key)
                else:
                    damage=melee(session,roles[key],contact_report,party)
                phase7.write(dest/(case+'.damage.json'),damage)
            print('完成',case,flush=True)
        except Exception:
            traceback.print_exc()
            failed.append(case)
    assert all(run.digest(bins/name)==h for name,h in files.items())
    phase7.write(dest/'results.json',dict(sessions=sessions,failed=failed,files=run.manifest(dest,['*/*.png','*/session.json'])))
    assert not failed,failed


def melee(session,roles,report,party):
    """从实际出招、角色身份和命中报告逐目标匹配结算席、原伤害、扣血和最终 HP。"""
    rows=session['frames'][-1][1]
    hp=report.health(rows[0])
    assert hp==report.health(rows[1])
    packets=[(t,s,op,bytes.fromhex(b)) for t,s,_,_,op,b,_,retry in session['packets'] if t>=0 and not retry]
    result=[]
    for seat,role in enumerate(roles):
        actor=rows[1-seat]['others'][0]['actor']
        owner=struct.pack('<HH',party.Domain.CHARACTER,actor)
        tx=[(t,op,b) for t,s,op,b in packets if b[:4]==owner and s==seat]
        casts=[t for t,op,b in tx if op==party.Peer.USE and list(b[4:6])==role['skills'][0]]
        assert len(casts)==1
        begin=next(t for t,op,b in tx if op==party.Peer.STATE and t>=casts[0] and b[4]==role['action']['state'])
        hits=[b for t,op,b in tx if op==party.Peer.HIT and t>=begin and not b[22]]
        applied=[]
        for t,s,op,b in packets:
            if op!=party.Peer.DAMAGE or b[:4]!=owner:
                continue
            amount,loss,after=struct.unpack_from('<iii',b,22)
            if loss>0:
                assert any(hit[:8]==b[:8] for hit in hits) and hp[b[4:8]]<=after
                applied.append(dict(ms=t,controller=s,target=b[4:8].hex(),amount=amount,loss=loss,after=after,final=hp[b[4:8]]))
        assert applied,(seat,actor,'没有正扣血')
        result.append(dict(job=role['job'],skill=role['skills'][0],actor=actor,seat=seat,begin=begin,applied=applied))
    return result


if __name__=='__main__':
    main()
