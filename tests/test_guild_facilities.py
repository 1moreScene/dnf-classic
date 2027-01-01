"""对照原基地确认窗口、两张五行脚本表与隔离频道的升级事务。"""
from contextlib import closing
from pathlib import Path
import re
import struct
import time
import unittest

import mysql_database
import test_power
import test_town_presence
from test_pvp import request, until
from reference_dungeon_exe import DungeonMachine
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]


class NativeFacilities(unittest.TestCase):
    """仅读取本地客户端。实际执行参数取值、阶段递增、命令头和正文的写入。"""

    def test_roles(self):
        """角色表和窗口工厂分别决定能否选中功能、是否存在实现。"""
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        roles = {}
        for path in pvf.by_path:
            if path.endswith('.npc'):
                found = re.findall(rb'\[(?:\w+ guild agit|guild storage)\]', pvf.read(path).lower())
                if found:
                    roles[path] = found
        self.assertEqual(roles, {'npc/birken.npc': [b'[create guild agit]', b'[delete guild agit]']})
        m = DungeonMachine()
        self.assertEqual(m.read_i(0xA6EE2C + (0x3B - 0x22) * 4), 0xA6EA1A)
        self.assertEqual(m.read_i(0xA6EA25), 168)
        self.assertEqual(m.read_i(0x4A41BD), 171)
        self.assertEqual(m.read_i(0x9946D8 + 168 * 4), 0x9941FE)
        for window in (171, 172, 173):
            self.assertEqual(m.read_i(0x9946D8 + window * 4), 0x9946C6)
        for op, name, address in [
            (244, 'UPGRADE_GUILD_AGIT', 0x41FC50),
            (261, 'GUILD_CARGO_PUSH_ITEM', 0x41FFD5),
            (262, 'GUILD_CARGO_POP_ITEM', 0x41FFD5),
            (263, 'GUILD_CARGO_MOVE_ITEM', 0x41FFD5),
        ]:
            at = m.read_i(0xFB1C60 + 4 * op)
            text = ('ENUM_CMDPACKET_' + name + '\0').encode('utf-16le')
            self.assertEqual(m.cpu.mem_read(at, len(text)), text)
            index = m.cpu.mem_read(0x4202B8 + op - 1, 1)[0]
            self.assertEqual(m.read_i(0x41FFF0 + index * 4), address)
        for code, label in [(1, 44013), (36, 25005), (100, 19140), (178, 21493),
                            (180, 21496), (184, 21494), (185, 1660), (186, 21508)]:
            index = m.cpu.mem_read(0x4210C4 + code - 1, 1)[0]
            self.assertEqual(m.read_i(m.read_i(0x4210A0 + index * 4) + 1), label)

    def test_agit_packet(self):
        """执行 9A44F0 等三段原取价、9A4787→576750；对比报价和确认时选用的行。"""
        from unicorn.x86_const import UC_X86_REG_ESP, UC_X86_REG_EAX
        m = DungeonMachine()
        rules = [(1, 2000000, 6000, 3500), (2, 20000, 2000, 2), (3, 30000, 3000, 3),
                 (4, 40000, 4000, 4), (5, 50000, 5000, 5)]
        m.write_i(0x108C6B4, m.owner)
        m.write_i(m.owner + 0x24, m.table)
        m.write_i(m.owner + 0x28, m.table + len(rules) * 16)
        for index, row in enumerate(rules):
            m.cpu.mem_write(m.table + 16 * index, struct.pack('<4I', *row))
        m.write_i(m.bp - 4, m.owner)
        m.write_i(m.owner + 0x2C, m.vector)
        for current, (target, gold, points, tickets) in enumerate(rules[1:], 1):
            m.write_i(m.vector + 4, current)
            for start, end, label, required in [
                (0x9A44F0, 0x9A4508, 21480, points),
                (0x9A4536, 0x9A454E, 21481, tickets),
                (0x9A457C, 0x9A4594, 21482, gold),
            ]:
                m.run(start, end, edi=current)
                sp = m.cpu.reg_read(UC_X86_REG_ESP)
                self.assertEqual((m.read_i(sp), m.read_i(sp + 4)), (label, required))
            for start, end in [(0x9A46D1, 0x9A46E1), (0x9A4720, 0x9A4730)]:
                m.run(start, end, edi=current)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX), m.table)
            m.parts = []
            m.write_i(m.obj + 0x21C, 0)
            m.run(0x9A4787, 0x57677A)
            self.assertEqual(struct.unpack_from('<BH', m.parts[0]), (1, 244))
            self.assertEqual(m.parts[1:], [bytes([target])])


