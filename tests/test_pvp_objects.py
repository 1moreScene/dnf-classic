"""独立的房主与来客客户端从选图到实际角色接触，检查 MAP 和场地对象的收发。"""
import json
import subprocess
import sys
import struct
import threading
import time
import unittest
from pathlib import Path

import test_pvp as pvp
from party_loss import PartyLoss, reliable_messages

ROOT = Path(__file__).resolve().parents[1]
MAPS = json.loads((ROOT / "docs/pvf-script/evidence/pvp-objects.json").read_bytes())["maps"]


class Evidence(unittest.TestCase):
    """按原图及间接创建的物件核对完整清单。"""

    def test_maps_and_children(self):
        """重读 EXE 和 PVF，不从游戏实现反推脚本预期。"""
        subprocess.run([sys.executable, "-X", "utf8", "tools/pvp_object_evidence.py", "--check"],
                       check=True, cwd=ROOT)
        rows = [row for scene in MAPS.values() for row in scene["rows"]]
        self.assertEqual((len(MAPS), len(rows), len({r[0] for r in rows})), (9, 314, 49))

    def test_runtime(self):
        """验证生成器、雪块、风扇和死亡竞赛精灵上限。"""
        subprocess.run(["cargo", "test", "--locked", "--offline", "-p", "dnf-game", "--lib", "--",
                        "passive_object::breakable::", "pvp_field::"], check=True, cwd=ROOT)


class FairyRace(PartyLoss):
    """等待双方都发出同一实例的 13，再原样放行两方向的数据和重传。"""

    def __init__(self):
        """按源席位和可靠序号去重，区分重传和游戏本身多次发出的消息。"""
        super().__init__()
        self.lock = threading.Lock()
        self.pending = []
        self.hits = {}
        self.removals = {}
        self.masters = {}
        self.damage = {}
        self.blocked = set()
        self.released = False

    def forward(self, receiver):
        """仅阻塞首次接触之后的数据，建房、创建和此前的运动均正常传输。"""
        raw, source = receiver.recvfrom(65535)
        if source[0] != '127.0.0.1' or source[1] not in self.routes:
            return
        _, sender = self.routes[source[1]]
        dest = next(port for port, (_, sock) in self.routes.items() if sock is receiver)
        with self.lock:
            for seat, seq, message in reliable_messages(raw):
                kind, op = struct.unpack_from('<BH', message)
                if kind != 2 or op not in (0x06, 0x13, 0x14, 0x17):
                    continue
                body = bytes((((b << 3) | (b >> 5)) & 255) ^ 4 for b in message[7:])
                if op == 0x06:
                    self.masters[seat, seq, message] = struct.unpack_from('<3H', body)
                elif op == 0x14:
                    self.damage[seat, seq, message] = struct.unpack_from('<4H', body)
                elif op == 0x13:
                    self.hits[seat, seq, message] = struct.unpack_from('<4H', body)
                    self.blocked.add(source[1])
                else:
                    self.removals[seat, seq, message] = struct.unpack_from('<HH', body)
            if source[1] in self.blocked and not self.released:
                self.pending.append((sender, raw, ('127.0.0.1', dest)))
            else:
                sender.sendto(raw, ('127.0.0.1', dest))

    def release(self):
        """重复投递同序号的在途包，检查迟到的命中和移除。"""
        with self.lock:
            self.released = True
            for sender, raw, dest in self.pending:
                sender.sendto(raw, dest)
                sender.sendto(raw, dest)
            self.pending.clear()


