"""通过真实频道回归账号契约、城镇落盘、跨队并行、队员回滚与自动清场事务。"""
import os
import socket
import struct
import unittest
import time

from mysql_fixture import isolated, connect, loading_data, party
import benchmark_mysql as b
import test_cash_shop


def wait_for_writers(cur, count):
    """只统计被本测试事务挡住的会话，确认命令到达后才放开锁。"""
    deadline = time.monotonic() + 3
    while True:
        cur.execute("SELECT COUNT(DISTINCT REQUESTING_THREAD_ID) FROM performance_schema.data_lock_waits "
                    "WHERE BLOCKING_THREAD_ID=PS_CURRENT_THREAD_ID()")
        if cur.fetchone()[0] == count:
            return
        if time.monotonic() >= deadline:
            raise AssertionError(f"未观察到 {count} 个等待中的角色事务")
        time.sleep(.01)


def contract_players(t):
    """同账号两个角色分别登录普通频道，给选角前的测试存档预留初始化机会。"""
    first = t.peer()
    first.roster()
    for name in ("契约甲", "契约乙"):
        t.assertEqual(first.create(name)[0], b'\1')
    second = t.peer()
    second.change_channel(10)
    second.roster()
    return first, second


def enter(t, count):
    """注册全新角色，经组队和过门进入首房。"""
    users = []
    for seat in '甲乙丙丁'[:count]:
        name = "同行" + seat
        player = t.player(name)
        player.name = name
        users.append(player)
    b.mask = party.DungeonMachine().loading(*loading_data(t, users[0].name), mask=0x5566)
    b.form(users)
    for p in users:
        b.gate(p)
    return users, b.enter(users)


def kill_boss(users, info, room):
    """按实际洛兰地图到达领主房，保留普通怪供服务端计时清场。"""
    leader = users[0]
    boss = tuple(info[4:6])
    steps = ([(0, 0)] if room[0] else []) + [(0, 1), (0, 2)] + ([boss] if boss[0] else [])
    while True:
        rows = list(struct.iter_unpack('<HBHHBBBB', room[11:11+11*room[10]]))
        final = tuple(room[:2]) == boss
        for row in rows:
            if final and row[5] != 3:
                continue
            uid = row[2]
            leader.send(42, struct.pack('<HH25x', uid, leader.actor))
            for p in users:
                assert b.receive(p, 38)[:2] == struct.pack('<H', uid)
                b.receive(p, 37)
        if final:
            return uid, {r[2] for r in rows if r[5] != 3}
        dest = steps.pop(0)
        xy = (48, 233) if dest[0] < room[0] else (1300, 216) if dest[0] > room[0] else (560, 348)
        leader.send(48, struct.pack('<BBII28x', *dest, *xy))
        room = [b.receive(p, 29) for p in users][0]
        b.ready(users)


