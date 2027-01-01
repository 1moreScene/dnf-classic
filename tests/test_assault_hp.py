"""隔离 TLS 频道验证势力战幸存者 HP、尾报时机、恢复和停战清理。"""
import json
import struct
import subprocess
import time
import unittest

from mysql_fixture import isolated, connect
from test_channel_mysql import b
from test_pvp import request, until
from test_town_presence import position


class ChannelAssaultHp(unittest.TestCase):
    """两个独立账号进入实际突袭，所有 159 均使用客户端的四字节正文。"""

    def console(self, action):
        """只操作本次隔离库关联的临时进程。"""
        self.t.process.stdin.write('power ' + action + '\n')
        self.t.process.stdin.flush()
        result = self.t.process.stdout.readline().strip()
        self.assertTrue(result.startswith(('channel=', 'stopped=', 'character=')), result)
        return result

    def stored(self):
        """数据库使用持久角色号，通知使用每次登录分配的 ActorId。"""
        self.cur.execute('SELECT channel,character_id,hp_percent FROM power_war_hp '
                         'ORDER BY channel,character_id')
        return self.cur.fetchall()

    def enter(self, channel):
        """已加入公会的角色重登时不复用之前的公开身份或参战状态。"""
        peer = b.authenticate(0)
        if channel != 1:
            peer.change_channel(channel)
        peer.roster()
        selected = request(peer, 4, b'\0')
        self.assertEqual(selected[0], 1)
        peer.actor, = struct.unpack_from('<H', selected, 9)
        peer.send(37, position(474, 234, speed=0))
        until(peer, 0, 24)
        return peer

    def join(self, peer, percent):
        """参战后立即取得本人剩余值，使用这次连接的当前编号。"""
        self.assertEqual(request(peer, 205, b'\1'), b'\1\1')
        self.assertEqual(until(peer, 0, 148), struct.pack('<HI', peer.actor, percent))

    def hp_before(self, peer, opcode):
        """按原线序收齐 148，确保恢复值早于战斗起点或区域列表。"""
        seen = []
        for _ in range(256):
            kind, code, data = peer.receive()
            self.assertNotEqual((kind, code), (1, 159))
            if (kind, code) == (0, opcode):
                return seen
            if (kind, code) == (0, 148):
                seen.append(struct.unpack('<HI', data))
        self.fail(f'未收到 {opcode}')

    def move(self, peer, area, x, y):
        """通过实际地图门进入街道。"""
        self.assertEqual(request(peer, 38, struct.pack('<BBHHB', 7, area, x, y, 5)), bytes(2))
        return self.hp_before(peer, 24)

    def rejected(self, peer, *data):
        """用同一连接的 243 作为处理完成的边界，错误报告不能写库或产生回执。"""
        old = self.stored()
        for body in data:
            peer.send(159, body)
        peer.send(243)
        for _ in range(256):
            kind, code, _ = peer.receive()
            self.assertNotIn((kind, code), ((1, 159), (0, 148)))
            if (kind, code) == (1, 243):
                break
        else:
            self.fail('未收到 243')
        self.assertEqual(self.stored(), old)

    def fight(self, a, other, hp):
        """等待 155 加载完毕再查两席的 148，任何客户端都无须先上报初始 HP。"""
        self.assertEqual(request(a, 10, struct.pack('<HBI', other.actor, 5, 0)), b'\1')
        for p in (a, other):
            until(p, 0, 140)
        self.rejected(a, struct.pack('<I', 68))
        for p in (a, other):
            p.send(155)
        for p in (a, other):
            self.assertCountEqual(self.hp_before(p, 142), [(a.actor, hp), (other.actor, 100)])
            until(p, 0, 45)

    def report(self, sender, peer, hp):
        """发送者本人和对方均接收同一 ActorId，服务器不接受指定第三者的命令。"""
        sender.send(159, struct.pack('<I', hp))
        for p in (sender, peer):
            self.assertEqual(until(p, 0, 148), struct.pack('<HI', sender.actor, hp))

    def restart(self):
        """只重启本用例的临时服务器，复用其隔离库，仍采用回环随机端口。"""
        t = self.t
        for p in t.peers:
            p.close()
        args = t.process.args
        t.process.stdin.close()
        t.stop()
        t.process = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                     cwd=b.chars.ROOT, encoding='utf-8')
        host, port = json.loads(t.process.stdout.readline())['listening'].rsplit(':', 1)
        t.address = host, int(port)

    def test_survivor(self):
        """有效阵亡和正常收场、0% 存活、复活满血、中断、重登、跨频道和重启。"""
        with isolated(console=True) as t, connect(t.config, autocommit=True) as db, db.cursor() as cur:
            self.t, self.cur = t, cur
            b.t = t
            b.register(1)
            a, other = b.authenticate(0), b.authenticate(1)
            for i, p in enumerate((a, other), 1):
                p.sock.settimeout(max(50, p.sock.gettimeout() or 0))
                p.roster()
                self.assertEqual(p.create('血量' + '甲乙'[i-1])[0], b'\1')
                cur.execute('UPDATE characters SET level=40 WHERE character_id=%s', (i,))
                t.select(p, 0)
                cur.execute('INSERT INTO guilds(guild_id,name) VALUES(%s,%s)', (i, '会' + str(i)))
                cur.execute('INSERT INTO guild_state(guild_id,master,level) VALUES(%s,%s,5)', (i, i))
                cur.execute('INSERT INTO guild_members VALUES(%s,%s,1)', (i, i))
                cur.execute('INSERT INTO guild_power(guild_id,power) VALUES(%s,%s)', (i, i))
            self.rejected(a, struct.pack('<I', 25))
            self.console('start 1 30')
            for p in (a, other):
                self.join(p, 100)
            self.assertEqual(self.move(a, 0, 597, 400), [(a.actor, 100)])
            self.assertEqual(self.move(other, 4, 313, 384), [(other.actor, 100)])
            for p, gate, dest in [(a, (870, 200), (1, 16, 257)), (a, (1100, 200), (2, 11, 291)),
                                  (other, (11, 200), (5, 873, 262)), (other, (10, 200), (3, 873, 262)),
                                  (other, (10, 200), (2, 883, 215))]:
                p.send(37, position(*gate))
                seen = self.move(p, *dest)
            self.assertCountEqual(seen, [(a.actor, 100), (other.actor, 100)])
            self.assertEqual(until(a, 0, 148), struct.pack('<HI', other.actor, 100))
            self.rejected(a, struct.pack('<I', 52))
            a.send(37, position(420, 240))
            other.send(37, position(430, 240))
            time.sleep(10.1)
            self.fight(a, other, 100)
            self.rejected(a, b'', struct.pack('<I', 101), bytes([255]) * 4, struct.pack('<I', 45) + b'\1')
            self.report(a, other, 68)
            self.report(other, a, 27)
            self.assertEqual(self.stored(), ((1, 1, 68), (1, 2, 27)))
            self.assertEqual(request(other, 157, b'\0'), b'\1')
            for p in (a, other):
                until(p, 0, 144)
                until(p, 0, 41)
            self.assertEqual(self.stored(), ((1, 1, 68),))
            self.rejected(other, struct.pack('<I', 97))
            # 模拟一笔普通报告尚在途中。幸存者最后上报的不足 1% 不能被它抢先占用。
            self.report(a, other, 42)
            self.report(a, other, 0)
            self.assertEqual(self.stored(), ((1, 1, 0),))
            for p in (a, other):
                p.send(258)
                self.assertEqual(self.hp_before(p, 24), [(a.actor, 0)])
            self.rejected(a, struct.pack('<I', 90))
            for p in (a, other):
                self.assertEqual(until(p, 0, 145), struct.pack('<H', other.actor))
            self.fight(a, other, 0)
            self.report(a, other, 63)
            self.report(other, a, 72)
            # 已开打的幸存者不能因对手被判罚而丢失精确余量。被罚者本人不得再次上报。
            self.console('ban 血量乙')
            until(a, 0, 144)
            until(a, 0, 41)
            until(other, 0, 239)
            self.rejected(other, struct.pack('<I', 95))
            self.report(a, other, 54)
            a.send(258)
            self.assertIn((a.actor, 54), self.hp_before(a, 24))
            self.rejected(a, struct.pack('<I', 76))
            self.assertEqual(self.stored(), ((1, 1, 54), (1, 2, 72)))
            self.assertEqual(request(a, 205, b'\0'), b'\1\0')
            self.assertEqual(request(a, 38, struct.pack('<BBHHB', 2, 0, 272, 272, 5)), bytes(2))
            self.assertEqual(request(a, 7), b'\1\0')
            # 仅调整测试库中主动退出的五分钟冷却，不动任何 HP 数据。
            cur.execute('UPDATE character_power SET rejoin_at=0 WHERE character_id=1')
            self.console('start 10 30')
            cross = self.enter(10)
            self.join(cross, 100)
            self.assertEqual(request(cross, 7), b'\1\0')
            self.console('stop 10')
            restored = self.enter(1)
            self.join(restored, 54)
            self.assertEqual(self.move(restored, 0, 597, 400), [(restored.actor, 54)])
            self.restart()
            back = self.enter(1)
            self.join(back, 54)
            self.assertEqual(self.stored(), ((1, 1, 54), (1, 2, 72)))
            self.console('stop 1')
            until(back, 0, 172)
            self.assertEqual(self.stored(), ())
            self.rejected(back, struct.pack('<I', 56))
            self.console('start 1 5')
            self.join(back, 100)


if __name__ == '__main__':
    unittest.main(verbosity=2)
