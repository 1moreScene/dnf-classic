"""保持 251 个原始输入与回包。末帧仍给真实 UDP 一次完整的发送与接收窗口。"""
import time,os
from contextlib import contextmanager
from pathlib import Path
from unittest.mock import patch
import phase7_origin_gate as gate
from phase7_origin_gate import o,party,phase7,run,interval

streams=party.combat.PartyCombat.streams


class LastRead:
    """只在第二席实际末帧已经输出时等待一次。"""
    def __init__(self,stdout):
        """借用驱动打开的输出管道。"""
        self.stdout=stdout
        self.end=[]

    def fileno(self):
        """保留 select 等待原文件描述符的行为。"""
        return self.stdout.fileno()

    def readline(self):
        """末次读到结果时继续转发原报文，不发新帧也不改任何帧内容。"""
        line=self.stdout.readline()
        if interval.Interval.active.now==party.DURATION_MS:
            assert line and not self.end
            self.end.append(time.time_ns()//1000)
            gate.Clock.sleep(party.STEP_MS/1000)
            self.end.append(time.time_ns()//1000)
        return line


@contextmanager
def wait_last(*args,**kwargs):
    """保持两个真实客户端与服务端存活到最后一次收包窗口之后。"""
    global handle
    with streams(*args,**kwargs) as clients:
        handle=LastRead(clients[1].stdout)
        clients[1].stdout=handle
        try:
            yield clients
        finally:
            clients[1].stdout=handle.stdout


def collect(version,case,folder):
    """末尾实验额外要求收到且只收到一条末帧的最后一发子弹状态。"""
    assert case=='corona_baekho'
    gate.scheduled=gate.DELAYS['B'][case]
    gate.original(version,case,folder)
    net=interval.Interval.active
    phase7.write(folder/(case+'.tail.json'),dict(wait=handle.end,delay=gate.scheduled,log=net.received,
        sent=net.sent,delivered=net.delivered,tail=len(net.pending),driver=run.digest(Path(__file__)),
        gate=run.digest(Path(gate.__file__)),interval=run.digest(Path(interval.__file__))))
    assert len(handle.end)==2 and handle.end[1]-handle.end[0]>=200000
    assert [i for _,_,a,b in net.received for i in range(a,b)]==list(range(len(net.packets)))
    assert all(t+party.STEP_MS*(t in gate.scheduled)==ms for t,ms,*_ in net.sent)
    assert [(s,op,body) for ms,s,seq,a,op,body,r,retry in net.packets if not retry and ms==10000 and op in (5,21,23)]==[(0,5,'00f01200030000')]


if __name__=='__main__':
    with (patch.object(party.combat.PartyCombat,'streams',wait_last),patch.object(party,'Capture',gate.Gate),
          patch.object(party,'time',gate.Clock),patch.object(o.c,'capture',collect)):
        o.main()
