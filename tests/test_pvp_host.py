"""临时 TLS 频道核对 CheckWinner、EndResult、ResetBattle 和本房的房主提示。"""
import os
import struct
import time
import unittest
import test_pvp
from test_pvp import request, until


class PvpHost(unittest.TestCase):
    """分别从席位协议和两个真实客户端核对房主交接。"""
    setUp, start, stop, tearDown = test_pvp.Pvp.setUp, test_pvp.Pvp.start, test_pvp.Pvp.stop, test_pvp.Pvp.tearDown
    peer, select, players = test_pvp.Pvp.peer, test_pvp.Pvp.select, test_pvp.Pvp.players
    play_clients, close_clients = test_pvp.Pvp.play_clients, test_pvp.Pvp.close_clients

    def settle(self, mode, observer=False):
        """让蓝队获胜。四人战中蓝方首席先死，三号席完成全部击杀。"""
        players = self.players(3 if observer else 4)
        a,b,c = players[:3]
        self.assertEqual(request(a,53,bytes([1,0,0,0,0])),bytes([1]))
        for p in players[1:]:
            self.assertEqual(request(p,101,bytes(1)),bytes([1]))
        self.assertEqual(request(a,57,bytes([mode])),bytes([1]))
        if observer:
            self.assertEqual(request(c,55,bytes([2,4 if mode==0 else 3])),bytes([1]))
        for p in players[1:2] if observer else players[1:]:
            self.assertEqual(request(p,56,bytes([1])),bytes([1]))
        self.assertEqual(request(a,209),bytes([1]))
        kills = [(a,b)] if observer else [(b,a),(a,players[3]),(c,players[3])]
        for dead,killer in kills:
            self.assertEqual(request(dead,58,struct.pack('<H',killer.actor)),bytes([1]))
        for p in players:
            result = until(p,0,47)
            self.assertEqual(result[0],1)
            if not observer:
                # 47 末尾是按分数排名的角色，逐人行才包含击杀和死亡数。
                stats = {struct.unpack_from('<H',result,pos)[0]:struct.unpack_from('<II',result,pos+19)
                         for pos in range(11,11+27*result[10],27)}
                self.assertEqual(stats[b.actor],(0,1))
                self.assertEqual(stats[players[3].actor],(2,0))
        return players

    def test_team(self):
        """胜席与最佳击杀者不同，交接后旧房主失去选图、改模式、踢人和开局权限。"""
        a,b,c,d = self.settle(1)
        for p in (a,a,c,d):
            self.assertEqual(request(p,60),bytes([1]))
        for p in (a,b):
            self.assertEqual(request(p,62,bytes([1,0]))[0],0)
        self.assertEqual(request(b,60),bytes([1]))
        for seat in range(4):
            self.assertEqual(until(a,0,44),bytes([seat,0]))
        self.assertEqual(until(a,0,43)[2:4],bytes([1,8]))
        self.assertEqual(until(a,0,42)[2:4],bytes([1,1]))
        for op,data in [(62,bytes([1,0])),(57,bytes(1)),(55,bytes([2,254])),(209,b'')]:
            self.assertEqual(request(a,op,data)[0],0)
        self.assertEqual(request(b,62,bytes([1,0])),bytes([1]))
        self.assertEqual(request(b,57,bytes(1)),bytes([1]))
        self.assertEqual(request(b,56,bytes([1])),bytes([0,22]))
        for p in (a,c,d):
            self.assertEqual(request(p,56,bytes([1])),bytes([1]))
        self.assertEqual(request(a,60),bytes([0,19]))
        self.assertEqual(request(b,56,bytes([1])),bytes([1]))
        self.assertEqual(until(c,0,45),bytes([1,0]))

    def test_relay(self):
        """擂台交给已被淘汰的胜队首席。"""
        a,b,c,d = self.settle(2)
        for p in (b,c,d,a):
            self.assertEqual(request(p,60),bytes([1]))
        self.assertEqual(until(d,0,42)[2:4],bytes([1,1]))

    def test_missing_winner(self):
        """47 发出后胜席离房，不能顺延到同队其他成员，也不能提前回房。"""
        a,b,c,d = self.settle(1)
        self.assertEqual(request(b,55,bytes([1,254])),bytes([1]))
        self.assertEqual(request(a,57,bytes(1))[0],0)
        for p in (a,c,d):
            self.assertEqual(request(p,60),bytes([1]))
        self.assertEqual(until(a,0,42)[2:4],bytes([1,0]))
        self.assertEqual(request(d,57,bytes(1))[0],0)
        self.assertEqual(request(a,57,bytes(1)),bytes([1]))

    def test_spectator(self):
        """观察者也须确认，不能由原房主或双方选手单独提前结束。"""
        a,b,c = self.settle(0,True)
        for p in (a,b):
            self.assertEqual(request(p,60),bytes([1]))
        self.assertEqual(request(b,62,bytes([1,0]))[0],0)
        self.assertEqual(request(c,60),bytes([1]))
        self.assertEqual(until(a,0,42)[2:4],bytes([1,1]))

    def test_lobby(self):
        """大厅收到八席及新房主，下一场反向获胜时再次交回，准备只发房内。"""
        a,b,lobby = self.players(3)
        self.assertEqual(request(a,53,bytes([1,0,0,0,0])),bytes([1]))
        self.assertEqual(request(b,101,bytes(1)),bytes([1]))
        self.assertEqual(request(a,57,bytes(1)),bytes([1]))
        for old,new,seat in ((a,b,1),(b,a,0)):
            self.assertEqual(request(new,56,bytes([1])),bytes([1]))
            self.assertEqual(request(old,209),bytes([1]))
            self.assertEqual(request(old,58,struct.pack('<H',new.actor)),bytes([1]))
            for p in (old,new):
                self.assertEqual(until(p,0,47)[0],seat)
            # 208 应答前排空大厅已有的名册，随后直接核对回房通知的顺序与收件范围。
            self.assertEqual(request(lobby,208),bytes([1])+bytes(5))
            self.assertEqual(request(old,60),bytes([1]))
            self.assertEqual(request(new,60),bytes([1]))
            kind,op,seats = lobby.receive()
            self.assertEqual((kind,op,seats[2:4]),(0,43,bytes([0,8])))
            kind,op,state = lobby.receive()
            self.assertEqual((kind,op,state[:4]),(0,42,seats[:2]+bytes([1,seat])))

    @unittest.skipUnless(os.environ.get('DNF_PVP_REAL_TIME'), '等待真实结算期限')
    def test_deadline(self):
        """观察席一直不确认，满三十秒仍交接，迟到的命令不能再重置。"""
        a,b,c = self.settle(1,True)
        start = time.monotonic()
        for p in (a,b):
            self.assertEqual(request(p,60),bytes([1]))
        a.sock.settimeout(40)
        self.assertEqual(until(a,0,42)[2:4],bytes([1,1]))
        self.assertAlmostEqual(time.monotonic()-start,30,delta=2)
        self.assertEqual(request(c,60),bytes([0,19]))
        self.assertEqual(request(b,62,bytes([1,0])),bytes([1]))

    def test_clients(self):
        """客席击败原房主，双方回房显示同一条提示并由新房主开启下一局。"""
        def win(tick, host, guest):
            """从第二个客户端输入移动与攻击，两个独立进程分别确认自己的结果。"""
            for n in range(180_000//40):
                x,y,_ = guest['position']
                tx,ty,_ = host['position']
                keys = dict.fromkeys(['ArrowUp','ArrowDown','ArrowRight','ArrowLeft','KeyX','KeyZ'],False)
                if abs(ty-y)>10:
                    keys['ArrowDown' if ty>y else 'ArrowUp']=True
                if abs(tx-x)>43:
                    keys['ArrowRight' if tx>x else 'ArrowLeft']=True
                elif abs(ty-y)<=10:
                    keys['KeyX']=n%6<3
                    keys['KeyZ']=n%30==0
                guest=tick(1,keys=keys)
                host=tick(0)
                if host['hp']==0:
                    break
            self.assertEqual(host['hp'],0)
            for _ in range(180):
                views = [tick(i,ms=200,keys=dict.fromkeys(keys,False)) for i in range(2)]
                if views == [None,None]:
                    break
                time.sleep(.01)
            self.assertEqual(views,[None,None])
            former, current = [tick(i,inspect_waiting=True) for i in range(2)]
            for view in (former,current):
                self.assertEqual(view['room_host'],1)
                self.assertEqual(view['chat_last'],'[比武乙]已成为房主')
                self.assertEqual(len(view['town']['waiting']),2)
            self.assertNotIn('pvp:map',former['controls'])
            self.assertIn('pvp:ready',former['controls'])
            self.assertIn('pvp:map',current['controls'])
            self.assertIn('pvp:kick:0',current['controls'])
            self.assertNotIn('pvp:ready',current['controls'])
            tick(0,click=[510,400])
            for _ in range(100):
                if 'pvp:ready' in tick(1,inspect_waiting=True)['controls']:
                    break
                time.sleep(.02)
            tick(1,click=[510,400])
            for _ in range(120):
                views = [tick(i) for i in range(2)]
                if all(views):
                    break
                time.sleep(.02)
            self.assertTrue(all(views))
            self.assertEqual([v['map_index'] for v in views],[50025,50025])
        self.play_clients(False,exercise=win)


if __name__ == '__main__':
    unittest.main()
