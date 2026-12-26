"""用独立 MySQL 行锁验证各频道、同一频道的不同公会和决斗房互不等待。"""
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from threading import Barrier, Thread
from queue import Queue
import os
from struct import pack, unpack_from
import time
import unittest

from mysql_fixture import isolated, connect, loading_data, party
from test_mysql import enter
import benchmark_mysql as b
from test_pvp import request, until

text = b.chars.wire_string


def player(t, index, channel=1):
    """为本次临时库注册独立账号，使用真实频道切换和角色选择。"""
    b.t = t
    b.register(index)
    p = b.authenticate(index)
    p.name = '远行' + '甲乙丙丁戊己庚辛'[index]
    if channel != 1:
        p.change_channel(channel)
    p.roster()
    assert p.create(p.name)[0] == b'\1'
    t.select(p, 0)
    if channel >= 51:
        until(p, 0, 48)
    p.sock.settimeout(3)
    return p


@contextmanager
def blocked(db, cur, query, key, submit):
    """先确认游戏连接在等待本事务，其他命令完成后再确认阻塞未解除。"""
    def waiting():
        """只检查由本测试连接造成的锁等待。"""
        cur.execute('SELECT COUNT(*) FROM performance_schema.data_lock_waits '
                    'WHERE BLOCKING_THREAD_ID=PS_CURRENT_THREAD_ID()')
        return cur.fetchone()[0]
    try:
        cur.execute(query + ' FOR UPDATE', (key,))
        assert len(cur.fetchall()) == 1
        submit()
        end = time.monotonic() + 3
        while not waiting():
            assert time.monotonic() < end, '没有观察到游戏连接在等待行锁'
            time.sleep(.01)
        yield
        assert waiting(), '验证完成前已解除阻塞'
    finally:
        db.rollback()


def fight(t, number):
    """在同一频道创建双人房并确认双方都已进入战斗。"""
    a, b = (player(t, i, 51) for i in [number*2-2, number*2-1])
    assert request(a, 53, b'\1' + bytes(4)) == b'\1'
    assert request(b, 54, pack('<HB', number, 0)) == b'\1' + bytes(8)
    assert request(b, 56, b'\1') == b'\1'
    assert request(a, 209) == b'\1'
    for p in (a, b):
        until(p, 0, 45)
    return a, b


def result(a, b):
    """检查战斗结束时双方的死亡、本人战绩及胜负通知。"""
    assert until(b, 1, 58) == b'\1'
    for p, record in ((a, (1, 0)), (b, (0, 1))):
        assert until(p, 0, 46) == b'\1\0'
        assert unpack_from('<II', until(p, 0, 48)) == record
        assert until(p, 0, 47)[10] == 2