class Field(unittest.TestCase):
    """复用房间、选图、控制席和真实频道的离屏流程。"""
    setUp = pvp.Pvp.setUp
    start = pvp.Pvp.start
    stop = pvp.Pvp.stop
    tearDown = pvp.Pvp.tearDown
    peer = pvp.Pvp.peer
    play_clients = pvp.Pvp.play_clients
    close_clients = pvp.Pvp.close_clients

    def test_summon_needle_peer(self):
        """来客从 16 工厂召唤骷髅。两端按 06 选定控制者，核对地刺 13、HP 和 17。"""
        from test_active_status_party import build_test_program
        network = FairyRace()
        network.release()

        def exercise(tick, a, b):
            """只有来客的测试进程具备召唤入口。普通客户端通过网络重建同一只 MOB。"""
            b = tick(1, next_stream=True, ms=1)
            observed = False
            for _ in range(130):
                a = tick(0)
                b = tick(1)
                time.sleep(.008)
                if not a['battle']['monsters'] or not b['battle']['monsters']:
                    continue
                left, = a['battle']['monsters']
                right, = b['battle']['monsters']
                if left['master'] is None or right['master'] is None:
                    continue
                if left['hp'] == right['hp'] and 0 < left['hp'] < left['max_hp']:
                    self.assertEqual(left['identity'], right['identity'])
                    self.assertEqual(left['identity'][0], 0xf001)
                    self.assertEqual(left['master'], right['master'])
                    self.assertEqual(left['team'],right['team'])
                    observed = True
            self.assertTrue(observed, (a['battle']['monsters'],b['battle']['monsters'],network.hits))
            self.assertTrue(any(h[0]==33 and list(h[2:])==left['identity'] for h in network.hits.values()))
            self.assertTrue(any(k[0]==0 and h[:2]==tuple(left['identity']) for k,h in network.masters.items()))
            self.assertTrue(any(h[0]==33 and list(h[2:])==left['identity'] for h in network.damage.values()))
            self.assertIn(tuple(left['identity']),network.removals.values())
            for s in (a,b):
                self.assertEqual(s['battle']['monsters'],[])

        self.play_clients(False, exercise=exercise, map_choice=6, network=network,
                          guest_fixture=(build_test_program(), [dict(type='fixture_pvp_summon')]))

    def test_crossed_haste(self):
        """两端在收到对方命中前都已接触。每端仅本机首个回调生效，只有房主回收。"""
        network = FairyRace()

        def exercise(tick, a, b):
            """两名玩家从两侧走向已同步的 2600，随后检查两个独立客户端的快照。"""
            states = [a, b]
            for _ in range(76):
                states = [tick(i, ms=250) for i in range(2)]
                if all(s['pvp']['fields'] for s in states):
                    break
                time.sleep(.005)
            identity, template, (tx, ty, _) = states[0]['pvp']['fields'][0]
            self.assertEqual(template, 2600)
            self.assertEqual(states[1]['pvp']['fields'][0][0], identity)
            for _ in range(190):
                for i, s in enumerate(states):
                    x, y, _ = s['position']
                    keys = {'ArrowLeft': x>tx+4, 'ArrowRight': x<tx-4,
                            'ArrowUp': y>ty+4, 'ArrowDown': y<ty-4}
                    states[i] = tick(i, keys=keys if s['pvp']['fields'] else {})
                if all(not s['pvp']['fields'] for s in states) and len(network.hits) >= 2:
                    break
                time.sleep(.004)
            network.release()
            for _ in range(20):
                states = [tick(i, keys={}) for i in range(2)]
                time.sleep(.008)
            self.assertEqual({k[0] for k in network.hits}, {0, 1})
            self.assertEqual(len(network.hits), 2)
            self.assertEqual({v[:2] for v in network.hits.values()}, {tuple(identity)})
            self.assertEqual(len({v[2:] for v in network.hits.values()}), 2)
            self.assertEqual([(k[0], list(v)) for k,v in network.removals.items()], [(0, identity)])
            for s in states:
                self.assertFalse(s['pvp']['fields'])
                status, = s['statuses']['[haste]']
                self.assertEqual(status['source']['identity'], identity)
                self.assertNotIn('[haste]', s['others'][0]['statuses'])
            for n in range(35):
                states = [tick(i, ms=500, keys={key: n<3})
                          for i, key in enumerate(('ArrowLeft','ArrowRight'))]
                time.sleep(.006)
            for _ in range(45):
                if all(s['pvp']['fields'] for s in states):
                    break
                states = [tick(i, keys={}) for i in range(2)]
                time.sleep(.01)
            self.assertTrue(all(s['pvp']['fields'] for s in states),
                            [(s['position'],s['statuses'],s['pvp']['fields']) for s in states])
            child, = states[0]['pvp']['fields']
            self.assertNotEqual(child[0], identity)
            self.assertEqual(child[:2], states[1]['pvp']['fields'][0][:2])

        self.play_clients(False, exercise=exercise, network=network)

    def test_guest_haste(self):
        """客端先碰到 2600，房主按相同编号移除并只为对方附加加速。"""
        def exercise(tick, a, b):
            """实际角色走到生成点，不直接写入角色或生成对象。"""
            self.assertEqual(a['map_passives'], [[[33, 10], 4600]])
            for n in range(70):
                a=tick(0,ms=250)
                b=tick(1,ms=250)
                if a['pvp']['fields'] and b['pvp']['fields']:
                    break
                time.sleep(.004)
            self.assertEqual(a['pvp']['fields'][0][2], [650, 250, 50])
            self.assertEqual([r[1] for r in a['pvp']['fields']],[2600])
            self.assertEqual(a['pvp']['fields'][0][:2],b['pvp']['fields'][0][:2])
            for n in range(240):
                x,y,_=b['position']
                keys={'ArrowLeft':x>654,'ArrowRight':x<646,'ArrowUp':y>254,'ArrowDown':y<246}
                b=tick(1,keys=keys)
                a=tick(0)
                if not b['pvp']['fields']:
                    break
            for n in range(8):
                b=tick(1,keys={})
                a=tick(0)
                time.sleep(.01)
            for target in (b, a['others'][0]):
                status, = target['statuses']['[haste]']
                self.assertEqual((status['level'],status['duration'],status['parameters']), (15,20000,[9,9]))
            self.assertFalse(a['pvp']['fields'])
            self.assertFalse(b['pvp']['fields'])
            self.assertFalse(a['statuses'])
            self.assertGreater(b['pvp']['movement'], a['pvp']['movement'])
            for n in range(35):
                b=tick(1,ms=500,keys={'ArrowRight':n<3})
                a=tick(0,ms=500)
                if n<26:
                    self.assertFalse(a['pvp']['fields'])
                time.sleep(.005)
            # 等待轮询接收端。房主按场景毫秒计时，可靠 UDP 重传按墙钟计时。
            for _ in range(45):
                if a['pvp']['fields'] and b['pvp']['fields']:
                    break
                a = tick(0)
                b = tick(1,keys={})
                time.sleep(.01)
            for state in (a,b):
                self.assertEqual([r[1] for r in state['pvp']['fields']], [2600], (state['position'], state['statuses']))
                self.assertNotEqual(state['pvp']['fields'][0][0],status['source']['identity'])
        self.play_clients(False,exercise=exercise)

    def contact(self,tick,choice,a,b):
        """用方向键走到场地物件，检查真实属性和扣血结果。"""
        tx,ty={6:(760,247),7:(445,284),8:(265,223)}[choice]
        hp=a['hp']
        for n in range(240):
            x,y,_=a['position']
            keys={'ArrowLeft':x>tx+4,'ArrowRight':x<tx-4,'ArrowUp':y>ty+4,'ArrowDown':y<ty-4}
            a=tick(0,keys=keys)
            b=tick(1)
            if a['hp']<hp or not any(keys.values()):
                break
        for n in range(41):
            a=tick(0,keys={})
            b=tick(1)
            time.sleep(.012)
        if choice == 8:
            for _ in range(90):
                if '[poison]' in b['others'][0]['statuses']:
                    break
                a = tick(0)
                b = tick(1)
                time.sleep(.01)
        if choice==6:
            self.assertLess(a['hp'],hp)
            self.assertEqual(a['hp'],b['others'][0]['hp'])
        else:
            self.assertEqual((a['pvp']['movement'],a['pvp']['jump']),(510,258))
            if choice==7:
                self.assertFalse(a['statuses'])
            else:
                for s in (a, b['others'][0]):
                    status, = s['statuses']['[poison]']
                    self.assertEqual(status['level'], 1)
                    self.assertEqual(status['source']['identity'][0], 33)
            for _ in range(125):
                a = tick(0, keys={'ArrowRight':True})
                b = tick(1)
                if a['pvp']['movement'] == 850:
                    break
            self.assertEqual((a['pvp']['movement'],a['pvp']['jump']),(850,430))
            if choice == 8:
                # 持续伤害的 0C 延后超过一秒才同步，离开后已有异常仍独立计时。
                for _ in range(32):
                    a = tick(0, ms=250, keys={})
                    b = tick(1, ms=250)
                    time.sleep(.01)
                for _ in range(12):
                    a = tick(0)
                    b = tick(1)
                    time.sleep(.015)
                self.assertLess(a['hp'],hp)
                self.assertEqual(a['hp'],b['others'][0]['hp'])
                self.assertFalse(a['statuses'])

    def test_snowfall(self):
        """保留生产随机抽取，观察房主预警、攻击实例和双方的 HP 交付。"""
        def exercise(tick, a, b):
            """角色在出生点停留，发现预警后以小步长推进，避免跳过攻击帧。"""
            for _ in range(140):
                a = tick(0, ms=1010)
                b = tick(1, ms=1010)
                if any(obj == 48012 for _, obj, _ in a['pvp']['fields']):
                    break
                time.sleep(.013)
            else:
                self.skipTest("本局未随机产生预警，定点预警另由 snow_warning 验证")
            initial = [a['hp'], b['hp']]
            seen = [set(), set()]
            for _ in range(110):
                a = tick(0, ms=30)
                b = tick(1, ms=30)
                for found, state in zip(seen, [a, b]):
                    found.update((tuple(identity), obj, tuple(pos[:2]))
                                 for identity, obj, pos in state['pvp']['fields']
                                 if obj in (48012, 48045))
                time.sleep(.012)
            for found in seen:
                self.assertEqual({obj for _, obj, _ in found}, {48012, 48045})
            self.assertTrue(seen[0].intersection(seen[1]))
            self.assertLess(a['hp'] + b['hp'], sum(initial))
            self.assertEqual(a['hp'], b['others'][0]['hp'])
            self.assertEqual(b['hp'], a['others'][0]['hp'])

        self.play_clients(False, exercise=exercise, map_choice=5)

    def check_map(self, choice):
        """核对 MAP 的原行编号和实际生成子对象，两端不跨用本地猜测的模板序号。"""
        def exercise(tick,a,b):
            """开局先查看两端的场地对象，等待该图首轮生成时间。"""
            rows=MAPS[str(a['map_index'])]['rows']
            required={269,1020,1008,1011,1013,1014,4600,4613,4650,4651,4652,48047}
            expected=[[[33,i],r[0]] for i,r in enumerate(rows) if r[0] in required]
            start = [s['position'] for s in (a,b)]
            for state in (a,b):
                self.assertEqual([r for r in state['map_passives'] if r[1] in required],expected)
            for _ in range({2:36,3:36,4:46,5:46,6:96}.get(choice,6)):
                a=tick(0,ms=500)
                b=tick(1,ms=500)
                time.sleep(.004)
            for _ in range(6):
                a=tick(0)
                b=tick(1)
                time.sleep(.012)
            if choice in (6,7,8):
                self.contact(tick,choice,a,b)
            if choice==9:
                for pos,s in zip(start,(a,b)):
                    if 262<=pos[1]<=362:
                        self.assertLess(s['position'][0],pos[0])
                    elif 164<=pos[1]<=261:
                        self.assertGreater(s['position'][0],pos[0])
            def fields(s):
                """按身份比较模板与平面坐标。正弦浮动的高度随客户端时钟变化。"""
                return sorted((identity,obj,pos[:2]) for identity,obj,pos in s['pvp']['fields'] if obj<3000)
            self.assertEqual(fields(a),fields(b))
            if choice==5:
                self.assertTrue({2954,2957}.issubset({r[1] for r in fields(a)}))
                for state,x in [(a,95),(b,2553)]:
                    if not any(r[2][0]==x for r in fields(a)):
                        self.assertTrue(state['pvp']['fairy_changes'])
            elif choice in [2,3,4]:
                self.assertEqual(sorted(r[1] for r in fields(a)),{2:[2600],3:[2600],4:[2957]}[choice])
                if choice == 4:
                    for _ in range(230):
                        x,y,_=b['position']
                        b=tick(1,keys={'ArrowLeft':x>722,'ArrowRight':x<714,'ArrowUp':y>328,'ArrowDown':y<320})
                        a=tick(0)
                        if not fields(b):
                            break
                    for _ in range(15):
                        b=tick(1,keys={})
                        a=tick(0)
                        time.sleep(.01)
                    self.assertFalse(fields(a))
                    self.assertFalse(fields(b))
                    self.assertFalse(a['pvp']['fairy_changes'])
                    changes={c['kind']:c['value'] for c,_ in b['pvp']['fairy_changes']}
                    # 2957 的槽 14 为 100，2958 的槽 12 才是 80。
                    defense = 60 * 200 / 100
                    self.assertEqual(changes, {0:40, 1:40, 5:defense, 32:defense, 10:3, 11:3})
                    self.assertGreater(b['pvp']['movement'], a['pvp']['movement'])
            elif choice==6:
                self.assertEqual(len(fields(a)),1)
                self.assertIn(fields(a)[0][1],{n*100+i for n in range(20,27) for i in (0,1,2,10,11,12)})
        self.play_clients(False,exercise=exercise,map_choice=choice)


def map_test(choice):
    """每张图单独使用临时数据库，避免上一场结果干扰下一场。"""
    def test(self):
        """两台客户端分别加载和推进同一个 MAP。"""
        self.check_map(choice)
    return test


for number,key in enumerate(MAPS,1):
    if number>1:
        setattr(Field,'test_map_'+key,map_test(number))


if __name__=='__main__':
    unittest.main()
