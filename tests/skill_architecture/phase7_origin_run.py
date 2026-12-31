"""真实转发，记录代理每批实际进入与返回时刻，配合双端线程观测。"""
import os
from pathlib import Path
import time
from unittest.mock import patch
import phase7_origin as o
from phase7_control import party,phase7,run

original=o.c.capture


class Live(party.Capture):
    """沿用原来的一次收包、登记和转发。"""
    active=None

    def __init__(self):
        """每场的记录独立。"""
        super().__init__()
        self.log=[]
        Live.active=self

    def forward(self,receiver):
        """行号按原始 session.json 内的报文数组编号，左闭右开。"""
        i=len(self.packets)
        start=time.time_ns()//1000
        super().forward(receiver)
        end=time.time_ns()//1000
        if i!=len(self.packets):
            self.log.append([start,end,i,len(self.packets)])


def collect(version,case,folder):
    """登录和双端运行结束后，验证代理保留了每个聚合包。"""
    original(version,case,folder)
    net=Live.active
    assert [i for _,_,a,b in net.log for i in range(a,b)]==list(range(len(net.packets)))
    phase7.write(folder/(case+'.proxy.json'),dict(log=net.log,driver=run.digest(Path(__file__))))


if __name__=='__main__':
    with patch.dict(os.environ,{'P7_STACK':'1'}),patch.object(party,'Capture',Live),patch.object(o.c,'capture',collect):
        o.main()
