"""对已封存的两份控制构建做交叉复现。每条 UDP 路由独立按发送帧放行，含 MP 通知。"""
import hashlib,os,time
from pathlib import Path
from unittest.mock import patch
import phase7_origin_gate as gate
from phase7_origin_gate import party,phase7,run,o,interval

# 第一行是席 0，第二行是席 1。所有延迟均为一轮原驱动的间隔。
# 从原场的动作、物件、资源跃迁和独立 flush 场的发送帧确定。场内不读取预期输出。
EXTRA={
    'A':{'wall_aura':([2720,3840,6080,7200,9480],[5640]),'corona_baekho':([4360],[3680,5000,9000])},
    'B':{'wall_aura':([2720,4960,8360,9480],[5640]),'corona_baekho':([1680,3000,4360,8360],[2360,5000,6360])},
}


class Replay(gate.Gate):
    """每方向保留原数据报原顺序。只用 Capture 已登记的发送席位，不改正文。"""

    def __init__(self):
        """为两个地址各自登记席位。"""
        super().__init__()
        self.seats={}
        self.records=[]

    def collect_datagram(self,receiver):
        """照原程序记录到达，用可靠消息与已登记的真实角色 ID 对照。"""
        super().collect_datagram(receiver)
        for _,seat,_,actor,*_ in self.packets:
            assert self.seats.setdefault(actor,seat)==seat

    def release_due(self):
        """保留不同方向的独立到达顺序，留存每个可靠消息的类别与序号。"""
        with self.lock,self.mutex:
            self.opened=self.now
            waiting=[]
            for entry in self.pending:
                t,sock,data,addr=entry
                actor=next(actor for actor,s in self.routes.values() if s is sock)
                messages=[[s,q,b[0],int.from_bytes(b[1:3],'little')] for s,q,b in party.reliable_messages(data)]
                for s,_,_,_ in messages:
                    assert self.seats.setdefault(actor,s)==s
                seat=self.seats.get(actor)
                assert seat is not None or not messages and t<400
                if t==self.now and seat is not None and t in delays[seat]:
                    waiting.append(entry)
                    continue
                start=time.time_ns()//1000
                assert sock.sendto(data,addr)==len(data)
                self.delivered.append([start,time.time_ns()//1000])
                self.sent.append([t,self.now,addr[1],len(data),hashlib.sha256(data).hexdigest()])
                self.records.append([seat,messages])
            self.pending=waiting


def collect(version,case,folder):
    """原比较器独立运行。另核对每帧交付时点、席位、消息索引和末帧。"""
    global delays
    delays=[sorted(set(gate.DELAYS[plan][case])|set(extra)) for extra in EXTRA[plan][case]]
    if case=='corona_baekho' and plan=='B':
        delays[1].remove(3680)
    gate.original(version,case,folder)
    net=interval.Interval.active
    phase7.write(folder/(case+'.replay.json'),dict(plan=plan,delay=delays,log=net.received,records=net.records,
        sent=net.sent,delivered=net.delivered,tail=len(net.pending),driver=run.digest(Path(__file__)),
        gate=run.digest(Path(gate.__file__)),interval=run.digest(Path(interval.__file__))))
    assert [i for _,_,a,b in net.received for i in range(a,b)]==list(range(len(net.packets)))
    for (t,ms,*_),(s,_) in zip(net.sent,net.records,strict=True):
        assert t+party.STEP_MS*(s is not None and t in delays[s])==ms
    for s in (0,1):
        times=[row[0] for row,(seat,_) in zip(net.sent,net.records,strict=True) if seat==s]
        assert times==sorted(times)
    assert not any(msg[0]>=10000 and msg[4] in (5,21,23) and not msg[-1] for msg in net.packets)


if __name__=='__main__':
    plan=os.environ['P7_GATE']
    o.c.C=o.F/'controlled'
    with (patch.object(party,'Capture',Replay),patch.object(party,'time',gate.Clock),
          patch.object(o.c.phase7_followup,'sources',o.sources),patch.object(o.c,'capture',collect)):
        o.c.main()
