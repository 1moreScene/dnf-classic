"""八账号完整战场。PYTHONPATH=tests .venv/bin/python crates/server/tests/warroom_eight.py -v"""
import os
from pathlib import Path
import struct
import time
import unittest

from test_warroom import WarRoomSession, characters
from reference_pvf import Archive


class EightSeats(WarRoomSession):
    """不改服务端、时钟和 PVF。八个 TLS 客户端按各自收到的帧验证整场。"""

    names = ['战场' + ch for ch in '甲乙丙丁戊己庚辛']
    room = struct.pack('<H', 1)

    def log(self, *args):
        """使用单调时钟记录实际耗时，便于核对阶段和刷怪间隔。"""
        print(f'{time.monotonic() - self.t0:7.2f}s', *args, flush=True)

    def record(self, peer, kind, op, body):
        """只记录建角完成后的游戏消息，供客户端离屏回放。"""
        if self.trace:
            ms = round((time.monotonic() - self.t0) * 1000)
            print(ms, peer.seat, kind, op, body.hex(), sep='\t', file=self.trace, flush=True)

    def packet(self, peer, opcode, kind=0):
        """不得跳过任何战场通知，特别是重复的开战、清怪、复活或结算。"""
        for _ in range(128):
            k, op, body = peer.receive_frame()
            self.record(peer, k, op, body)
            if (k, op) == (kind, opcode):
                return body
            self.assertEqual(k, 0, (peer.seat, k, op, opcode, body))
            self.assertNotIn(op, (38, *range(87, 97)), (peer.seat, opcode, op, body))
        self.fail(f'席位 {peer.seat} 未收到 {kind}/{opcode}')

    def same(self, op, expected=None):
        """所有席位收到的同一广播应逐字节一致。"""
        for p in self.players:
            body = self.packet(p, op)
            if expected is None:
                expected = body
            self.assertEqual(body, expected, (p.seat, op, body, expected))
        return expected

    def heartbeat(self):
        """沿用频道 RTT 请求维持各条连接，不让非控制端因长时间只接收而离线。"""
        for p in self.players:
            p.send(120)
        for p in self.players:
            self.assertIn(self.packet(p, 120, 1), (b'\1', bytes([0, 19])))
        self.ping = time.monotonic()

    def phase(self, state):
        """在同一房号核对每次阶段变化。"""
        self.same(88, struct.pack('<HHB', 1, 1, state))

    def enter(self):
        """三种入房路径合流，核对八人名册、席位、队别和每次更新的对端地址。"""
        self.players = []
        for i, name in enumerate(self.names):
            p = self.login(name, self.before)
            p.seat = i
            self.players.append(p)
            self.record(p, 0, 87, p.war_rooms)
            self.heartbeat()
            self.log(name, '选角完成', p.actor)
        self.assertEqual(len({p.actor for p in self.players}), 8)
        a = self.players[0]
        for i, p in enumerate(self.players):
            if i == 1:
                start = time.monotonic()
                self.command(p, 101, b'\1')
            elif i == 7:
                # 等待其余人看过一段准备倒计时后再邀请末席，检查加入不会重开准备期。
                time.sleep(max(0, start + 10 - time.monotonic()))
                self.command(a, 10, struct.pack('<HBI', p.actor, 3, 0))
                self.assertEqual(self.packet(p, 2), a.identity)
                self.assertEqual(self.packet(p, 7), struct.pack('<HBI', a.actor, 3, 0))
                self.command(p, 11, struct.pack('<HBI', a.actor, 3, 0), struct.pack('<BHB', 1, a.actor, 3))
            else:
                self.command(p, 93, self.room)
            for q in self.players[:i+1]:
                for other in (self.players[:i] if q is p else [p]):
                    self.assertEqual(self.packet(q, 2), other.identity)
                    self.assertEqual(self.details(self.packet(q, 2)), self.details(other.details))
                addresses = self.packet(q, 11)
                self.assertEqual((addresses[0], len(addresses)), (i+1, 1+22*(i+1)))
                for j, other in enumerate(self.players[:i+1]):
                    self.assertEqual(struct.unpack_from('<H', addresses, 1+22*j)[0], other.actor)
                    self.assertEqual(struct.unpack_from('>H', addresses, 11+22*j)[0], other.port)
            self.same(89, self.room + struct.pack('<BBBH', 1, i, 1+i%2, p.actor))
            if i == 1:
                self.phase(1)
            if i == 7:
                self.assertEqual(self.packet(a, 8), struct.pack('<HBI', p.actor, 3, a.actor))
        self.log('指定房间、快速加入、邀请入房完成，阵营 1、2 各四人')
        for name in self.names:
            self.assertEqual(self.status(name)[:2], (5000, 0))
        self.phase(2)
        self.assertGreaterEqual(time.monotonic()-start, 30)
        self.assertLess(time.monotonic()-start, 40, '末席入场重置了准备期')
        for name in self.names:
            self.assertEqual(self.status(name)[:2], (5000, 0))
        self.phase(3)
        self.assertGreaterEqual(time.monotonic()-start, 33)
        self.same(90, b'')
        self.log('开战，准备和锁房实际耗时', round(time.monotonic()-start, 3))

    def balance(self):
        """在不同阶段从数据库检查金币、疲劳和复活币扣减。"""
        for i, name in enumerate(self.names):
            row = self.status(name)
            self.assertEqual((row[0], row[1], row[5]), (self.gold[i], 3, self.coins[i]), name)

    def duel(self, victim, killer, payer):
        """检查有效击杀、敌方复活拒绝、本人或队友付币及全房上限。"""
        p = self.players[victim]
        self.command(p, 95, bytes([killer]))
        self.same(95, struct.pack('<BBBHH', victim, 0, 0, self.pk, self.players[killer].actor))
        self.kc[killer] += self.pk
        target = struct.pack('<H', p.actor)
        self.command(self.players[killer], 44, target, bytes([0, 19]))
        if payer is None:
            self.command(p, 44, target, bytes([0, 22]))
            self.log('第四次付币复活按全房上限拒绝，阵亡者留在结算名单')
        else:
            self.command(self.players[payer], 44, target, b'\1' + target)
            self.same(95, struct.pack('<BBBHH', victim, 1, 1, 0, 65535))
            self.coins[payer] -= 1
            self.log('复活成功，阵亡席、付款席', victim, payer)

    def pickup(self, seat, drop):
        """最后一只怪的金币留到休战，检查本人和旁观者收到的不同内容。"""
        item, index, amount = struct.unpack_from('<HII', drop, 3)
        self.assertEqual(index, 0)
        p = self.players[seat]
        body = struct.pack('<HBB6H', item, 0, 0, 100, 100, 0, 100, 100, 0)
        self.command(p, 46, body)
        for q in self.players:
            expected = struct.pack('<HH', item, p.actor)
            if q is p:
                expected += struct.pack('<I', amount)
            self.assertEqual(self.packet(q, 93), expected)
        self.gold[seat] += amount
        self.command(self.players[(seat+1)%8], 46, body, bytes([0, 21]))

    def wave(self, number):
        """按原始下发表等候每只怪可出场，控制席代报轮流击杀，所有客户端独立验收。"""
        if number > 1:
            self.phase(3)
            self.assertGreaterEqual(time.monotonic()-self.last_report, 30)
        plan = self.same(91)
        began = time.monotonic()
        limit, count = struct.unpack_from('<BH', plan)
        rows = list(struct.iter_unpack('<HBBBBH', plan[3:]))
        self.assertEqual((limit, len(rows)), (9, count))
        self.assertEqual(sum(self.cost[row[1]] for row in rows), self.pool[number])
        self.log(f'第 {number} 波，八端收到 {count} 只，预计出怪 {sum(r[-1] for r in rows[:-1])/1000:.1f}s')
        self.balance()
        if number in (1, 4, 7):
            self.duel(*{1: (1, 0, 1), 4: (4, 3, 6), 7: (3, 2, 5)}[number])
        due = began
        for j, (uid, kind, level, seq, pos, interval) in enumerate(rows):
            self.assertNotIn(uid, self.seen)
            self.assertTrue(level == 30 and seq < self.sizes[kind] and pos < 40 and interval > 0)
            if time.monotonic()-self.ping > 25:
                self.heartbeat()
            time.sleep(max(0, due + 0.15 - time.monotonic()))
            due += interval/1000
            seat = len(self.seen) % 8
            body = struct.pack('<HH4IBHHHH', uid, self.players[seat].actor, 0, 0, 0, 0, 0, 100, 100, 0, 0)
            if j == 0:
                # 让非控制端先报告一次不同归属，心跳应答确认频道已消费无效报告。
                self.players[-1].send(42, body[:2]+struct.pack('<H', self.players[-1].actor)+body[4:])
                self.heartbeat()
            self.last_report = time.monotonic()
            self.players[0].send(42, body)
            if j == 0:
                self.players[0].send(42, body)
            drop = self.same(38)
            self.assertEqual(struct.unpack_from('<H', drop)[0], uid)
            self.assertGreater(drop[2], 0)
            self.same(94, struct.pack('<BH', seat, 1))
            self.seen.add(uid)
            self.kc[seat] += 1
            self.base[seat] += self.exp[kind]
            if number == 10 and j == count-2:
                # 保证阵亡者既不负责最后一击，也不参与末波金币拾取。
                self.duel(5 if seat == 6 else 7, 6, None)
        self.phase(4)
        self.pickup((number-1)%8, drop)
        self.balance()
        self.heartbeat()
        self.log('休战，累计击杀',len(self.seen),'个人 KC',self.kc)

    def result(self):
        """逐席独立计算成绩和升级，检查同分排序、数据库和回城后再次入房。"""
        self.phase(5)
        end = time.monotonic()
        self.assertGreaterEqual(end-self.last_report, 30)
        order = sorted(range(8), key=lambda i: (-self.kc[i],i))
        self.same(96, bytes([8])+b''.join(struct.pack('<BI', i, self.kc[i]) for i in order))
        self.log('全场排名（席位从零开始）', order)
        for i, p in enumerate(self.players):
            fp, sp, base, *bonuses = struct.unpack('<B6I', self.packet(p, 92))
            expected = int(self.base[i]*(1+self.kc[i]*self.factor))
            self.assertEqual((fp, base, bonuses), (min(255,self.kc[i]), expected, [0]*4))
            total = self.before + expected
            level = 1+sum(t<=total for t in self.thresholds[:59])
            points = sum(self.sp[x] for x in range(21,level+1))
            self.assertEqual(sp, points)
            self.assertEqual(self.status(self.names[i]), (self.gold[i],3,level,total,points,self.coins[i]))
            self.log(self.names[i], 'KC',fp,'基础经验',base,'等级',level,'SP',sp,'金币',self.gold[i])
        empty = self.room + b'\x08'+b''.join(struct.pack('<BBH',i,255,65535) for i in range(8))
        self.same(89, empty)
        self.phase(0)
        self.assertGreaterEqual(time.monotonic()-end, 29.8)
        self.command(self.players[0], 93, self.room)
        self.same(89, self.room+struct.pack('<BBBH',1,0,1,self.players[0].actor))
        self.command(self.players[0], 94, bytes([0,255]))
        self.same(89, self.room+struct.pack('<BBBH',1,0,255,65535))
        self.heartbeat()
        self.balance()
        self.log('八席清房、重新入房及退席通过')

    def test_ten_waves(self):
        """按正式时长跑完八席十波，所有期望值独立读取 PVF 和项目 SP 表。"""
        self.t0 = time.monotonic()
        path = os.environ.get('DNF_WARROOM_TRACE')
        self.trace = self.enterContext(Path(path).open('x', encoding='ascii')) if path else None
        root = characters.ROOT
        archive = Archive.open(root/'dnf-client/Script.pvf')
        self.thresholds = list(map(int,archive.read('character/exptable.tbl').split()))
        self.before = self.thresholds[19]-1
        self.sp = dict(tuple(map(int,line.split())) for line in
                       (root/'config/sp_table.etc').read_text('utf8').splitlines() if line[:1].isdigit())
        script = archive.read('dungeon/warroom/grenselos20-30.dgn').decode('ascii')

        def values(tag):
            """按完整标签边界切分数值，不复用服务端的脚本展开逻辑。"""
            return script.split('['+tag+']')[1].split('[')[0].split()

        types = ['common monster','common champion','super champion','boss']
        self.exp = [int(values(t+' exp const')[0]) for t in types]
        self.sizes = [len(values('spawn '+t+' index')) for t in types]
        self.pool = list(map(int, values('spawn step resource pool')))
        self.cost = list(map(int, values('monster type spawn cost')))
        self.factor = struct.unpack('<f',struct.pack('<f',float(values('kill count const')[0])))[0]
        self.pk = int(values('player kc')[0])
        self.kc, self.base, self.seen = [0]*8, [0]*8, set()
        self.gold, self.coins = [2500]*8, [1]*8
        self.enter()
        self.assertEqual(int(values('spawn step max')[0]),10)
        for number in range(1,11):
            self.wave(number)
        self.result()


if __name__ == '__main__':
    unittest.main()
