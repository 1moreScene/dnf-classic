"""交叉试验。在真实回环上推迟整帧原 UDP，原端点、交付顺序、按键和两席更新都保留。"""
import os
from pathlib import Path
import time,threading
from unittest.mock import patch
import phase7_interval as interval
import phase7_origin as o
from phase7_control import party,phase7,run

# 由两份历史记录的状态变化时刻设计。指定时刻到达的整批数据报多等一次驱动更新。
# 这两张表只影响实际转发时点，不给观察端写入任何数据。原两份采集均独立保留。
DELAYS={
    'A':{
        'wall_aura':[1400,1840,2200,5400,5720],
        'corona_baekho':[400,1000,1040,1240,1440,1520,1880,2040,2480,3080,4240,4880,6680,7240,7280,7840,8440,9080,9640],
    },
    'B':{
        'wall_aura':[400,1000,1400,1440,2200,5400,5720],
        'corona_baekho':[1040,1520,1840,2440,3680,4240,6040,7280,7840,9080,9640],
    },
}
original=o.c.capture


class Gate(interval.Interval):
    """不改到达序号，按帧从队首先发。"""

    def __init__(self):
        """留存按原包顺序登记的接收和实际发送凭据。"""
        self.lock=threading.RLock()
        self.opened=None
        super().__init__()
        self.received=[]
        self.delivered=[]

    @property
    def now(self):
        """与原 Capture 共用单调帧标签。"""
        return self.frame

    @now.setter
    def now(self,t):
        """帧标签切换不能穿过代理的收发操作。"""
        with self.lock:
            self.frame=t

    def forward(self,receiver):
        """同一帧已经放行后到达的包立即执行同一交付规则，避免错过本帧。"""
        with self.lock:
            self.collect_datagram(receiver)
            if self.opened==self.now:
                self.release_due()

    def collect_datagram(self,receiver):
        """记录每批消息对应的 UDP 数组位置。"""
        i=len(self.packets)
        start=time.time_ns()//1000
        super().forward(receiver)
        if len(self.packets)>i:
            self.received.append([start,time.time_ns()//1000,i,len(self.packets)])

    def release_due(self):
        """只延后一帧。延后帧接连出现时，先按时交付前一帧的数据报。"""
        import hashlib
        with self.lock,self.mutex:
            self.opened=self.now
            while self.pending:
                t,sock,data,addr=self.pending[0]
                if t in scheduled and t==self.now:
                    break
                self.pending.pop(0)
                start=time.time_ns()//1000
                assert sock.sendto(data,addr)==len(data)
                self.delivered.append([start,time.time_ns()//1000])
                self.sent.append([t,self.now,addr[1],len(data),hashlib.sha256(data).hexdigest()])


class Clock:
    """与原 flush 场采用同一帧间等待。"""
    @staticmethod
    def sleep(seconds):
        """两端均返回后才放行该帧到期的包。"""
        assert seconds==party.STEP_MS/1000
        time.sleep(.14)
        interval.Interval.active.release_due()
        time.sleep(.06)


def collect(version,case,folder):
    """验证记录包含全部报文，并且没有待发的技能消息。"""
    global scheduled
    scheduled=DELAYS[plan][case]
    original(version,case,folder)
    net=interval.Interval.active
    phase7.write(folder/(case+'.gate.json'),dict(plan=plan,delay=scheduled,log=net.received,
        sent=net.sent,delivered=net.delivered,tail=len(net.pending),driver=run.digest(Path(__file__)),
        interval=run.digest(Path(interval.__file__))))
    assert [i for _,_,a,b in net.received for i in range(a,b)]==list(range(len(net.packets)))
    assert all(t+party.STEP_MS*(t in scheduled)==ms for t,ms,*_ in net.sent)
    assert not any(msg[0]>=10000 and msg[4] in (5,21,23) and not msg[-1] for msg in net.packets)



if __name__=='__main__':
    plan=os.environ['P7_GATE']
    with patch.object(party,'Capture',Gate),patch.object(party,'time',Clock),patch.object(o.c,'capture',collect):
        o.main()
