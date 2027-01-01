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
    return enter_player(t, b.authenticate(index), index, channel)


def guild_players(t, *channels):
    """先完成所有测试账号的注册，再依次选角，避免空闲角色在等待其他注册时离线。"""
    b.t = t
    with ThreadPoolExecutor(max_workers=2) as tasks:
        list(tasks.map(b.register, range(len(channels))))
        peers = list(tasks.map(b.authenticate, range(len(channels))))
    return [enter_player(t, peer, index, channels[index]) for index, peer in enumerate(peers)]


def enter_player(t, p, index, channel):
    """将已登录的测试账号按固定顺序切换频道、创建并选择角色。"""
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
        """公告持有行锁时，另一公会仍可发公告，跨频道同会成员在名册前收到独立公告。"""
        with isolated() as t, connect(database=t.database) as db, db.cursor() as cur:
            a, other, member = guild_players(t, 1, 1, 10)
            for i, master in enumerate((a, other), 1):
                cur.execute('INSERT INTO guilds(guild_id,name) VALUES(%s,%s)', (i, '同盟'+str(i)))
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
            self.assertEqual(member.receive(), (0, 153, msg))
            self.assertEqual(a.receive(), (0, 153, msg))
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
            a, c = guild_players(t, 1, 10)
            cur.execute('UPDATE character_progress SET gold=700000')
            title = text('同盟')
            a.send(168)
            for op, body in [(166, title), (71, b'')]:
                self.assertEqual(request(a, op, body), b'\1')
            until(a, 0, 70)
            self.assertEqual(request(a, 161, text(c.name)), b'\1')
            self.assertEqual(until(c, 0, 159), title+text(a.name))
            self.assertEqual(request(a, 161, text(c.name)), bytes([0, 35]))
            self.assertEqual(request(c, 162, b'\1'), b'\1')
            self.assertEqual(until(a, 0, 160), b'\1'+text(c.name))
            self.assertEqual(until(c, 0, 139), b'\0')
            self.assertIn(text(c.name), request(a, 70))
            # 238 只有本人的备注，不能在请求中再拼接一个目标名。职级 0 也可填写。
            for invalid in [text(''),text('集\n合'),text('一'*11),text(a.name)+text('伪造')]:
                self.assertEqual(request(c,238,invalid), bytes([0,108]))
            memo = text('晚八点集合' * 2)
            self.assertEqual(request(c,238,memo), b'\1')
            for peer in (a,c):
                self.assertEqual(until(peer,0,211), text(c.name)+memo)
            self.assertIn(text(c.name)+memo, request(a,150))
            cur.execute("SELECT memo,joined_at>0 FROM guild_members ORDER BY character_id")
            self.assertEqual(cur.fetchall(), (('',1),('晚八点集合'*2,1)))
            self.assertEqual(request(a, 136, text(c.name)+b'\2'), b'\1\0'+text(c.name)+b'\2')
            self.assertEqual(until(c, 0, 139), b'\2')
            self.assertEqual(request(a, 165, text(c.name)), b'\1')
            self.assertEqual(until(c, 0, 139), b'\1')
            self.assertIn(text(a.name), request(c, 150))
            cur.execute('SELECT name FROM characters JOIN guild_state ON character_id=master')
            self.assertEqual(cur.fetchone(), (c.name,))

    def test_guild_registration_and_blacklist(self):
        """预查不占用名额，只检查名称，登记时复核同名冲突，跨频道邀请及应答都要重新查双方黑名单。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            a, c = guild_players(t, 1, 10)
            self.assertEqual(request(a, 70), b'\0')
            self.assertEqual(request(a, 150), b'\0')
            self.assertEqual(request(a, 238, text('集合')), bytes([0, 34]))
            self.assertEqual(request(a, 76), bytes([0, 34]))
            self.assertEqual(request(a, 71), bytes([0, 109]))
            for value, code in [('', 106), ('同 盟', 108), ('同盟'*6, 106)]:
                self.assertEqual(request(a, 166, text(value)), bytes([0, code]))
            for p in (a, c):
                p.send(168)
                self.assertEqual(request(p, 166, text('荣光')), b'\1')
            cur.execute('UPDATE character_progress SET gold=299999')
            self.assertEqual(request(a, 71), bytes([0, 31]))
            cur.execute('UPDATE character_progress SET gold=300000')
            self.assertEqual(request(a, 71), b'\1')
            self.assertEqual(request(c, 71), bytes([0, 33]))
            self.assertEqual(request(c, 166, text('荣光')), bytes([0, 107]))
            self.assertEqual(request(a, 161, text(a.name)), bytes([0, 3]))
            block = ('INSERT INTO account_blacklist SELECT x.account_id,y.character_id,UNIX_TIMESTAMP() '
                     'FROM characters x JOIN characters y WHERE x.name=%s AND y.name=%s')
            for owner, target in [(c, a), (a, c)]:
                cur.execute(block, (owner.name, target.name))
                self.assertEqual(request(a, 161, text(c.name)), bytes([0, 77]))
                cur.execute('DELETE FROM account_blacklist')
            self.assertEqual(request(a, 161, text(c.name)), b'\1')
            self.assertEqual(until(c, 0, 159), text('荣光') + text(a.name))
            cur.execute(block, (c.name, a.name))
            self.assertEqual(request(c, 162, b'\1'), bytes([0, 77]))
            self.assertEqual(until(a, 0, 160), bytes([77]))
            self.assertEqual(request(c, 162, b'\1'), bytes([0, 103]))
            cur.execute('SELECT gold FROM character_progress ORDER BY character_id')
            self.assertEqual(cur.fetchall(), ((0,), (300000,)))
            cur.execute('SELECT COUNT(*) FROM guild_members')
            self.assertEqual(cur.fetchone(), (1,))

    def test_guild_pages_and_presence(self):
        """超过 96 名时分页，跨频道离线通知后仍按接收人的全部模式同步，满员限制另行核算。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            a, c, outsider = guild_players(t, 1, 10, 1)
            cur.execute("INSERT INTO guilds(guild_id,name) VALUES(9,'同盟')")
            cur.execute('INSERT INTO guild_state(guild_id,master) SELECT 9,character_id FROM characters WHERE name=%s', (a.name,))
            cur.execute('INSERT INTO guild_power(guild_id,points) VALUES(9,123)')
            cur.execute('INSERT INTO guild_members SELECT character_id,9,1 FROM characters WHERE name=%s', (a.name,))
            cur.execute('INSERT INTO guild_members SELECT character_id,9,4 FROM characters WHERE name=%s', (c.name,))
            cur.executemany("INSERT INTO accounts(account_name,password) VALUES(%s,'')",
                            [('roster'+str(i),) for i in range(15)])
            cur.execute("SELECT account_id FROM accounts WHERE account_name LIKE 'roster%%' ORDER BY account_id")
            accounts = [row[0] for row in cur.fetchall()]
            cur.executemany("INSERT INTO characters(account_id,slot_index,name,job) VALUES(%s,%s,%s,0)",
                            [(accounts[i//20],i%20,'离线'+str(i)) for i in range(298)])
            cur.execute("INSERT INTO guild_members SELECT character_id,9,3 FROM characters WHERE name LIKE '离线%%'")
            header = b'\1'+pack('<I',9)+text('同盟')+pack('<IH',123,300)
            self.assertTrue(request(a,70).startswith(header+b'\2'))
            self.assertTrue(request(a,150).startswith(header+bytes([96])))
            for n in (96,96,12):
                page = until(a,1,151)
                self.assertEqual(page[:6], b'\1'+pack('<IB',9,n))
            self.assertEqual(request(a,161,text(outsider.name)), bytes([0,38]))
            self.assertEqual(request(c,7), b'\1\0')
            self.assertEqual(until(a,0,64), bytes([0,10])+text(c.name))
            self.assertTrue(until(a,1,150).startswith(header+bytes([96])))
            for n in (96,96,12):
                page = until(a,1,151)
                self.assertEqual(page[:6], b'\1'+pack('<IB',9,n))
            self.assertIn(text(c.name), page)
            self.assertEqual(page[-8], 255)
            self.assertTrue(request(a,70).startswith(header+b'\1'))

    def test_guild_manage_and_expel(self):
        """拒绝邀请不入会，优秀成员可邀请，副会长名额、任免以及踢出权限同库核验。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            a, deputy, c = guild_players(t, 1, 10, 1)
            cur.execute('UPDATE character_progress SET gold=300000')
            title = text('公会')
            for op, body in [(166, title), (71, b'')]:
                self.assertEqual(request(a, op, body), b'\1')
            gid, = unpack_from('<I', until(a, 0, 71))

            def invite(sender, recipient, yes):
                """核验 159/160 的邀请者和目标姓名，并确认拒绝后无法复用应答。"""
                self.assertEqual(request(sender,161,text(recipient.name)), b'\1')
                self.assertEqual(until(recipient,0,159), title+text(sender.name))
                recipient.send(162, bytes([yes]))
                self.assertEqual(until(sender,0,160), bytes([yes])+text(recipient.name))
                if yes:
                    self.assertEqual(until(recipient,1,162), b'\1')
                    until(recipient,0,70)
                else:
                    self.assertEqual(request(recipient,162,b'\1'), bytes([0,103]))

            def grade(target, value, code=None, owner=None):
                """同级、越级、无权任免副会长和达到上限均不能创建冗余记录。"""
                row = text(target.name)+bytes([value])
                self.assertEqual(request(owner or a,136,row), b'\1\0'+row if code is None else bytes([0,code]))

            invite(a,deputy,0)
            invite(a,deputy,1)
            self.assertEqual(request(deputy,161,text(c.name)), bytes([0,36]))
            grade(deputy,3)
            invite(deputy,c,1)
            self.assertEqual(request(a,165,text(c.name)), bytes([0,86]))
            grade(c,1,88)
            grade(c,0,101)
            grade(deputy,2)
            grade(c,2)
            grade(c,3,102,deputy)
            self.assertEqual(request(deputy,163,text(c.name)), bytes([0,36]))
            cur.execute('SELECT account_id FROM characters WHERE name=%s', (a.name,))
            account, = cur.fetchone()
            for i in range(1,5):
                cur.execute('INSERT INTO characters(account_id,slot_index,name,job) VALUES(%s,%s,%s,1)',
                            (account,i,'候补'+str(i)))
                cur.execute('INSERT INTO guild_members VALUES(%s,%s,3)', (cur.lastrowid,gid))
                reply=request(a,136,text('候补'+str(i))+b'\2')
                self.assertEqual(reply, bytes([0,89]) if i==4 else b'\1\0'+text('候补'+str(i))+b'\2')
            grade(c,4)
            removed = b'\2'+title+text(c.name)
            self.assertEqual(request(deputy,163,text(c.name)), b'\1'+removed)
            cur.execute('SELECT character_id FROM characters WHERE name=%s', (c.name,))
            cid, = cur.fetchone()
            for peer in (a,deputy,c):
                self.assertEqual(until(peer,0,59), pack('<II',gid,cid)+removed)
            self.assertEqual(until(c,0,139), b'\5')
            self.assertNotIn(title, until(c,0,2))
            self.assertEqual(request(c,164,text('公告')), bytes([0,34]))
            self.assertNotIn(text(c.name),request(a,150))

    def test_guild_mail(self):
        """原版 97 直发群信，验证会长、副会长、离线新进成员、非本会拦截和整笔扣款。"""
        from reference_mail_exe import OriginalGuildMail
        original = OriginalGuildMail()
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            a, c, offline, outsider = guild_players(t, 1, 10, 1, 1)
            self.assertEqual(request(offline, 7), b'\1\0')
            cur.execute('UPDATE character_progress SET gold=399999')
            self.assertEqual(request(a, 166, text('同盟')), b'\1')
            self.assertEqual(request(a, 71), b'\1')
            gid, = unpack_from('<I', until(a, 0, 71))
            _, packet, _ = original.send(gid, 1)
            self.assertEqual(request(a, 97, packet), bytes([0,19]))
            cur.execute('INSERT INTO guild_members SELECT character_id,%s,0 FROM characters WHERE name IN (%s,%s)',
                        (gid,c.name,offline.name))
            for body in [packet[:-4]+pack('<I',gid+1), text('其他')+packet[5:],
                         packet[:5]+pack('<I',1)+packet[9:], packet[:12]+pack('<II',3171,1)+packet[20:]]:
                self.assertEqual(request(a, 97, body), bytes([0,17]))
            for p in (c, outsider):
                self.assertEqual(request(p, 97, packet), bytes([0,17]))
            # 模拟另一笔扣款使发送前的会话余额过期，已经暂存的逐人投递必须一同回滚。
            cur.execute('UPDATE character_progress SET gold=99998 WHERE character_id=(SELECT character_id FROM characters WHERE name=%s)', (a.name,))
            self.assertEqual(request(a,97,packet), bytes([0,10]))
            cur.execute('SELECT COUNT(*) FROM character_mail')
            self.assertEqual(cur.fetchone(), (0,))
            cur.execute('UPDATE character_progress SET gold=99999 WHERE character_id=(SELECT character_id FROM characters WHERE name=%s)', (a.name,))
            self.assertEqual(request(a,97,packet), b'\1')
            self.assertEqual(until(c,0,99), b'\1\0')
            self.assertEqual(request(a,97,packet), bytes([0,10]))
            c.send(99)
            self.assertIn(text(a.name)+text('集合'), until(c,0,97))
            self.assertEqual(until(c,1,99), b'\1\0\0')
            self.assertEqual(request(c,7), b'\1\0')
            cur.execute('UPDATE guild_members SET grade=2 WHERE character_id=(SELECT character_id FROM characters WHERE name=%s)', (c.name,))
            c.send(4,b'\0')
            until(c,0,70)
            c.send(37,party.position(474,234,speed=0))
            until(c,0,24)
            self.assertEqual(until(a,0,64), bytes([0,10])+text(c.name))
            self.assertEqual(until(a,0,64), bytes([1,10])+text(c.name))
            self.assertEqual(request(c,97,packet), b'\1')
            self.assertEqual(until(a,0,99), b'\1\0')
            cur.execute('SELECT name,sender,body,m.gold,item_id FROM character_mail m JOIN characters USING(character_id) ORDER BY m.id')
            self.assertEqual(cur.fetchall(), ((c.name,a.name,'集合',0,0),(offline.name,a.name,'集合',0,0),
                                             (a.name,c.name,'集合',0,0),(offline.name,c.name,'集合',0,0)))
            cur.execute('SELECT gold FROM character_progress ORDER BY character_id')
            self.assertEqual(cur.fetchall(), ((49999,), (349999,), (399999,), (399999,)))
            offline.send(4,b'\0')
            until(offline,0,70)
            offline.send(37,party.position(474,234,speed=0))
            self.assertEqual(until(offline,0,99), b'\2\0')
            offline.send(99)
            self.assertEqual(until(offline,0,97).count(text('集合')),2)
            self.assertEqual(until(offline,1,99), b'\1\0\0')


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
