"""独立核对 60 版好友包、真实频道会话、持久化、黑名单联动及老库升级。"""
import os
from struct import pack, unpack_from
import unittest

from mysql_fixture import connect, isolated, loading_data
from reference_dungeon_exe import DungeonMachine
from test_channel_mysql import blocked, guild_players, player, text
from test_characters import ROOT
from test_pvp import request, until
from test_whisper import whisper
import test_town_presence as town
import migrate_mysql
import mysql_local


def relation(name, cid, channel, blocked=False, level=1, job=0, grow=0):
    """按原版通知 56 写出一条固定 42 字节记录。"""
    return pack('<BBB30sHBBIB', channel, blocked, channel != 255, name.encode('gbk'),
                level, job, grow, cid, channel)


def identity(cur, peer):
    """通过独立管理连接读取本次临时测试库的角色号和账号号。"""
    cur.execute('SELECT character_id,account_id FROM characters WHERE name=%s', (peer.name,))
    return cur.fetchone()


def add(peer, name, cid, channel, level=1, job=0, grow=0):
    """先收解除黑名单的 129，再收新增 63，最后的 54 或 55 由调用者核验。"""
    peer.send(63, text(name))
    assert until(peer, 1, 129) == b'\1' + text(name)
    assert until(peer, 1, 63) == b'\1' + text(name) + pack('<BBBIBB', level, job, grow, cid, channel, channel)


def reselect(t, peer, channel=None):
    """退回并重新选角，接收本次首次入城的新列表，禁止沿用旧缓存。"""
    assert request(peer, 7) == b'\1\0'
    if channel is not None:
        peer.change_channel(channel)
    peer.roster()
    del peer.friend_list
    t.select(peer, 0)


