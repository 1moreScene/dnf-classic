"""同一对等代理按帧交付原数据报，禁止改变聚合、顺序、字节或两端的事件时钟。"""
import hashlib
import json
from pathlib import Path
import sys
import threading
import time
from unittest.mock import patch
import phase7_control as control
import run,party,phase7


class Interval(party.Capture):
    """清空一帧的两份客户端输出后再放行本帧 UDP。登录和进入房间仍实时转发。"""

    active=None

    def __init__(self):
        """每场独立记录到达和发出时刻、目标端口、字节长度与摘要。"""
        super().__init__()
        self.pending=[]
        self.sent=[]
        self.mutex=threading.Lock()
        Interval.active=self

    def forward(self,receiver):
        """让原 Capture 拆包与登记，截留的只是已经确认转发地址的数据报。"""
        with self.mutex:
            if self.now<0:
                return super().forward(receiver)
            original=self.routes
            try:
                self.routes={k:(a,Hold(self,s)) for k,(a,s) in original.items()}
                # 接收套接字仍由代理本身绑定，Capture 按对象身份找目标。
                proxy=next(s for _,s in self.routes.values() if s.sock is receiver)
                super().forward(proxy)
            finally:
                self.routes=original

    def release(self):
        """保持代理线程所见的到达顺序，直接转发原数据报。"""
        with self.mutex:
            while self.pending:
                t,sock,data,addr=self.pending.pop(0)
                assert sock.sendto(data,addr)==len(data)
                self.sent.append([t,self.now,addr[1],len(data),hashlib.sha256(data).hexdigest()])


class Hold:
    """只绑定代理的现有回环端口。"""

    def __init__(self,owner,sock):
        """保存当前场次的转发队列。"""
        self.owner=owner
        self.sock=sock

    def recvfrom(self,size):
        """逐个读取原 UDP 数据报。"""
        return self.sock.recvfrom(size)

    def sendto(self,data,addr):
        """不碰数据报内容，在两个进程都完成本帧时交付。"""
        self.owner.pending.append((self.owner.now,self.sock,data,addr))
        return len(data)


class Delivery:
    """固定原驱动的帧间等待，把放行时点置于等待中间。"""

    @staticmethod
    def sleep(seconds):
        """Ready 后每帧一次，留出转发器清空队列和对端套接字接收的时间。"""
        assert seconds==party.STEP_MS/1000
        time.sleep(seconds/2)
        Interval.active.release()
        time.sleep(seconds/2)


def capture(tag,case,dest):
    """同时保留本轮 UDP 代理和客户端实际采样，严格对照仍用原比较器。"""
    real_capture(tag,case,dest)
    net=Interval.active
    assert net.sent
    phase7.write(dest/(case+'.udp.json'),dict(sent=net.sent,tail=len(net.pending),driver=run.digest(Path(__file__))))


if __name__=='__main__':
    real_capture=control.capture
    with patch.object(party,'Capture',Interval),patch.object(party,'time',Delivery),patch.object(control,'capture',capture):
        control.main()