@unittest.skipUnless(os.getenv('DNF_MYSQL_TEST') == '1', '需显式选择专用 MySQL 测试')
class Channels(unittest.TestCase):
    def test_solo_entry_position_rollback(self):
        """单人入场保存最后位置失败时，不消耗本次挑战的疲劳。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            p = player(t, 0)
            b.mask = party.DungeonMachine().loading(*loading_data(t, p.name), mask=0x5566)
            b.gate(p)
            b.command(p, 15)
            b.receive(p, 27)
            cur.execute("CREATE TRIGGER reject_position BEFORE UPDATE ON character_area FOR EACH ROW "
                        "SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='entry position rollback'")
            p.send(16, pack('<HBB', 1, 0, 0))
            with self.assertRaises(EOFError):
                b.receive(p, 16, 1)
            cur.execute("SELECT used_fatigue,cumulative_fatigue FROM characters")
            self.assertEqual(cur.fetchone(), (0, 0))

    def test_party_move_rollback(self):
        """换房扣第二席疲劳失败后，继任队长从原房间重试，不能先收到新房放行。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            (leader, guest), (_, room) = enter(t, 2)
            for i in range(room[10]):
                uid = unpack_from('<H', room, 14 + 11*i)[0]
                leader.send(42, pack('<HH25x', uid, leader.actor))
                for p in (leader, guest):
                    self.assertEqual(b.receive(p, 38)[:2], pack('<H', uid))
                    b.receive(p, 37)
            dest, xy = ((0, 0), (48, 233)) if room[0] else ((0, 1), (560, 348))
            move = pack('<BBII28x', *dest, *xy)
            cur.execute("SELECT character_id FROM characters WHERE name=%s", (guest.name,))
            second, = cur.fetchone()
            cur.execute("CREATE TRIGGER reject_charge BEFORE UPDATE ON characters FOR EACH ROW "
                        "BEGIN IF NEW.character_id=%s AND NEW.used_fatigue>OLD.used_fatigue THEN "
                        "SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='room rollback'; END IF; END", (second,))
            leader.send(48, move)
            b.receive(guest, 26)
            cur.execute("SELECT used_fatigue,cumulative_fatigue FROM characters")
            self.assertEqual(cur.fetchall(), ((1, 1), (1, 1)))
            cur.execute("DROP TRIGGER reject_charge")
            guest.send(48, move)
            self.assertEqual(b.receive(guest, 29)[:2], bytes(dest))
            b.ready([guest])
            cur.execute("SELECT used_fatigue,cumulative_fatigue FROM characters WHERE character_id=%s", (second,))
            self.assertEqual(cur.fetchone(), (2, 2))

    def test_street_and_depart(self):
        """甲的过门及离场写回都被阻塞时，同频道和另一频道仍能响应查询。"""
        with isolated() as t, connect(database=t.database) as db, db.cursor() as cur:
            a, same, other = player(t, 0), player(t, 1), player(t, 2, 10)
            cur.execute('SELECT character_id FROM characters WHERE name=%s', (a.name,))
            key = cur.fetchone()[0]
            query = 'SELECT area FROM character_area WHERE character_id=%s'
            a.send(37, party.position(474, 326, 2))
            with blocked(db, cur, query, key, lambda: a.send(38, pack('<BBHHB', 1, 0, 785, 158, 5))):
                b.check_online(other)
                b.check_online(same)
            self.assertEqual(until(a, 1, 38), bytes(2))
            until(a, 0, 24)
            a.send(37, party.position(786, 158, 5))
            with blocked(db, cur, query, key, lambda: a.send(7)):
                b.check_online(same)
                b.check_online(other)
            self.assertEqual(until(a, 1, 7), b'\1\0')
            cur.execute('SELECT x FROM character_area WHERE character_id=%s', (key,))
            self.assertEqual(cur.fetchone(), (786,))

    def test_parallel_guilds(self):
        """公告持有行锁时，另一公会仍可发公告，跨频道同会成员按提交顺序收到快照。"""
        with isolated() as t, connect(database=t.database) as db, db.cursor() as cur:
            a, other, member = player(t, 0), player(t, 1), player(t, 2, 10)
            for i, master in enumerate((a, other), 1):
                cur.execute('INSERT INTO guilds VALUES(%s,%s,%s)', (i, '同盟'+str(i), 'test'+str(i)))
                cur.execute('INSERT INTO guild_state(guild_id,master) '
                            'SELECT %s,character_id FROM characters WHERE name=%s', (i, master.name))
                cur.execute('INSERT INTO guild_members SELECT character_id,%s,1 FROM characters WHERE name=%s',
                            (i, master.name))
            cur.execute('INSERT INTO guild_members SELECT character_id,1,0 FROM characters WHERE name=%s',
                        (member.name,))
            cur.execute("INSERT INTO guild_messages VALUES(1,'原公告')")
            db.commit()
            msg = text('集合')
            with blocked(db, cur, 'SELECT message FROM guild_messages WHERE guild_id=%s', 1,
                         lambda: a.send(164, msg)):
                member.send(150)
                # 同会的命令在锁释放前不能返回，其他公会仍能继续。
                member.sock.settimeout(.15)
                with self.assertRaises(TimeoutError):
                    member.receive()
                member.sock.settimeout(3)
                self.assertEqual(request(other, 164, text('返回')), b'\1')
                b.check_online(other)
            self.assertEqual(until(a, 1, 164), b'\1')
            self.assertEqual(member.receive(), (0, 139, bytes(1)))
            k, op, info = member.receive()
            self.assertEqual((k, op), (0, 70))
            self.assertIn(msg, info)
            self.assertIn(text(a.name), until(member, 1, 150))
            self.assertIn(text(member.name), request(a, 70))

    def test_parallel_duels(self):
        """第一间房的战绩行锁等待期间，同频道第二间房必须能完成结算。"""
        with isolated() as t, connect(database=t.database) as db, db.cursor() as cur:
            a, b = fight(t, 1)
            c, d = fight(t, 2)
            with blocked(db, cur, 'SELECT character_id FROM characters WHERE name=%s', a.name,
                         lambda: b.send(58, pack('<H', a.actor))):
                d.send(58, pack('<H', c.actor))
                result(c, d)
            result(a, b)
            cur.execute('SELECT COUNT(*),SUM(wins),SUM(losses) FROM pvp_record')
            self.assertEqual(cur.fetchone(), (4, 2, 2))

    def test_selection_lease(self):
        """同账号不同频道的重复选择仍然失败，离场提交后才允许再次选择。"""
        with isolated() as t:
            a = player(t, 0)
            c = t.peer()
            c.change_channel(10)
            c.roster()
            self.assertEqual(request(c, 4, b'\0'), b'\0\x13')
            self.assertEqual(request(a, 7), b'\1\0')
            t.select(c, 0)
            b.check_online(c)

    def test_guild_invitation_across_channels(self):
        """公会邀请、应答、会长移交和名单查询覆盖两个频道，也核对重复邀请。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            a, c = player(t, 0), player(t, 1, 10)
            cur.execute('UPDATE character_progress SET gold=700000')
            title = text('同盟')
            a.send(168)
            for op, body in [(166, title), (167, text('guild60')), (71, b'')]:
                self.assertEqual(request(a, op, body), b'\1')
            until(a, 0, 70)
            self.assertEqual(request(a, 161, text(c.name)), b'\1')
            self.assertEqual(until(c, 0, 159), title+text(a.name))
            self.assertEqual(request(a, 161, text(c.name)), bytes([0, 35]))
            self.assertEqual(request(c, 162, b'\1'), b'\1')
            self.assertEqual(until(a, 0, 160), b'\1'+text(c.name))
            self.assertEqual(until(c, 0, 139), b'\0')
            self.assertIn(text(c.name), request(a, 70))
            self.assertEqual(request(a, 136, text(c.name)+b'\2'), b'\1\0'+text(c.name)+b'\2')
            self.assertEqual(until(c, 0, 139), b'\2')
            self.assertEqual(request(a, 165, text(c.name)), b'\1')
            self.assertEqual(until(c, 0, 139), b'\1')
            self.assertIn(text(a.name), request(c, 150))
            cur.execute('SELECT name FROM characters JOIN guild_state ON character_id=master')
            self.assertEqual(cur.fetchone(), (c.name,))


    def test_duel_rollback(self):
        """第二席写战绩失败时，双方进度保持原值，不允许广播未提交的死亡或胜负。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            a, c = fight(t, 1)
            query = 'SELECT character_id,pvp_grade,pvp_exp FROM characters ORDER BY character_id'
            cur.execute(query)
            before = cur.fetchall()
            cur.execute("CREATE TRIGGER reject_second BEFORE INSERT ON pvp_record FOR EACH ROW "
                        "BEGIN IF NEW.character_id=(SELECT MAX(character_id) FROM characters) THEN "
                        "SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='duel rollback'; END IF; END")
            c.send(58, pack('<H', a.actor))
            with self.assertRaises(EOFError):
                while True:
                    k, op, data = c.receive()
                    self.assertNotIn((k, op), [(1, 58), (0, 46), (0, 47), (0, 48)])
            a.send(7)
            while True:
                k, op, data = a.receive()
                self.assertNotIn((k, op), [(0, 46), (0, 47), (0, 48)])
                if (k, op) == (1, 7):
                    self.assertEqual(data, b'\1\0')
                    break
            cur.execute(query)
            self.assertEqual(cur.fetchall(), before)
            cur.execute('SELECT COUNT(*) FROM pvp_record')
            self.assertEqual(cur.fetchone(), (0,))

    def test_simultaneous_names(self):
        """不同频道不同账号同时建同名角色，数据库只接受一份并返回既有的重名错误。"""
        with isolated() as t, connect(database=t.database) as db, db.cursor() as cur:
            b.t = t
            b.register(1)
            users = [b.authenticate(i) for i in range(2)]
            users[1].change_channel(10)
            for p in users:
                p.roster()
            barrier = Barrier(2, timeout=3)

            def create(p):
                """对齐两个建角请求，验证与先后顺序无关。"""
                barrier.wait()
                return p.create('同名测试')[0]

            with ThreadPoolExecutor(max_workers=2) as pool:
                self.assertCountEqual(list(pool.map(create, users)), [b'\1', b'\0\x12'])
            cur.execute('SELECT COUNT(*) FROM characters JOIN character_progress USING(character_id)')
            self.assertEqual(cur.fetchone(), (1,))

    def test_account_console(self):
        """副职业授予串行化同账号选角列表，但不能卡住第一频道其他玩家。"""
        with isolated(console=True) as t, connect(database=t.database) as db, db.cursor() as cur:
            replies = Queue()

            def collect():
                """限制控制台等待时间，测试结束后随进程管道关闭。"""
                for line in t.process.stdout:
                    replies.put(line.rstrip())

            reader = Thread(target=collect, daemon=True)
            reader.start()
            a = player(t, 0, 10)
            other = player(t, 1)

            def grant():
                """向本次测试进程的标准输入发送原有离线角色管理指令。"""
                print('enchanter ' + a.name, file=t.process.stdin, flush=True)

            grant()
            self.assertIn('角色在线', replies.get(timeout=3))
            self.assertEqual(request(a, 7), b'\1\0')
            cur.execute('UPDATE characters SET level=60 WHERE name=%s', (a.name,))
            db.commit()
            p = t.peer()
            with blocked(db, cur, 'SELECT character_id FROM characters WHERE name=%s', a.name, grant):
                p.send(8, b'\0\0\2')
                p.sock.settimeout(.15)
                with self.assertRaises(TimeoutError):
                    p.receive()
                b.check_online(other)
            self.assertEqual(replies.get(timeout=3), 'enchanter=' + a.name)
            p.sock.settimeout(3)
            self.assertEqual(len(p.read_roster()), 1)
            cur.execute('SELECT job FROM character_expert_jobs')
            self.assertEqual(cur.fetchall(), ((1,),))