@unittest.skipUnless(os.getenv('DNF_MYSQL_TEST') == '1', '需显式选择本机独立 MySQL 测试')
class MySQL(unittest.TestCase):
    def test_concurrent_contracts(self):
        """同账号的两名角色跨频道开礼包，旧契约续两次，另两项首次开通也叠加。"""
        with isolated() as t, connect(database=t.database) as db, db.cursor() as cur:
            first, second = contract_players(t)
            cur.execute("INSERT INTO character_items(character_id,space,slot,item_id) "
                        "SELECT character_id,0,41,7558 FROM characters")
            cur.execute("INSERT INTO account_premiums SELECT account_id,22,UNIX_TIMESTAMP()+3600 FROM accounts")
            db.commit()
            t.select(first, 0)
            t.select(second, 1)
            players = first, second
            try:
                cur.execute("SELECT expires_at FROM account_premiums WHERE service_id=22 FOR UPDATE")
                old, = cur.fetchone()
                start = int(time.time())
                for p in players:
                    p.send(170, struct.pack('<H', 41))
                wait_for_writers(cur, len(players))
            finally:
                db.rollback()
            for p in players:
                self.assertEqual(p.receive(), (1, 170, struct.pack('<BHIH6I', 1, 41, 0, 3, 741, 1, 742, 1, 744, 1)))
            cur.execute("SELECT service_id,expires_at FROM account_premiums")
            ends = dict(cur.fetchall())
            self.assertEqual(ends[22], old + 4 * 86400)
            for kind, days in [(27, 4), (33, 20)]:
                initial = ends[kind] - days * 86400
                self.assertLessEqual(start, initial)
                self.assertLessEqual(initial, int(time.time()))
            cur.execute("SELECT COUNT(*) FROM character_items WHERE item_id=7558")
            self.assertEqual(cur.fetchone(), (0,))

    def test_lethe_confirmation_precedes_reset(self):
        """固定券已锁定账号契约时，后到的洗点须等固定完成再核验，不能另建备份。"""
        with isolated() as t, connect(database=t.database) as db, db.cursor() as cur:
            player = t.peer()
            player.roster()
            self.assertEqual(player.create("固定技能")[0], b'\1')
            cur.execute("INSERT INTO account_premiums SELECT account_id,33,UNIX_TIMESTAMP()+3600 FROM accounts")
            db.commit()
            t.select(player, 0)
            cur.execute("UPDATE account_premiums SET expires_at=0 WHERE service_id=33")
            player.send(223, b'\1')
            wait_for_writers(cur, 1)
            db.commit()
            self.assertEqual(player.receive(), (1, 223, b'\0\3'))
            cur.execute("SELECT COUNT(*) FROM character_lethe")
            self.assertEqual(cur.fetchone(), (0,))

    def test_other_contract_during_gift(self):
        """甲提取 22 号契约期间乙在另一频道开通 27，甲须收到两份不同的期限通知。"""
        with isolated() as t, connect(database=t.database) as db, db.cursor() as cur:
            first, second = contract_players(t)
            cur.execute("INSERT INTO account_currency SELECT account_id,50000 FROM accounts")
            cur.execute("INSERT INTO account_premiums SELECT account_id,22,UNIX_TIMESTAMP()+3600 FROM accounts")
            db.commit()
            t.select(first, 0)
            t.select(second, 1)
            test_cash_shop.CashShop.buy(self, second, 100039, '契约甲')
            self.assertEqual(first.receive(), (0, 99, b'\1\0'))
            cur.execute("SELECT mail_id FROM cash_gifts")
            key = struct.pack('<I', *cur.fetchone())
            try:
                cur.execute("SELECT expires_at FROM account_premiums WHERE account_id="
                            "(SELECT account_id FROM accounts) AND service_id=22 FOR UPDATE")
                self.assertIsNotNone(cur.fetchone())
                first.send(98, key)
                wait_for_writers(cur, 1)
                test_cash_shop.CashShop.buy(self, second, 100058)
            finally:
                db.rollback()
            kind, op, body = first.receive()
            self.assertEqual((kind, op, body[:3]), (0, 66, b'\2\0\x16'))
            self.assertEqual(first.receive(), (1, 98, b'\1' + key))
            first.sock.settimeout(3)
            self.assertEqual(b.receive(first, 66)[:3], b'\2\0\x1b')

    def test_area(self):
        """连续移动不写库，返回角色选择时只写一次最终位置。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            a = t.player("移动甲")
            cur.execute("CREATE TABLE positions (x BIGINT,y BIGINT)")
            cur.execute("CREATE TRIGGER observe AFTER UPDATE ON character_area "
                        "FOR EACH ROW INSERT INTO positions VALUES(NEW.x,NEW.y)")
            def statements():
                """仅统计当前测试库的游戏进程，排除观察连接自己的 SQL。"""
                cur.execute("SELECT SUM(CAST(VARIABLE_VALUE AS UNSIGNED)) FROM "
                            "performance_schema.status_by_thread JOIN performance_schema.threads USING(THREAD_ID) "
                            "WHERE PROCESSLIST_DB=DATABASE() AND PROCESSLIST_USER='dnf_game' "
                            "AND VARIABLE_NAME='Questions'")
                return int(cur.fetchone()[0])

            def area_io():
                """等待期间另有频道定时任务，只观测本测试库位置表的实际读写。"""
                cur.execute("SELECT COUNT_FETCH,COUNT_INSERT,COUNT_UPDATE,COUNT_DELETE "
                            "FROM performance_schema.table_io_waits_summary_by_table "
                            "WHERE OBJECT_SCHEMA=DATABASE() AND OBJECT_NAME='character_area'")
                return cur.fetchone()

            # 8 号查看资料会查询当前势力战余额。使用已有的 SET_IP 应答确认前面所有移动均已处理。
            with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as udp:
                udp.bind(('127.0.0.1', 0))
                address = socket.inet_aton(udp.getsockname()[0])
                info = b'\1' + address * 2 + struct.pack('>H', udp.getsockname()[1]) + struct.pack('<II', 740, 0)
                t.command(a, 2, info)
                initial = area_io()
                self.assertIsNotNone(initial)
                before = statements()
                for i in range(12):
                    a.send(37, party.position(475+i, 250))
                    a.send(0)
                    t.command(a, 2, info)
                self.assertEqual(statements(), before)
                time.sleep(2.2)
                t.command(a, 2, info)
            self.assertEqual(area_io(), initial)
            cur.execute("SELECT COUNT(*) FROM positions")
            self.assertEqual(cur.fetchone(), (0,))
            t.command(a, 7, expect=b'\1\0')
            self.assertEqual(area_io()[2], initial[2]+1)
            cur.execute("SELECT x,y FROM positions")
            self.assertEqual(cur.fetchall(), ((486, 250),))

    def test_durability(self):
        """检查每次成功回执对应一条已提交写入，扣至零即停止，背包同类物品不变。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            p = t.peer()
            p.roster()
            p.name = "耐久核验"
            self.assertEqual(p.create(p.name)[0], b'\1')
            cur.executemany(
                "INSERT INTO character_items(character_id,space,slot,item_id,additional,attribute,durability,enchant) "
                "SELECT character_id,%s,%s,27000,%s,%s,%s,%s FROM characters WHERE name=%s",
                [(3,9,876,229,17,3639,p.name), (0,3,554,66,13,3600,p.name)])
            t.select(p, 0)
            currency, skills = loading_data(t, p.name)
            values = party.DungeonMachine().loading(currency, skills, 0x5566)
            items = party.DungeonMachine().inventory(currency, [(9,27000,1,5,17)], [(3,27000,1,2,13)], 0x5566)
            b.mask = struct.pack('<I', items) + values[4:]
            b.gate(p)
            b.enter([p])
            durations = []
            for left in range(16, -1, -1):
                start = time.perf_counter()
                b.command(p, 0x33, b'\x09', b'\x01\x09')
                durations.append(1000*(time.perf_counter()-start))
                cur.execute("SELECT durability FROM character_items WHERE space=3 AND slot=9")
                self.assertEqual(cur.fetchone(), (left,))
            b.command(p, 0x33, b'\x09', b'\x00\x15')
            cur.execute("SELECT durability FROM character_items WHERE space=0 AND slot=3")
            self.assertEqual(cur.fetchone(), (13,))
            print("耐久回执毫秒，中位数、最大值", sorted(durations)[8], max(durations))

    def test_party_rollback(self):
        """拒绝第二席的进度写入，核对继任队长仍能击杀同一目标。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            (leader, guest), (_, room) = enter(t, 2)
            uid = struct.unpack_from('<H', room, 14)[0]
            cur.execute("CREATE TRIGGER reject_second BEFORE UPDATE ON character_progress FOR EACH ROW "
                        "BEGIN IF NEW.character_id=(SELECT MAX(character_id) FROM characters) THEN "
                        "SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='test rollback'; END IF; END")
            leader.send(42, struct.pack('<HH25x', uid, leader.actor))
            b.receive(guest, 26)
            cur.execute("SELECT experience FROM character_progress ORDER BY character_id")
            self.assertEqual(cur.fetchall(), ((0,), (0,)))
            cur.execute("DROP TRIGGER reject_second")
            guest.send(42, struct.pack('<HH25x', uid, guest.actor))
            self.assertEqual(b.receive(guest, 38)[:2], struct.pack('<H', uid))
            b.receive(guest, 37)
            cur.execute("SELECT experience FROM character_progress ORDER BY character_id")
            self.assertEqual(cur.fetchall(), ((0,), (15,)))

    def test_independent_rooms(self):
        """锁住甲的进度行，确认乙在甲仍阻塞时可以在同一频道完成击杀。"""
        with isolated() as t, connect(database=t.database) as db, db.cursor() as cur:
            players = []
            for name in ("天甲", "天乙"):
                p = t.player(name)
                p.name = name
                b.mask = party.DungeonMachine().loading(*loading_data(t, name), mask=0x5566)
                b.gate(p)
                room = b.enter([p])[1]
                players.append((p, struct.unpack_from('<H', room, 14)[0]))
            (a, first), (other, second) = players
            cur.execute("SELECT character_id FROM characters WHERE name='天甲'")
            cur.execute("SELECT experience FROM character_progress WHERE character_id=%s FOR UPDATE",
                        cur.fetchone())
            a.send(42, struct.pack('<HH25x', first, a.actor))
            try:
                start = time.monotonic()
                while time.monotonic() - start < 2:
                    cur.execute("SELECT COUNT(*) FROM performance_schema.data_lock_waits "
                                "WHERE BLOCKING_THREAD_ID=PS_CURRENT_THREAD_ID()")
                    if cur.fetchone()[0]:
                        break
                    time.sleep(.01)
                else:
                    self.fail("未观察到甲的进度行等待")
                other.sock.settimeout(2)
                other.send(42, struct.pack('<HH25x', second, other.actor))
                self.assertEqual(b.receive(other, 38)[:2], struct.pack('<H', second))
                b.receive(other, 37)
                cur.execute("SELECT COUNT(*) FROM performance_schema.data_lock_waits "
                            "WHERE BLOCKING_THREAD_ID=PS_CURRENT_THREAD_ID()")
                self.assertGreater(cur.fetchone()[0], 0)
            finally:
                db.rollback()
            self.assertEqual(b.receive(a, 38)[:2], struct.pack('<H', first))
            b.receive(a, 37)

    def test_batch_rollback(self):
        """第二只普通怪结算时强制失败，同一批首只怪的进度也必须撤销。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            users, pair = enter(t, 1)
            p = users[0]
            uid, left = kill_boss(users, *pair)
            self.assertGreater(len(left), 1)
            # 异常断线会更新体力恢复起点，单独核对时间，其他字段必须逐项相同。
            cur.execute("SELECT * FROM character_progress")
            self.assertEqual(cur.description[-1][0], "stamina_updated_at")
            before = cur.fetchall()
            cur.execute("CREATE TRIGGER reject_second BEFORE UPDATE ON character_progress FOR EACH ROW "
                        "BEGIN IF NEW.experience<>OLD.experience THEN SET @ticks=COALESCE(@ticks,0)+1; "
                        "IF @ticks=2 THEN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='test batch rollback'; "
                        "END IF; END IF; END")
            p.send(127, struct.pack('<HH', p.actor, uid) + b.mask[4:])
            b.receive(p, 127)
            with self.assertRaises(EOFError):
                b.receive(p, 38)
            cur.execute("SELECT * FROM character_progress")
            after = cur.fetchall()
            self.assertEqual(len(after), 1)
            self.assertEqual(before[0][:-1], after[0][:-1])
            self.assertGreaterEqual(after[0][-1], before[0][-1])

    def test_batch(self):
        """逐只核对四个收件人，使用 Performance Schema 的线程和事务事件编号识别同一事务。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            users, pair = enter(t, 4)
            uid, left = kill_boss(users, *pair)
            self.assertGreater(len(left), 1)
            cur.execute("CREATE TABLE seen (tid BIGINT, event_id BIGINT, actor BIGINT)")
            cur.execute("CREATE TRIGGER observe AFTER UPDATE ON character_progress FOR EACH ROW "
                        "INSERT INTO seen SELECT THREAD_ID,EVENT_ID,NEW.character_id FROM "
                        "performance_schema.events_transactions_current WHERE THREAD_ID=PS_CURRENT_THREAD_ID() "
                        "AND NEW.experience<>OLD.experience")
            users[0].send(127, struct.pack('<HH', users[0].actor, uid) + b.mask[4:])
            for p in users:
                b.receive(p, 127)
            for p in users:
                pending = set(left)
                while pending:
                    pending.remove(struct.unpack_from('<H', b.receive(p, 38))[0])
                    if not pending:
                        b.receive(p, 31)
                        b.receive(p, 221)
                    b.receive(p, 37)
            cur.execute("SELECT COUNT(*),COUNT(DISTINCT tid,event_id),COUNT(DISTINCT actor) FROM seen")
            observed = cur.fetchone()
            print("清场进度更新次数、事务数、角色数", observed)
            self.assertEqual(observed, (len(left)*4, 1, 4))


if __name__ == '__main__':
    unittest.main()
