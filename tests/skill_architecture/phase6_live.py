"""复用频道夹具，以真实回程、按键、背包提交和怪物战斗核对两套已验程序。"""
from contextlib import closing
from pathlib import Path
import argparse
import json
import os
import select
import time
from unittest.mock import patch

import run

P = run.OUTPUT / 'phase6'
SPEC = run.SUITE / 'phase6/return_contact.json'
BINS = {'before': P.parent / 'phase5/final-results', 'after': P / 'final-bin'}


def executables(version):
    """校验封存版本并锁定频道与两个客户端的实际程序，拒绝使用其它 target 缓存。"""
    folder = BINS[version]
    source = P / ('entry/baseline.json' if version == 'before' else 'final-bin/identity.json')
    expected = {Path(k).name: v for k, v in run.compare.read(source)['executables'].items()}
    actual = {}
    for name in ('server', 'client'):
        binary = folder / ('dnf-' + name)
        actual[binary.name] = run.digest(binary)
        assert actual[binary.name] == expected[binary.name]
        os.environ['DNF_TEST_' + name.upper()] = str(binary)
    return actual


def dump(path, obj):
    """新目录内原样保存，失败不覆盖之前的场次。"""
    with path.open('x') as f:
        json.dump(obj, f, ensure_ascii=False)


def inventory(db):
    """独立自动提交连接读取主背包，保留角色主键、职业、堆栈位置和实数。"""
    return db.execute(
        'SELECT c.character_id,c.job,i.space,i.slot,i.item_id,i.additional '
        'FROM characters c JOIN character_items i ON i.character_id=c.character_id '
        'WHERE i.space=0 AND i.item_id IN (3037,6001) ORDER BY c.character_id,i.slot').fetchall()


class Input:
    """只用角色已经采到的帧决定下一帧的键。不会提交状态、造物、伤害或改写客户端时钟。"""

    def __init__(self, case, replay):
        """复放时使用冻结版的完整按键，无视运行时的怪物位置。"""
        from contact import Approach
        self.case = case
        self.hawk = next(i for i,r in enumerate(case['roles']) if r['job'] == 5)
        self.approach = Approach([case['approach']]*2)
        self.caught = []
        self.pending = False
        self.replay = {} if not replay else {(t,s): keys for t,s,keys in replay['inputs']}

    def keys(self, t, seat, row):
        """接枪末帧只给一次按键，飞行与返回期间不发送任何召回输入。"""
        if self.replay:
            return self.replay[t,seat]
        if seat != self.hawk:
            return self.approach(t,seat,row)
        pressed = any(a <= t < b for a,b in self.case['roles'][seat]['press'])
        if row['motion'].lower().endswith('doublegunhawkcatch.ani'):
            if row['frame'] >= 2 and not self.pending and len(self.caught) < self.case['followups']:
                self.caught.append(t)
                self.pending = True
                pressed = True
        else:
            self.pending = False
        return {'KeyQ':pressed}


