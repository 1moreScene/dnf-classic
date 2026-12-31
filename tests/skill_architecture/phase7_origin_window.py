"""已封存程序的末帧验证。采用双向时序 B，额外保留末帧刷新期间真实送达的全部数据报。"""
from pathlib import Path
from unittest.mock import patch
import phase7_origin_tail as tail
import phase7_origin_replay as replay
from phase7_origin_gate import o,party,phase7,run,interval,original


def collect(version,case,folder):
    """要求两端在同一次末帧窗口看到末条状态，保持原 251 帧程序输入。"""
    assert case=='corona_baekho'
    ref=run.compare.read(o.Q/('B3-'+version)/(case+'.replay.json'))
    replay.delays=ref['delay']
    original(version,case,folder)
    net=interval.Interval.active
    phase7.write(folder/(case+'.window.json'),dict(wait=tail.handle.end,delay=replay.delays,log=net.received,
        sent=net.sent,records=net.records,delivered=net.delivered,tail=len(net.pending),
        driver=run.digest(Path(__file__)),clock=run.digest(Path(tail.__file__)),replay=run.digest(Path(replay.__file__))))
    assert tail.handle.end[1]-tail.handle.end[0]>=200000
    assert [i for _,_,a,b in net.received for i in range(a,b)]==list(range(len(net.packets)))
    for (t,ms,*_),(s,_) in zip(net.sent,net.records,strict=True):
        assert t+party.STEP_MS*(s is not None and t in replay.delays[s])==ms
    for s in (0,1):
        times=[row[0] for row,(seat,_) in zip(net.sent,net.records,strict=True) if seat==s]
        assert times==sorted(times)
    assert [(s,op,body) for ms,s,seq,a,op,body,r,retry in net.packets if not retry and ms==10000 and op in (5,21,23)]==[(0,5,'00f01200030000')]


if __name__=='__main__':
    o.c.C=o.F/'controlled'
    with (patch.object(party.combat.PartyCombat,'streams',tail.wait_last),patch.object(party,'Capture',replay.Replay),
          patch.object(party,'time',tail.gate.Clock),patch.object(o.c,'capture',collect),
          patch.object(o.c.phase7_followup,'sources',o.sources)):
        o.c.main()