class Facilities(unittest.TestCase):
    """隔离 MySQL 频道，使用同一个公会内的多个连接验证持久化和回包顺序。"""
    setUp, tearDown = test_power.GuildServices.setUp, test_power.GuildServices.tearDown
    start, stop = test_power.GuildServices.start, test_power.GuildServices.stop
    peer, seed = test_power.GuildServices.peer, test_power.GuildServices.seed

    def enter(self, peer, index, grade, stage=1):
        """消费带有公会身份的实际选角通知，二阶段及以上才跟随 205。"""
        data = request(peer, 4, bytes([index]))
        self.assertEqual(data[0], 1)
        peer.actor = struct.unpack_from('<H', data, 9)[0]
        peer.read_player_sync()
        self.assertEqual(peer.receive(), (0, 139, bytes([grade])))
        self.assertEqual(peer.receive()[:2], (0, 70))
        if stage > 1:
            self.assertEqual(peer.receive(), (0, 205, bytes([stage])))
        peer.send(37, test_town_presence.position(474, 234, speed=0))
        until(peer, 0, 24)
        until(peer, 1, 70)

    def test_agit_upgrade(self):
        """244 复核权限、材料期限和阶段。只扣一次目标行，已在基地的同会玩家按 205 换图。"""
        a = self.seed([(0, 73, 3261, 1, 0, b'', 0), (0, 74, 3261, 13, 0, b'', 0)])
        self.assertEqual(a.create('会员乙')[0], b'\1')
        b = self.peer()
        b.roster()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            with db:
                db.execute("INSERT INTO guilds(guild_id,name) VALUES(1,'One')")
                db.execute("INSERT INTO guild_state(guild_id,master,level) VALUES(1,1,4)")
                db.execute("INSERT INTO guild_members VALUES(1,1,1),(2,1,4)")
                db.execute("INSERT INTO guild_power(guild_id,points) VALUES(1,1999)")
                db.execute("UPDATE character_progress SET gold=19999 WHERE character_id=1")
            self.enter(a, 0, 1, 0)
            self.assertEqual(request(a, 244), bytes([0, 1]))
            self.assertEqual(request(a, 244, bytes([2, 1])), bytes([0, 1]))
            self.assertEqual(request(a, 244, bytes([2])), bytes([0, 180]))
            db.execute("INSERT INTO guild_agit VALUES(1,1)")
            self.assertEqual(request(a, 244, bytes([2])), bytes([0, 1]))
            db.execute("UPDATE guild_state SET level=5")
            for stage in [0, 1, 3, 6, 255]:
                self.assertEqual(request(a, 244, bytes([stage])), bytes([0, 186]))
            self.assertEqual(request(a, 244, bytes([2])), bytes([0, 178]))
            db.execute("UPDATE guild_power SET points=14000")
            db.execute("UPDATE character_items SET expires_at=1 WHERE slot=74")
            self.assertEqual(request(a, 244, bytes([2])), bytes([0, 184]))
            db.execute("UPDATE character_items SET expires_at=0 WHERE slot=74")
            self.assertEqual(request(a, 244, bytes([2])), bytes([0, 185]))
            self.assertEqual(db.execute("SELECT points FROM guild_power").fetchone(), (14000,))
            self.assertEqual(db.execute("SELECT stage FROM guild_agit").fetchone(), (1,))
            self.assertEqual(db.execute("SELECT SUM(additional) FROM character_items WHERE item_id=3261").fetchone(), (14,))
            db.execute("UPDATE character_progress SET gold=140000 WHERE character_id=1")
            self.enter(b, 1, 4)
            self.assertEqual(request(b, 244, bytes([2])), bytes([0, 36]))

            def travel(area, x):
                """基地内仅在第二和第四阶段确认跳转到下一张地图。"""
                body = struct.pack('<BBHHB', 8, area, x, 249, 5)
                self.assertEqual(request(b, 38, body), bytes(2))
                self.assertEqual(until(b, 0, 23)[2:-1], body)
                until(b, 0, 24)

            b.send(37, test_town_presence.position(872, 226))
            travel(0, 45)
            remaining = 14
            for stage in range(2, 6):
                raw = bytes([stage])
                self.assertEqual(request(a, 244, raw), b'\1')
                self.assertEqual(a.receive(), (0, 205, raw))
                self.assertEqual(a.receive()[:2], (0, 14))
                remaining -= stage
                for peer in (a, b):
                    if peer == b:
                        self.assertEqual(until(b, 0, 205), raw)
                        self.assertEqual(b.receive(), (0, 139, b'\4'))
                    kind, op, data = peer.receive()
                    self.assertEqual((kind, op), (0, 70))
                    self.assertEqual(struct.unpack_from('<I', data, 13)[0], remaining * 1000)
                if stage == 2:
                    travel(1, 37)
                if stage == 4:
                    travel(2, 32)
                self.assertEqual(request(a, 244, raw), bytes([0, 186]))
                self.assertEqual(db.execute("SELECT stage FROM guild_agit").fetchone(), (stage,))
                self.assertEqual(db.execute("SELECT points FROM guild_power").fetchone(), (remaining * 1000,))
                self.assertEqual(db.execute("SELECT gold FROM character_progress WHERE character_id=1").fetchone(),
                                 (remaining * 10000,))
                self.assertEqual(db.execute("SELECT COALESCE(SUM(additional),0) FROM character_items WHERE item_id=3261").fetchone(),
                                 (remaining,))
            self.assertEqual(request(a, 244, b'\6'), bytes([0, 186]))
            self.assertEqual(request(a, 7), b'\1\0')
            self.enter(a, 0, 1, 5)

    def test_storage(self):
        """多人开仓、五次扩容、锁定与绑定、陈旧版本、分堆交换、装扮期限、金币与解散保护。"""
        from test_guild import chat, text
        storage = 65532
        sockets = struct.pack('<HIHI', 1, 2050, 1, 0) + bytes(18)
        a = self.seed([(0, 73, 3261, 15, 0, b'', 0), (0, 74, 3171, 20, 0, b'', 0),
                       (0, 9, 27106, 711, 31, b'', 0), (0, 41, 1200, 1, 0, b'', 0),
                       (1, 4, 39000, 1, 1, sockets, 4102444800)])
        self.assertEqual(a.create('副会长乙')[0], b'\1')
        b = self.peer()
        b.roster()

        def snapshot(peer, stage, capacity, gold, revision, count):
            """检查服务端的完整快照，按实际线序跳过日志后核对物品数量。"""
            body = until(peer, 0, storage)
            self.assertEqual(struct.unpack_from('<IBHIIIBB', body), (1, stage, capacity, gold, revision, 0, 0, count))
            offset = 21
            for _ in range(count):
                when, length = struct.unpack_from('<II', body, offset)
                self.assertGreater(when, 0)
                self.assertGreater(length, 0)
                offset += 8 + length + 9
            return body, struct.unpack_from('<H', body, offset)[0]

        def move(peer, op, src, dst, n, revision, error=None):
            """发送两个端点和客户端最后看到的版本，检查应答是否先于新快照。"""
            body = struct.pack('<HIHIII', *src, *dst, n, revision)
            self.assertEqual(request(peer, op, body), b'\1' if not error else bytes([0, error]))

        def coins(peer, put, amount, revision, error=None):
            """金币只通过独立子命令转移，禁止伪造零号背包物品。"""
            body = struct.pack('<BBII', 3, put, amount, revision)
            self.assertEqual(request(peer, storage, body), b'\1' if not error else bytes([0, error]))

        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            with db:
                db.execute("UPDATE character_items SET sealed=1,enhance_type=128 WHERE slot=9")
                db.execute("INSERT INTO guilds(guild_id,name) VALUES(1,'One')")
                db.execute("INSERT INTO guild_state(guild_id,master,level) VALUES(1,1,5)")
                db.execute("INSERT INTO guild_members VALUES(1,1,1),(2,1,2)")
                db.execute("INSERT INTO guild_power(guild_id,points) VALUES(1,15000)")
                db.execute("UPDATE character_progress SET gold=9999 WHERE character_id=1")
                db.execute("UPDATE character_progress SET gold=0 WHERE character_id=2")
            self.enter(a, 0, 1, 0)
            self.assertEqual(request(a, storage, b'\0'), bytes([0, 180]))
            db.execute("INSERT INTO guild_agit VALUES(1,1)")
            self.enter(b, 1, 2)
            self.assertEqual(request(b, storage, b'\0'), b'\1')
            self.assertEqual(snapshot(b, 0, 0, 0, 0, 0)[1], 0)
            self.assertEqual(request(b, storage, bytes([2, 1])), bytes([0, 36]))
            for grade in (0, 4, 3, 2):
                db.execute("UPDATE guild_members SET grade=? WHERE character_id=2", (grade,))
                self.assertEqual(request(b, storage, b'\0'), b'\1' if grade in (2, 3) else bytes([0, 36]))
                if grade in (2, 3):
                    snapshot(b, 0, 0, 0, 0, 0)
            self.assertEqual(request(a, storage, bytes([3, 2])), bytes([0, 1]))
            self.assertEqual(request(a, storage, bytes([2, 2])), bytes([0, 186]))
            self.assertEqual(request(a, storage, bytes([2, 1])), bytes([0, 185]))
            self.assertEqual(db.execute("SELECT points FROM guild_power").fetchone(), (15000,))
            self.assertFalse(db.execute("SELECT * FROM guild_storage").fetchall())
            db.execute("UPDATE character_progress SET gold=150500 WHERE character_id=1")
            for stage, slots in enumerate([16, 40, 64, 88, 112], 1):
                self.assertEqual(request(a, storage, bytes([2, stage])), b'\1')
                self.assertEqual(a.receive()[:2], (0, 14))
                self.assertEqual(a.receive()[:2], (0, 70))
                self.assertEqual(snapshot(a, stage, slots, 0, stage, 0), snapshot(b, stage, slots, 0, stage, 0))
            self.assertEqual(request(a, storage, bytes([2, 6])), bytes([0, 186]))
            self.assertEqual(db.execute("SELECT points FROM guild_power").fetchone(), (0,))
            self.assertFalse(db.execute("SELECT 1 FROM character_items WHERE item_id=3261").fetchall())
            coins(a, True, 501, 5, 185)
            coins(a, True, 500, 5)
            self.assertEqual(snapshot(a, 5, 112, 500, 6, 1), snapshot(b, 5, 112, 500, 6, 1))
            self.assertEqual(request(a, 242), bytes([0, 1]))
            chat(a, '/解散公会', 3)
            self.assertEqual(until(a, 0, 12), bytes(3) + text('当前状态无法解散公会。'))
            coins(b, False, 500, 5, 23)
            coins(b, False, 501, 6, 23)
            coins(b, False, 500, 6)
            self.assertEqual(snapshot(a, 5, 112, 0, 7, 2), snapshot(b, 5, 112, 0, 7, 2))
            self.assertEqual(db.execute("SELECT gold FROM character_progress ORDER BY character_id").fetchall(), [(0,), (500,)])
            move(a, 261, (41, 1200), (0, 0), 1, 7, 23)
            move(a, 261, (74, 3171), (112, 0), 1, 7, 23)
            move(a, 261, (74, 3171), (0, 0), 21, 7, 23)
            db.execute("INSERT INTO character_item_locks VALUES(1,0,74,0)")
            move(a, 261, (74, 3171), (0, 0), 12, 7, 23)
            db.execute("DELETE FROM character_item_locks")
            move(a, 261, (74, 3171), (0, 0), 12, 7)
            self.assertEqual(snapshot(a, 5, 112, 0, 8, 3)[1], 1)
            self.assertEqual(snapshot(b, 5, 112, 0, 8, 3)[1], 1)
            move(b, 263, (0, 3171), (111, 0), 4, 8)
            move(a, 261, (9, 27106), (1, 0), 1, 9)
            move(b, 263, (1, 27106), (111, 3171), 1, 10)
            move(b, 263, (1, 3171), (0, 3171), 4, 11)
            self.assertEqual(request(a, 242), bytes([0, 1]))
            move(b, 262, (111, 27106), (74, 0), 1, 12, 23)
            move(b, 262, (111, 27106), (10, 0), 1, 12)
            move(b, 262, (0, 3171), (75, 0), 12, 13)
            move(a, 261, (4, 39000), (0, 0), 1, 14)
            move(b, 262, (0, 39000), (4, 0), 1, 15)
            self.assertEqual(request(a, storage, bytes([1]) + bytes(4)), b'\1')
            self.assertEqual(snapshot(a, 5, 112, 0, 16, 8)[1], 0)
            self.assertEqual(db.execute("SELECT character_id,slot,additional FROM character_items WHERE item_id=3171 ORDER BY 1").fetchall(),
                             [(1, 74, 8), (2, 75, 12)])
            self.assertEqual(db.execute("SELECT character_id,slot,additional,durability,sealed,enhance_type FROM character_items WHERE item_id=27106").fetchone(),
                             (2, 10, 711, 31, 1, 128))
            self.assertEqual(db.execute("SELECT character_id,space,avatar_sockets,expires_at FROM character_items WHERE item_id=39000").fetchone(),
                             (2, 1, sockets, 4102444800))
            self.assertEqual(db.execute("SELECT character_id,deposit,item_id,amount FROM guild_storage_log ORDER BY revision").fetchall(),
                             [(1, 1, 0, 500), (2, 0, 0, 500), (1, 1, 3171, 12), (1, 1, 27106, 1),
                              (2, 0, 27106, 1), (2, 0, 3171, 12), (1, 1, 39000, 1), (2, 0, 39000, 1)])
            self.assertEqual(request(a, 242), b'\1')
            self.assertEqual(db.execute("SELECT stage,gold,revision FROM guild_storage").fetchone(), (0, 0, 17))
            self.assertEqual(request(b, storage, b'\0'), bytes([0, 180]))
            # A62FA1 限制两次尝试至少相隔 100ms，同文另有 1s 保护，第二次使用另一条原命令。
            time.sleep(.13)
            chat(a, '/guilddisband', 3)
            self.assertEqual(until(a, 0, 61), b'')
            self.assertFalse(db.execute("SELECT 1 FROM guild_storage_log").fetchall())

    def test_storage_concurrent(self):
        """两频道同时取同一件物品只能有一方入账。核对过期清理、历史翻页和最后一人退会。"""
        from test_guild import text
        storage = 65532
        a = self.seed([(0, 74, 3171, 10, 0, b'', 0)])
        self.assertEqual(a.create('优秀乙')[0], b'\1')
        b = self.peer()
        b.change_channel(10)
        b.roster()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            with db:
                db.execute("INSERT INTO guilds(guild_id,name) VALUES(1,'One')")
                db.execute("INSERT INTO guild_state(guild_id,master,level) VALUES(1,1,5)")
                db.execute("INSERT INTO guild_members VALUES(1,1,1),(2,1,3)")
                db.execute("INSERT INTO guild_agit VALUES(1,1)")
                db.execute("INSERT INTO guild_storage(guild_id,stage,revision) VALUES(1,1,255)")
                db.executemany("INSERT INTO guild_storage_log VALUES(1,?,UNIX_TIMESTAMP(),1,'甲',1,0,?)",
                               [(n, n) for n in range(1, 256)])
            self.enter(a, 0, 1)
            self.enter(b, 1, 3)
            self.assertEqual(request(a, 261, struct.pack('<HIHIII', 74, 3171, 0, 0, 10, 255)), b'\1')
            view = until(a, 0, storage)
            self.assertEqual(view, until(b, 0, storage))
            self.assertEqual(struct.unpack_from('<IBHIIIBB', view), (1, 1, 16, 0, 256, 0, 1, 255))
            self.assertEqual(request(b, storage, struct.pack('<BI', 1, 1)), b'\1')
            history = until(b, 0, storage)
            self.assertEqual(struct.unpack_from('<IBHIIIBB', history), (1, 1, 16, 0, 256, 1, 0, 1))
            self.assertEqual(struct.unpack_from('<BII', history, 31), (1, 0, 1))
            pop = struct.pack('<HIHIII', 0, 3171, 75, 0, 10, 256)
            for peer in (a, b):
                peer.send(262, pop)
            self.assertCountEqual([until(p, 1, 262) for p in (a, b)], [b'\1', bytes([0, 23])])
            self.assertEqual(db.execute("SELECT item_id,slot,additional FROM character_items WHERE item_id=3171").fetchall(),
                             [(3171, 75, 10)])
            self.assertEqual(db.execute("SELECT COUNT(*) FROM guild_storage_log").fetchone(), (257,))
            self.assertTrue(request(b, 163, text('')).startswith(b'\1\1'))
            db.execute("INSERT INTO guild_storage_items VALUES(1,2,3171,1,0,0,0,0,0,0,X'',0)")
            self.assertEqual(request(a, 163, text('')), bytes([0, 87]))
            db.execute("UPDATE guild_storage_items SET expires_at=1")
            self.assertEqual(request(a, 262, struct.pack('<HIHIII', 2, 3171, 76, 0, 1, 257)), bytes([0, 23]))
            self.assertEqual(struct.unpack_from('<I', until(a, 0, storage), 11), (258,))
            self.assertFalse(db.execute("SELECT 1 FROM guild_storage_items").fetchall())
            self.assertTrue(request(a, 163, text('')).startswith(b'\1\1'))
            self.assertFalse(db.execute("SELECT 1 FROM guild_storage").fetchall())