def collect(dest, case, replay):
    """读取两席的 Ready、原始可靠包和两份状态快照。临时库仅在登录角色前预置资料。"""
    import party
    import mysql_database
    # run.compare 在命令行处理之前已加载测试夹具，必须检查它实际持有的程序路径。
    server=Path(os.environ['DNF_TEST_SERVER'])
    client=Path(os.environ['DNF_TEST_CLIENT'])
    assert server.parent==client.parent and server.parent in BINS.values()
    room = party.combat.PartyCombat('test_clients')
    net = party.Capture()
    keys = Input(case, replay)
    data = dict(frames=[], packets=net.packets, inputs=[], inventory=[], pids=[], captures=[])
    with (patch.object(party.characters,'Peer',party.RegistrationPeer),
          patch.object(party.characters,'SERVER',server),
          patch.object(party.characters,'CLIENT',client)):
        room.setUp()
        try:
            assert room.address[0]=='127.0.0.1'
            scripts=party.prepare(room,case['roles'])
            path=room.root/'characters.json'
            with closing(mysql_database.Session(path)) as db:
                data['actors']=db.execute('SELECT character_id,job,grow_type FROM characters ORDER BY character_id').fetchall()
                data['database']=db.execute('SELECT DATABASE()').fetchall()[0][0]
                data['inventory'].append(['prepared',inventory(db)])
                with net.connect(room),room.streams(*scripts,isolate_config=True) as clients:
                    processes=[room.process,*clients]
                    data['pids']=[p.pid for p in processes]
                    data['programs']=[p.args[0] for p in processes]
                    assert len(set(data['pids']))==3
                    assert data['programs']==[str(server),str(client),str(client)]
                    ready=None
                    seen=set()
                    try:
                        for ms in range(0, case['duration']+32000,party.STEP_MS):
                            now=ms-ready if ready is not None else -1
                            net.now=now
                            capture=now in (600,1600,2800,4400,case['duration'])
                            if data['frames']:
                                last=data['frames'][-1][1]
                                for seat,row in enumerate(last):
                                    for remote,actor in enumerate([row,row['others'][0]]):
                                        motion=actor['motion'].lower()
                                        objects=actor['passive_object_states']
                                        state=tuple(sorted((v[0],v[2]) for v in objects))
                                        marker=seat,remote,motion,state
                                        if marker not in seen and ('gunhawk' in motion or state):
                                            capture=True
                                        seen.add(marker)
                            if capture:
                                data['captures'].append(now)
                            for seat,client in enumerate(clients):
                                event=dict(ms=party.STEP_MS,keys={'KeyQ':False})
                                if data['frames']:
                                    event['keys']=keys.keys(now,seat,last[seat])
                                    data['inputs'].append([now,seat,event['keys']])
                                if capture:
                                    event['screenshot']=str(dest/f'{seat}-{now}.png')
                                client.stdin.write(json.dumps(event)+'\n')
                                client.stdin.flush()
                            rows=[]
                            for client in clients:
                                assert select.select([client.stdout],[],[],120)[0], (client.pid,now)
                                line=client.stdout.readline()
                                assert line, (client.pid,client.poll(),now)
                                rows.append(json.loads(line))
                            if ready is None:
                                if not all(r['phase']=='Ready' for r in rows):
                                    continue
                                ready,now=ms,0
                                assert [r['local_seat'] for r in rows]==[0,1]
                                print('ready',rows[0]['map_path'],[r['position'] for r in rows],flush=True)
                            data['frames'].append([now,rows])
                            data['inventory'].append([now,inventory(db)])
                            if now>=case['duration']:
                                break
                            time.sleep(party.STEP_MS/1000)
                    finally:
                        net.closing_clients.set()
                with closing(mysql_database.Session(path)) as check:
                    data['inventory'].append(['disconnected',inventory(check)])
        finally:
            try:
                dump(dest/'session.json',data)
            finally:
                room.tearDown()
    assert data['frames'][-1][0]==case['duration']
    for ms in data['captures']:
        for seat in [0,1]:
            party.check_frame(dest/f'{seat}-{ms}.png')


def main():
    """单个进程只跑一版一场，保存开始与结束程序摘要、驱动、资源和按键来源。"""
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('version',choices=BINS)
    parser.add_argument('dest',type=Path)
    parser.add_argument('--case',default='return_contact')
    parser.add_argument('--replay',type=Path)
    args=parser.parse_args()
    dest=args.dest.resolve()
    dest.mkdir()
    case=run.compare.read(SPEC)[args.case]
    binaries=executables(args.version)
    replay=None
    if args.replay:
        replay=run.compare.read(args.replay/'session.json')
        assert run.compare.read(args.replay/'stamp.json')['case']==case
    inputs=run.manifest(run.ROOT,['tests/skill_architecture/phase6_live.py','tests/skill_architecture/phase6/return_contact.json',
        'tests/skill_architecture/drivers/*.py','tests/test_party_combat.py','tests/test_characters.py','tests/party_loss.py',
        'tests/mysql_database.py','tests/test_entry_review.py','tests/test_party.py','tests/test_at_spitfire_party.py',
        'tests/viewport.py','dnf-client/Script.pvf'])
    dump(dest/'stamp.json',dict(version=args.version,exe=binaries,inputs=inputs,case=case,
         replay=None if not replay else run.digest(args.replay/'session.json')))
    collect(dest,case,replay)
    assert executables(args.version)==binaries
    assert run.manifest(run.ROOT,inputs)==inputs
    dump(dest/'hashes.json',run.manifest(dest,['session.json','stamp.json','*.png']))
    print('saved',dest,flush=True)


if __name__=='__main__':
    main()