class NativeFriends(unittest.TestCase):
    """原始 PE 的通知表、命令表和字段宽度检查。"""

    def test_dispatch(self):
        """命令和通知有独立分发入口，列表为每行 0x2A 字节，新增的等级只读一字节。"""
        raw = (ROOT / 'raw-exe/DNF.exe').read_bytes()
        for op, expected in [(54, 0x43081F), (55, 0x4308A5), (56, 0x4306BA)]:
            self.assertEqual(unpack_from('<I', raw, 0x38438 + 4*op)[0], expected)
        for op, expected in [(63, 0x41891F), (64, 0x418B80), (128, 0x418C36), (129, 0x418D54)]:
            self.assertEqual(unpack_from('<I', raw, 0x1FFF0 + 4*raw[0x202B8 + op - 1])[0], expected)
        self.assertEqual(raw[0x306E6:0x306E8], b'\x6a\x2a')
        for at, target in [(0x4306E9, 0xBC82F0), (0x418965, 0xB3E570), (0x418973, 0xBC8210),
                           (0x41897E, 0xBC8210), (0x418989, 0xBC8210), (0x418995, 0xBC82A0),
                           (0x4189A3, 0xBC8210), (0x4189B1, 0xBC8210), (0x418B9F, 0xB3E570)]:
            instruction, displacement = unpack_from('<Bi', raw, at - 0x400000)
            self.assertEqual((instruction, at + 5 + displacement), (0xE8, target))

    def test_native_records(self):
        """原样执行 56、63、54、55、64 的读包及名册操作，直接观察原版 0x154 字节记录。"""
        from reference_physics_exe import OriginalPhysics
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EIP, UC_X86_REG_ESP

        m = OriginalPhysics()
        m.write_i(0x108C6D0, m.obj)
        m.cpu.mem_write(m.obj + 8, pack('<III', m.vector, m.vector, m.vector + 3*0x154))
        # 只提供外部代码页转换、线程临时区、词条与输出边界。地图上没有同名角色。
        m.cpu.mem_write(0xB70FE0, b'\xb8' + pack('<I', m.owner_table) + b'\xc3')
        m.write_i(0x107F5AC, m.code + 0x630)
        m.write_i(0x108C6F0, m.owner_table + 0x300)
        for addr in (m.code + 0x630, 0xB2EB90, 0x401CD0):
            m.cpu.mem_write(addr, b'\xc3')
        for addr in (0x56E200, 0x56E250):
            m.cpu.mem_write(addr, bytes.fromhex('31c0 c20400'))
        m.cpu.mem_write(0xA5BD20, bytes.fromhex('c21400'))

        def convert(cpu, address, size, user):
            """固定行和变长姓名经两个原版转换入口，都按 GBK 解码。"""
            ptr = m.read_i(cpu.reg_read(UC_X86_REG_ESP) + 4)
            name = bytes(cpu.mem_read(ptr, 30)).split(b'\0')[0].decode('gbk')
            cpu.mem_write(m.owner, name.encode('utf-16le') + bytes(2))
            cpu.reg_write(UC_X86_REG_EAX, m.owner)

        for addr in (0xB71070, 0xB71190):
            m.cpu.mem_write(addr, b'\xc3')
            m.cpu.hook_add(UC_HOOK_CODE, convert, begin=addr, end=addr)

        def consume(start, end, body):
            """填入当次包体，命令分发已取走成功字节。原 BC8210、BC82A0、BC82F0 自行消费。"""
            m.cpu.mem_write(m.table, body)
            m.write_i(0x118C750, m.table)
            m.write_i(0x118C754, len(body))
            m.cpu.reg_write(UC_X86_REG_EBP, 0x200E000)
            m.cpu.reg_write(UC_X86_REG_ESP, 0x2008000)
            m.write_i(0x200E00C, 1)
            m.cpu.emu_start(start, end, count=100000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
            self.assertEqual((m.read_i(0x118C750), m.read_i(0x118C754)), (m.table + len(body), 0))

        def row(index):
            """读取原容器的短名、等级、职业、转职、觉醒、在线频道、角色号和屏蔽标志。"""
            base = m.vector + index * 0x154
            self.assertLess(base, m.read_i(m.obj + 12))
            name = bytes(m.cpu.mem_read(base + 4, 2 * m.read_i(base + 0x14))).decode('utf-16le')
            return (name, *(m.read_i(base + i) for i in (0x1C, 0x20, 0x24, 0x28, 0x30, 0x34)),
                    m.cpu.mem_read(base + 0x13C, 1)[0])

        consume(0x4306BA, 0x430815, b'\2' + relation('甲', 344, 10, True, 54, 2, 0x12)
                + relation('乙', 777, 255, True, 30, 3, 4))
        self.assertEqual(row(0), ('甲', 54, 2, 2, 1, 10, 344, 1))
        # 离线行在 4307C4 跳过 572A80，屏蔽位保留构造器的零值。
        self.assertEqual(row(1), ('乙', 30, 3, 4, 0, -1, 777, 0))
        consume(0x41891F, 0x41FFD5, text('丙') + pack('<BBBIBB', 39, 4, 0x12, 888, 10, 10))
        self.assertEqual(row(2), ('丙', 39, 4, 2, 1, 10, 888, 0))
        consume(0x43081F, 0x430877, b'\5' + text('丙') + b'\1')
        self.assertEqual(row(2)[-3:], (5, 888, 1))
        consume(0x4308A5, 0x4308F6, b'\xff' + text('丙') + b'\0')
        self.assertEqual(row(2)[-3:], (-1, 888, 0))
        consume(0x418B80, 0x41FFD5, text('乙'))
        self.assertEqual((m.read_i(m.obj + 12), row(1)[0]), (m.vector + 2*0x154, '丙'))


@unittest.skipUnless(os.getenv('DNF_MYSQL_TEST') == '1', '需显式选择专用 MySQL 测试')
class FriendNetwork(unittest.TestCase):
    """在独立 MySQL 临时库和本机随机端口的 Rust 频道间发送真实命令。"""

    def test_gbk_identity(self):
        """兼为合法 UTF-8 的 GBK 姓名在建角、好友查找和删角确认中保持原字。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            a = player(t, 1, 10)
            b = t.peer()
            self.assertEqual(b.roster(), [])
            for b.name in ('十一', '普通角色'):
                ack, roster = b.create(b.name)
                self.assertEqual(ack, b'\1')
                self.assertEqual(roster[0]['name'], b.name)
                add(a, b.name, identity(cur, b)[0], 255)
                self.assertEqual(until(a, 0, 55), b'\xff' + text(b.name) + b'\0')
                self.assertEqual(request(a, 64, text(b.name)), b'\1' + text(b.name))
                self.assertEqual(request(b, 6, b'\0' + text(b.name)), b'\1')
                self.assertEqual(b.read_roster(), [])

    def test_tutorial_presence(self):
        """教学战斗的队伍登记不能提前公布好友在线或私聊地址，回房后两者同时生效。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            a = player(t, 1, 10)
            p = t.peer()
            p.roster()
            p.name = '教学好友'
            cur.execute('DROP TRIGGER fixture_completed_tutorial')
            self.assertEqual(p.create(p.name)[0], b'\1')
            self.assertEqual(request(p, 4, b'\0')[83:86], bytes([1, 0, 0]))
            p.read_player_sync()
            self.assertEqual(p.receive(), (0, 136, b'0000000'))
            self.assertEqual(request(p, 15), b'\0\x15')
            p.send(16, pack('<HBB', 10000, 0, 0))
            self.assertEqual(p.receive()[:2], (0, 28))
            self.assertEqual(p.receive()[:2], (0, 29))
            self.assertFalse(hasattr(p, 'friend_list'))
            add(a, p.name, identity(cur, p)[0], 255)
            self.assertEqual(until(a, 0, 55), b'\xff' + text(p.name) + b'\0')
            whisper(a, p.name, '入城前')
            self.assertEqual(until(a, 0, 65), b'\1\1' + text(p.name) + text('入城前'))
            self.assertEqual(request(p, 153, pack('<IB', 30, 1)), b'\1\0')
            p.send(40, DungeonMachine().loading(*loading_data(t, p.name), 0x5566))
            until(p, 0, 30)
            p.send(45)
            until(p, 0, 3)
            self.assertEqual(p.friend_list, b'\0')
            self.assertEqual(until(a, 0, 54), b'\1' + text(p.name) + b'\0')
            whisper(a, p.name, '入城后')
            self.assertEqual(until(p, 0, 65), b'\1\0' + text(a.name) + text('入城后'))

    def test_cross_channel_presence(self):
        """单向添加、跨频道、反向拉黑、重新选角、断线、删除，以及失败码和原始包长。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            a, b = guild_players(t, 1, 10)
            aid, _ = identity(cur, a)
            bid, _ = identity(cur, b)
            self.assertEqual((a.friend_list, b.friend_list), (b'\0', b'\0'))
            for invalid in (text(''), text(a.name), text('不存在'), text(b.name)+b'X', text('a'*30)):
                self.assertEqual(request(a, 63, invalid), bytes([0, 1]))
            self.assertEqual(request(a, 64, text(b.name)), bytes([0, 21]))
            add(a, b.name, bid, 10)
            self.assertEqual(until(a, 0, 54), b'\x0a' + text(b.name) + b'\0')
            # 过门会重新登记街道路由，同频道不应触发好友上下线。
            town.TownPresence.cross(t, b, town.position(474, 326, 2), 0, 785, 158)
            a.send(130)
            self.assertEqual(a.receive(), (1, 130, b'\1\0'))
            self.assertEqual(request(a, 63, text(b.name)), bytes([0, 18]))
            cur.execute('SELECT character_id,friend_id FROM character_friends')
            self.assertEqual(cur.fetchall(), ((aid, bid),))
            b.send(128, text(a.name))
            self.assertEqual(until(b, 1, 64), b'\1' + text(a.name))
            self.assertEqual(until(b, 1, 128), b'\1' + text(a.name))
            self.assertEqual(until(a, 0, 54), b'\x0a' + text(b.name) + b'\1')
            reselect(t, a)
            self.assertEqual(a.friend_list, b'\1' + relation(b.name, bid, 10, True))
            self.assertEqual(request(b, 129, text(a.name)), b'\1' + text(a.name))
            self.assertEqual(until(a, 0, 54), b'\x0a' + text(b.name) + b'\0')
            self.assertEqual(request(b, 7), b'\1\0')
            self.assertEqual(until(a, 0, 55), b'\xff' + text(b.name) + b'\0')
            reselect(t, a)
            self.assertEqual(a.friend_list, b'\1' + relation(b.name, bid, 255))
            b.change_channel(1)
            b.roster()
            t.select(b, 0)
            self.assertEqual(b.friend_list, b'\0')
            self.assertEqual(until(a, 0, 54), b'\1' + text(b.name) + b'\0')
            b.close()
            self.assertEqual(until(a, 0, 55), b'\xff' + text(b.name) + b'\0')
            self.assertEqual(request(a, 64, text(b.name)), b'\1' + text(b.name))
            reselect(t, a)
            self.assertEqual(a.friend_list, b'\0')

    def test_account_and_rollback(self):
        """同账号双角色在不同频道关注同一人，账号拉黑、加回和事务失败均检查持久化与推送。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            a, other = t.peer(), t.peer()
            a.roster()
            for name in ('角色甲', '角色乙'):
                self.assertEqual(a.create(name)[0], b'\1')
            other.change_channel(10)
            other.roster()
            t.select(a, 0)
            t.select(other, 1)
            target = player(t, 1)
            tid, _ = identity(cur, target)
            for p, sibling in ((a, other), (other, a)):
                add(p, target.name, tid, 1)
                self.assertEqual(until(sibling, 1, 129), b'\1' + text(target.name))
                self.assertEqual(until(p, 0, 54), b'\1' + text(target.name) + b'\0')
            a.send(128, text(target.name))
            for p in (a, other):
                self.assertEqual(until(p, 1, 64), b'\1' + text(target.name))
            self.assertEqual(until(a, 1, 128), b'\1' + text(target.name))
            cur.execute('SELECT count(*) FROM character_friends')
            self.assertEqual(cur.fetchone(), (0,))
            self.assertEqual(request(other, 130)[:-3], b'\1\1' + text(target.name))
            cur.execute("CREATE TRIGGER reject_unblock BEFORE DELETE ON account_blacklist FOR EACH ROW "
                        "SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='friend rollback'")
            other.send(63, text(target.name))
            self.assertEqual(other.receive(), (1, 63, bytes([0, 21])))
            a.send(130)
            kind, op, body = a.receive()
            self.assertEqual((kind, op, body[:-3]), (1, 130, b'\1\1' + text(target.name)))
            cur.execute("DROP TRIGGER reject_unblock")
            cur.execute('SELECT (SELECT count(*) FROM character_friends),'
                        '(SELECT count(*) FROM account_blacklist),black_point FROM character_blacklist_reputation')
            self.assertEqual(cur.fetchone(), (0, 1, 1))
            add(other, target.name, tid, 1)
            self.assertEqual(until(a, 1, 129), b'\1' + text(target.name))
            self.assertEqual(request(a, 130), b'\1\0')
            cur.execute('SELECT c.name,f.friend_id,r.black_point FROM character_friends f '
                        'JOIN characters c ON c.character_id=f.character_id '
                        'JOIN character_blacklist_reputation r ON r.character_id=f.friend_id')
            self.assertEqual(cur.fetchall(), (('角色乙', tid, 0),))
            self.assertEqual(until(other, 0, 54), b'\1' + text(target.name) + b'\0')

            # 甲在 SQL 行锁上等待，乙同时请求加回。甲提交时送给乙的 64 必须先于乙的 63。
            with connect(database=t.database, autocommit=False) as lock, lock.cursor() as cursor:
                cur.execute("SELECT account_id FROM characters WHERE name='角色甲'")
                account, = cur.fetchone()
                query = 'SELECT account_id FROM accounts WHERE account_id=%s'
                with blocked(lock, cursor, query, account, lambda: a.send(128, text(target.name))):
                    other.send(63, text(target.name))
                    timeout = other.sock.gettimeout()
                    other.sock.settimeout(.15)
                    try:
                        with self.assertRaises(TimeoutError):
                            other.receive()
                    finally:
                        other.sock.settimeout(timeout)
            for peer, ops in ((a, (64, 128, 129)), (other, (64, 129))):
                for op in ops:
                    self.assertEqual(peer.receive(), (1, op, b'\1' + text(target.name)))
            self.assertEqual(other.receive(), (1, 63, b'\1' + text(target.name) + pack('<BBBIBB', 1, 0, 0, tid, 1, 1)))
            self.assertEqual(until(other, 0, 54), b'\1' + text(target.name) + b'\0')
            self.assertEqual(request(a, 130), b'\1\0')

            # 排除的是自己这个角色，允许同一账号下的另一名角色。
            cur.execute("SELECT character_id FROM characters WHERE name='角色乙'")
            sibling, = cur.fetchone()
            add(a, '角色乙', sibling, 10)
            self.assertEqual(until(a, 0, 54), b'\x0a' + text('角色乙') + b'\0')
            self.assertEqual(until(other, 1, 129), b'\1' + text('角色乙'))

    def test_offline_capacity(self):
        """上限只占本人角色的 32 条关系，校验离线、职业成长、GM、重复优先级和删角级联。"""
        with isolated() as t, connect(database=t.database, autocommit=True) as db, db.cursor() as cur:
            a, b, c = guild_players(t, 1, 1, 10)
            aid, aa = identity(cur, a)
            _, ba = identity(cur, b)
            _, ca = identity(cur, c)
            cur.execute('UPDATE accounts SET gm_enabled=1 WHERE account_id=%s', (ba,))
            self.assertEqual(request(a, 63, text(b.name)), bytes([0, 90]))
            cur.execute('UPDATE accounts SET gm_enabled=0 WHERE account_id=%s', (ba,))
            # 预置 31 名离线好友，再用真实命令完成满额、删除与补位。
            cur.executemany('INSERT INTO characters(account_id,slot_index,name,job,level,grow_type) '
                            'VALUES(%s,%s,%s,2,51,17)',
                            [(ba if i <= 16 else ca, (i-1)%16+1, f"离线{i:02}") for i in range(1, 33)])
            cur.execute("INSERT INTO character_friends SELECT %s,character_id FROM characters "
                        "WHERE slot_index>0 AND name<>'离线32'", (aid,))
            cur.execute("SELECT character_id FROM characters WHERE name='离线32'")
            tid, = cur.fetchone()
            add(a, '离线32', tid, 255, 51, 2, 17)
            reselect(t, a)
            self.assertEqual(a.friend_list[0], 32)
            self.assertEqual(a.friend_list[-42:], relation('离线32', tid, 255, False, 51, 2, 17))
            self.assertEqual(request(a, 63, text('离线32')), bytes([0, 18]))
            self.assertEqual(request(a, 63, text(c.name)), bytes([0, 4]))
            self.assertEqual(request(a, 64, text('离线01')), b'\1' + text('离线01'))
            add(a, c.name, identity(cur, c)[0], 10)
            cur.execute('DELETE FROM characters WHERE character_id=%s AND account_id<>%s', (tid, aa))
            reselect(t, a)
            self.assertEqual(a.friend_list[0], 31)
            self.assertNotIn('离线32'.encode('gbk'), a.friend_list)

    def test_partial_upgrade(self):
        """已有黑名单的旧库只补好友表，后续增补师徒表或重复升级不改变已有社交关系。"""
        with migrate_mysql.isolated_database() as (config, name):
            with mysql_local.connect(database=name, autocommit=True) as db, db.cursor() as cur:
                cur.execute('SHOW CREATE TABLE character_friends')
                fresh = cur.fetchone()
                cur.execute('DROP TABLE character_friends')
                migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, config)
                cur.execute("INSERT INTO accounts(account_name,password) VALUES('fixture','fixture')")
                account = cur.lastrowid
                cur.executemany('INSERT INTO characters(account_id,slot_index,name,job) VALUES(%s,%s,%s,0)',
                                [(account, 0, '甲'), (account, 1, '乙')])
                cur.execute('INSERT INTO character_friends SELECT min(character_id),max(character_id) FROM characters')
                cur.execute("INSERT INTO account_blacklist SELECT account_id,character_id,7 FROM characters WHERE name='甲'")
                cur.execute("INSERT INTO character_blacklist_reputation(character_id,black_point) "
                            "SELECT character_id,1 FROM characters WHERE name='甲'")
                for table in reversed(migrate_mysql.MENTOR_TABLES):
                    cur.execute(f'DROP TABLE {table}')
                migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, config)
                migrate_mysql.ensure_dungeon_schema(mysql_local.ADMIN, config)
                cur.execute('SHOW CREATE TABLE character_friends')
                self.assertEqual(cur.fetchone(), fresh)
                cur.execute('SELECT a.name,b.name,r.black_point,d.created_at FROM character_friends f '
                            'JOIN characters a ON a.character_id=f.character_id '
                            'JOIN characters b ON b.character_id=f.friend_id '
                            'JOIN account_blacklist d ON d.target_character=a.character_id '
                            'JOIN character_blacklist_reputation r ON r.character_id=a.character_id')
                self.assertEqual(cur.fetchall(), (('甲', '乙', 1, 7),))
                for table in migrate_mysql.MENTOR_TABLES:
                    cur.execute(f'SELECT count(*) FROM {table}')
                    self.assertEqual(cur.fetchone(), (0,))


if __name__ == '__main__':
    unittest.main()
