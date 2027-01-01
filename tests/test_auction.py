"""临时 MySQL、三个真实连接及频道 1 和 10 的拍卖行事务回归。"""
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from struct import pack, unpack_from
import unittest

import mysql_database
import test_mail
import test_town_presence


NONE = 0xFFFFFFFF
ALL = pack("<IH5B", 0, 10002, 6, 0, 31, 0, 0)


def register(slot=73, item=3171, count=4, bid=100, buyout=900, space=0):
    """961D4E 的两个单字节位置和四个双字。"""
    return pack("<BBIIII", space, slot, item, count, bid, buyout)


def request(peer, opcode, data=b"", updates=0):
    """检索等待 196，其余等待各自的确认。库存通知在提交后先到。"""
    peer.send(opcode, data)
    for _ in range(updates):
        assert peer.receive()[:2] == (0, 14)
    kind, op, body = peer.receive()
    assert (kind, op) == (1, 196 if opcode == 197 else opcode), (kind, op, body)
    return body


class NativeAuction(unittest.TestCase):
    """隔离运行固定版本通知读包和结果词条分派。"""

    def test_command_writers(self):
        """执行 192～199 的原始写包器，仅提供物品字段、入口寄存器和请求对象。"""
        from reference_dungeon_exe import DungeonMachine
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EDX
        m = DungeonMachine()
        def send(start, stop, opcode, expected, edi=None):
            """截取写入队列的头部和追加片段，停在网络提交之前。"""
            m.parts = []
            m.write_i(m.obj+0x21c, 0)
            m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
            m.run(start, stop, edi=edi)
            self.assertEqual(unpack_from("<H", m.parts[0], 1), (opcode,))
            self.assertEqual(b"".join(m.parts[1:]), expected)

        # 物品虚表 +18 取脚本、+34 取件数。普通材料未通过装备动态类型转换。
        m.write_i(m.owner+0xf4, m.vector)
        m.write_i(m.vector, m.table)
        m.write_i(m.vector+8, 3171)
        m.write_i(m.table+0x18, m.code+0x300)
        m.cpu.mem_write(m.code+0x300, bytes.fromhex("8bc1 c3"))
        m.write_i(m.table+0x34, m.code+0x310)
        m.cpu.mem_write(m.code+0x310, bytes.fromhex("b804000000 c3"))
        m.cpu.mem_write(0xc5ba03, bytes.fromhex("31c0 c3"))
        send(0x966afe, 0x966b8b, 192, pack("<IB", 3171, 0))
        m.write_i(m.owner+0xd4, 73)
        m.write_i(m.owner+0xd8, 0)
        for i, (bid, buyout) in enumerate(((100, 900), (0, 900), (100, 0), (900, 900))):
            # 入口跳板只加载 EBX，两个哨兵由 961D36..961D48 原指令设置。
            entry = m.code+0x400+i*16
            m.cpu.mem_write(entry, pack("<BIBi", 0xbb, buyout, 0xe9, 0x961d36-entry-10))
            expected = register(bid=bid if bid != buyout and bid else NONE, buyout=buyout or NONE)
            send(entry, 0x961e01, 193, expected, edi=bid)
        key = 0x102030405060708
        m.write_i(m.bp-8, key)
        m.cpu.reg_write(UC_X86_REG_EDX, key >> 32)
        send(0xa3b73b, 0xa3b759, 194, pack("<Q", key))
        m.write_i(m.bp-8, key)
        m.cpu.reg_write(UC_X86_REG_EAX, key >> 32)
        send(0xa3be90, 0xa3bec2, 195, pack("<IQ", 100, key), edi=100)
        m.write_i(m.bp-12, key)
        m.cpu.reg_write(UC_X86_REG_EDX, key >> 32)
        send(0xa3bf3f, 0xa3bf71, 195, pack("<IQ", 900, key), edi=900)
        m.cpu.mem_write(m.owner+0x12c, pack("<IBBB", 60, 2, 8, 2))
        m.cpu.mem_write(m.owner+0x134, pack("<II", 3171, 27106))
        m.write_i(m.owner+0x184, 123)
        send(0x9608d0, 0x9609b6, 196, pack("<IBBBHII", 60, 2, 8, 2, 123, 3171, 27106))
        m.cpu.mem_write(m.owner+0x188, ALL)
        send(0x9609df, 0x960ab7, 197, ALL)
        send(0x961961, 0x96196b, 198, b"")
        send(0x961937, 0x961941, 199, b"")

    def test_row_readers(self):
        """原接收分支读两条不同记录，核对三种行距和末尾游标。只替换堆内存分配。"""
        from reference_dungeon_exe import DungeonMachine
        m = DungeonMachine()
        m.cpu.mem_write(0xc487f8, b"\xb8"+pack("<I", m.table)+b"\xc3")
        m.write_i(0x108c6f0, m.obj)
        m.write_i(m.bp+12, 1)
        for start, end, size, header, expected in [
            (0x41ec71, 0x41ece9, 91, pack("<IH", 63, 2), (63, 2, m.table)),
            (0x41ed31, 0x41ed9a, 79, bytes([2]), (2, m.table)),
            (0x41ede0, 0x41ee40, 87, pack("<H", 2), (2, m.table)),
        ]:
            rows = bytes(range(2*size))
            params, = m.packet(header+rows, [(start, end, len(expected))])
            self.assertEqual(params, expected)
            self.assertEqual(m.cpu.mem_read(m.table, len(rows)), rows)

    def test_service_and_result(self):
        """核对两个独立的通知表项、读游标、字段顺序、各结果词条和邮件数符号。"""
        from reference_dungeon_exe import DungeonMachine, UC_X86_REG_ESP
        m = DungeonMachine()
        self.assertEqual(m.read_i(0x438438+197*4), 0x437738)
        self.assertEqual(m.read_i(0x438438+181*4), 0x436e80)
        for enabled in (1, 0):
            m.packet(bytes([enabled]), [(0x437738, 0x437752, 0)])
            self.assertEqual(m.read_i(0x115feb0) & 0xff, enabled)
        for kind in range(6):
            count = 4 if kind else -1
            result, = m.packet(pack("<BIh", kind, 3171, count), [(0x436e80, 0x436eb7, 2)])
            self.assertEqual((result[0]&255, result[1]), (kind, 3171))
            m.run(0x436ed9, 0x436ee1)
            self.assertEqual(m.read_i(m.cpu.reg_read(UC_X86_REG_ESP)), count)
            m.write_i(m.bp+8, kind)
            m.run(0x962d01, 0x962d8a)
            self.assertEqual(m.read_i(m.cpu.reg_read(UC_X86_REG_ESP)), 60086+kind)

    def test_record_counters(self):
        """执行原初始化及信誉度计算，包含全零与高位为一的无符号输入。"""
        from reference_dungeon_exe import DungeonMachine, UC_X86_REG_ECX, UC_X86_REG_ESP
        from unicorn.x86_const import UC_X86_REG_FPCW
        m = DungeonMachine()
        self.assertEqual(m.read_i(0xeae0ac+4), 0x961220)
        m.cpu.mem_write(m.owner+420, bytes([255])*28)
        m.cpu.reg_write(UC_X86_REG_ECX, m.owner)
        m.run(0x95f9f0, 0x95fb20)
        self.assertEqual(m.cpu.mem_read(m.owner+420, 28), bytes(28))
        self.assertEqual(m.cpu.mem_read(0xd0b168, 6), "%d\0".encode("utf-16le"))
        for registered, cancelled, expected in [(0, 0, 0), (1, 0, 0), (2, 1, 50), (3, 1, 33),
                                                 (1, 3, 300), (0xffffffff, 0x80000000, 50)]:
            m.write_i(m.owner+420, registered)
            m.write_i(m.owner+424, cancelled)
            m.cpu.reg_write(UC_X86_REG_FPCW, 0x37f)
            m.run(0x9617b5, 0x9617f4)
            self.assertEqual(m.read_i(m.cpu.reg_read(UC_X86_REG_ESP)+4), expected)

    def test_item_rejection(self):
        """966A82 单独拒绝目录已收录的 4332。其他编号仍需与目录尾迭代器比较。"""
        from reference_dungeon_exe import DungeonMachine, UC_X86_REG_EAX
        m = DungeonMachine()
        for item, branch in ((4332, 0x966ad2), (3171, 0x966a8b)):
            m.write_i(m.obj+8, item)
            m.cpu.reg_write(UC_X86_REG_EAX, m.obj)
            m.run(0x966a82, branch)
        for iterator, branch in ((0, 0x966ab5), (m.owner, 0x966ae0)):
            m.write_i(m.obj, iterator)
            m.cpu.reg_write(UC_X86_REG_EAX, m.obj)
            m.run(0x966ab1, branch)


class Auctions(unittest.TestCase):
    """借用邮件夹具中的 27106 封装装备、3171 材料和独立账号库。"""
    for method in ("setUp", "tearDown", "start", "stop", "seed", "peer", "prepare"):
        locals()[method] = getattr(test_mail.Mailbox, method)
    select = test_town_presence.TownPresence.select

    def market(self, *, coupon=False, timed=False, stock=20, avatars=None):
        """卖方与首位买家在原频道，第二位买家在另一频道。"""
        seller = self.prepare()
        self.assertEqual(seller.create("丙方")[0], b"\1")
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("UPDATE character_progress SET gold=500000")
            db.execute("UPDATE character_items SET additional=?,expires_at=? WHERE slot=73",
                       (stock, 4102444800 if timed else 0))
            if avatars:
                db.executemany("INSERT INTO character_items(character_id,space,slot,item_id,additional,"
                               "durability,avatar_sockets,expires_at) VALUES(1,1,?,39000,1,1,?,?)",
                               [(4, avatars, 0), (5, avatars, 4102444800)])
                db.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional) "
                           "VALUES(1,0,105,4332,1)")
        first, second = self.peer(), self.peer()
        second.change_channel(10)
        for other in (first, second):
            other.roster()
        for i, p in enumerate((seller, first, second)):
            self.select(p, i)
            self.assertTrue(p.auction_service)
            if i == 0 and coupon:
                self.assertEqual(request(seller, 65533, pack("<I", 193)), b"\1")
                kind, code, data = seller.receive()
                self.assertEqual((kind, code, data[:3]), (0, 66, pack("<HB", 2, 29)))
                self.assertEqual(unpack_from("<I", data, 3)[0], 30*86400)
        return seller, first, second

    def notice(self, peer, kind, item=3171, count=1):
        """核对事务提交后的通知 181，不能同时接收普通的 99。"""
        if peer.auction_results:
            self.assertEqual(peer.auction_results.pop(0), (kind, item, count))
        else:
            self.assertEqual(peer.receive_frame(), (0, 181, pack("<BIh", kind, item, count)))

    def test_bid_and_claim(self):
        """错价、不同检索、跨频道出价替代、一口价、提取和按件均价。"""
        seller, first, second = self.market()
        for data, code in [(register(count=21), 144), (register(item=3172), 146),
                           (register(bid=901), 150), (register(bid=NONE, buyout=NONE), 150),
                           (register(buyout=300000000), 150), (register()+b"x", 151)]:
            self.assertEqual(request(seller, 193, data), bytes([0, code]))
        self.assertEqual(request(first, 197, ALL), b"\1"+bytes(6))
        self.assertEqual(request(seller, 193, register(), 2), b"\1")
        mine = request(seller, 198)
        self.assertEqual((mine[:2], len(mine), mine[18:31]), (b"\1\1", 2+79, bytes(13)))
        key, bid, buyout = unpack_from("<QII", mine, 2)
        self.assertEqual((bid, buyout), (100, 900))
        row = request(first, 197, ALL)
        self.assertEqual((row[:7], len(row)), (pack("<BIH", 1, 1, 1), 7+91))
        self.assertEqual(unpack_from("<QIII", row, 7), (key, 100, 900, NONE))
        self.assertEqual(row[27:48].split(b"\0")[0].decode("gbk"), "装扮甲")
        self.assertEqual(unpack_from("<BBIBI", row, 48), (72, 0, 3171, 0, 4))
        self.assertEqual(request(second, 196, pack("<IBBBHI", 0, 0, 31, 1, 0, 3171)), row)
        self.assertEqual(request(second, 196, pack("<IBBBHI", 0, 0, 31, 1, 0, 3172)), b"\1"+bytes(6))
        self.assertEqual(request(second, 197, pack("<IH5B", 0, 121, 1, 0, 31, 1, 1)), row)
        for category, rarity, low, high in [(0, 6, 0, 0), (123, 2, 0, 0), (123, 1, 2, 3)]:
            self.assertEqual(request(second, 197, pack("<IH5B", 0, category, rarity, 0, 31, low, high)),
                             b"\1"+bytes(6))
        self.assertEqual(request(second, 197, pack("<I", 1)+ALL[4:]), pack("<BIH", 1, 1, 0))
        self.assertEqual(request(first, 194, pack("<Q", key)), bytes([0, 151]))
        self.assertEqual(request(seller, 195, pack("<IQ", 100, key)), bytes([0, 153]))
        self.assertEqual(request(first, 195, pack("<IQ", 100, key), 1), b"\1")
        self.assertEqual(request(seller, 198)[18:31].split(b"\0")[0].decode("gbk"), "乙方")
        bids = request(first, 199)
        self.assertEqual((bids[:3], len(bids), unpack_from("<II", bids, 32)),
                         (b"\1\1\0", 3+87, (100, 0)))
        self.assertEqual(request(second, 195, pack("<IQ", 103, key)), bytes([0, 155]))
        self.assertEqual(request(second, 195, pack("<IQ", 900, key), 1), b"\1")
        self.notice(first, 0)
        self.notice(second, 2)
        self.notice(seller, 1)
        self.assertEqual(request(first, 199), b"\1\0\0")
        self.assertEqual(request(first, 195, pack("<IQ", 900, key)), bytes([0, 154]))
        self.assertEqual(request(seller, 194, pack("<Q", key)), bytes([0, 151]))
        self.assertEqual(request(second, 192, pack("<IB", 3171, 0)), pack("<BI", 1, 225))
        with closing(mysql_database.Session(self.db)) as db:
            mail = db.execute("SELECT character_id,id,item_id,gold FROM character_mail ORDER BY character_id").fetchall()
            self.assertEqual([(owner, item, gold) for owner, _, item, gold in mail],
                             [(1, 0, 10855), (2, 0, 100), (3, 3171, 0)])
            for peer, (_, mid, _, _) in zip((seller, first, second), mail):
                key_bytes = pack("<I", mid)
                self.assertEqual(request(peer, 98, key_bytes, 1), b"\1"+key_bytes)
                self.assertEqual(request(peer, 98, key_bytes), bytes([0, 17]))
            self.assertEqual(db.execute("SELECT gold FROM character_progress ORDER BY character_id").fetchall(),
                             [(500855,), (500000,), (499100,)])
            self.assertEqual(db.execute("SELECT character_id,additional FROM character_items "
                                        "WHERE item_id=3171 ORDER BY character_id").fetchall(), [(1, 16), (3, 4)])
        self.assertEqual(request(seller, 193, register(bid=NONE), 2), b"\1")
        self.assertEqual(unpack_from("<III", request(second, 197, ALL), 15), (NONE, 900, 225))

    def test_coupon_cancellation_and_expiry(self):
        """优惠券只影响登记时费率，验证取消、期限、重启后结清和装备实例。"""
        seller, first, second = self.market(coupon=True)
        self.assertEqual(request(seller, 193, register(buyout=NONE), 2), b"\1")
        key, = unpack_from("<Q", request(seller, 198), 2)
        self.assertEqual(request(first, 195, pack("<IQ", 100, key), 1), b"\1")
        self.assertEqual(request(seller, 194, pack("<Q", key)), b"\1")
        self.notice(seller, 5)
        self.notice(first, 4)
        self.assertEqual(request(seller, 193, register(9, 27106, 1, 100, NONE), 2), b"\1")
        # 这三类拍卖行的首部长度不同，物品结构均显式传入封装位和编号。
        mine = request(seller, 198)
        key, = unpack_from("<Q", mine, 2)
        self.assertEqual(unpack_from("<BI", mine, 2 + 0x1e), (1, 27106))
        found = request(second, 196, pack("<IBBBHI", 0, 0, 31, 1, 0, 27106))
        self.assertEqual(unpack_from("<BI", found, 7 + 0x2a), (1, 27106))
        self.assertEqual(request(second, 195, pack("<IQ", 500, key), 1), b"\1")
        bidding = request(second, 199)
        self.assertEqual(unpack_from("<BI", bidding, 3 + 0x26), (1, 27106))
        self.assertEqual(request(seller, 193, register(), 2), b"\1")
        self.stop()
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT settlement,fee_percent FROM auction_escrow ORDER BY id").fetchall(),
                             [(3, 3), (0, 3), (0, 3)])
            db.execute("UPDATE auction_escrow SET deadline=UNIX_TIMESTAMP()-1 WHERE closed=0")
            self.start()
            buyer = self.peer()
            buyer.roster()
            self.select(buyer, 2)
            self.assertEqual(buyer.mail_count, 1)
            self.assertEqual(db.execute("SELECT settlement FROM auction_escrow ORDER BY id").fetchall(),
                             [(3,), (1,), (2,)])
            self.assertEqual(db.execute("SELECT character_id,item_id,gold FROM character_mail ORDER BY id").fetchall(),
                             [(1, 3171, 0), (2, 0, 100), (3, 27106, 0), (1, 0, 10485), (1, 3171, 10000)])
            mid = db.execute("SELECT id FROM character_mail WHERE character_id=3").fetchone()[0]
            self.assertEqual(request(buyer, 98, pack("<I", mid), 1), b"\1"+pack("<I", mid))
            self.assertEqual(db.execute("SELECT item_id,additional,durability,sealed,enhance_type FROM character_items "
                                        "WHERE character_id=3").fetchall(), [(27106, 711, 31, 1, 128)])

    def test_limits_and_timed_items(self):
        """上限拒绝不扣押金。拍卖、提取保留原件期限，先过期时退款但不补发物品。"""
        seller, first, second = self.market(timed=True)
        for _ in range(10):
            self.assertEqual(request(seller, 193, register(count=1), 2), b"\1")
        self.assertEqual(request(seller, 193, register(count=1)), bytes([0, 149]))
        self.assertEqual(request(seller, 198)[:2], b"\1\x0a")
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT gold FROM character_progress WHERE character_id=1").fetchone(),
                             (400000,))
            self.assertEqual(db.execute("SELECT DISTINCT expires_at,fee_percent FROM auction_escrow").fetchall(),
                             [(4102444800, 5)])
            self.assertEqual(request(first, 195, pack("<IQ", 900, 1), 1), b"\1")
            self.notice(first, 2)
            self.notice(seller, 1)
            mid, = db.execute("SELECT id FROM character_mail WHERE character_id=2").fetchone()
            self.assertEqual(request(first, 98, pack("<I", mid), 1), b"\1"+pack("<I", mid))
            self.assertEqual(db.execute("SELECT item_id,additional,expires_at FROM character_items "
                                        "WHERE character_id=2").fetchall(), [(3171, 1, 4102444800)])
            self.assertEqual(request(second, 195, pack("<IQ", 100, 2), 1), b"\1")
            db.execute("UPDATE auction_escrow SET expires_at=UNIX_TIMESTAMP()-1 WHERE id=2")
            self.notice(second, 4)
            self.notice(seller, 3, count=2)
            self.assertEqual(db.execute("SELECT settlement FROM auction_escrow WHERE id=2").fetchone(), (4,))
            self.assertEqual(db.execute("SELECT character_id,item_id,gold FROM character_mail "
                                        "WHERE id>? ORDER BY id", (mid+1,)).fetchall(), [(1, 0, 10000), (3, 0, 100)])
            self.assertEqual(request(seller, 193, register(count=1, bid=900), 2), b"\1")
            row = request(first, 197, ALL)
            self.assertEqual(unpack_from("<II", row, len(row)-91+8), (NONE, 900))

    def test_coupon_limit(self):
        """上架数量上限按角色与当前权益分别核对。"""
        seller, _, _ = self.market(coupon=True, stock=31)
        for _ in range(30):
            self.assertEqual(request(seller, 193, register(count=1), 2), b"\1")
        self.assertEqual(request(seller, 193, register(count=1)), bytes([0, 149]))
        self.assertEqual(request(seller, 198)[:2], b"\1\x1e")

    def test_coupon_cash_and_expiry(self):
        """36 的 [cash] 为 700。个人商店权益 8 单独有效时不能代替拍卖行优惠券 29。"""
        seller = self.prepare()
        with closing(mysql_database.Session(self.db)) as db:
            with db:
                db.execute("UPDATE character_progress SET gold=50000 WHERE character_id=1")
                db.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional) "
                           "VALUES(1,0,41,36,2)")
                db.execute("INSERT INTO account_premiums SELECT account_id,8,UNIX_TIMESTAMP()+86400 "
                           "FROM characters WHERE character_id=1")
            self.select(seller, 0)
            body = register(41, 36, 1)
            self.assertEqual(request(seller, 193, body), bytes([0, 149]))
            self.assertEqual(request(seller, 65533, pack("<I", 137)), b"\1")
            self.assertEqual(seller.receive(), (0, 66, pack("<HBI", 2, 29, 30*86400)))
            self.assertEqual(request(seller, 193, body, 2), b"\1")
            self.assertEqual(request(seller, 7), b"\1\0")
            db.execute("UPDATE account_premiums SET expires_at=UNIX_TIMESTAMP()+3")
            self.select(seller, 0)
            for service in (8, 29):
                self.assertEqual(seller.receive(), (0, 66, pack("<HBI", 2, service, 0)))
            self.assertEqual(request(seller, 193, body), bytes([0, 149]))
            self.assertEqual(db.execute("SELECT item,fee_percent FROM auction_escrow").fetchall(), [(36, 3)])
            self.assertEqual(db.execute("SELECT gold FROM character_progress WHERE character_id=1").fetchone(),
                             (40000,))

    def test_avatar_and_pending_deletion(self):
        """限时装扮与 4332 不可上架。永久装扮保留徽章孔，成交前双方不可删角。"""
        sockets = pack("<HIHI", 1, 0, 1, 0)+bytes(18)
        seller, first, second = self.market(avatars=sockets)
        for body in (register(105, 4332, 1), register(5, 39000, 1, space=1)):
            self.assertEqual(request(seller, 193, body), bytes([0, 149]))
        self.assertEqual(request(seller, 193, register(4, 39000, 1, space=1), 2), b"\1")
        row = request(first, 197, ALL)
        self.assertEqual(row[-30:], sockets)
        self.assertEqual(unpack_from("<BIBIH", row, 49), (0, 39000, 0, 0, 1))
        key, = unpack_from("<Q", row, 7)
        self.assertEqual(request(first, 195, pack("<IQ", 200, key), 1), b"\1")
        for index, (peer, name) in enumerate(((seller, "装扮甲"), (first, "乙方"))):
            self.assertEqual(request(peer, 7), b"\1\0")
            peer.roster()
            self.assertEqual(request(peer, 6, bytes([index])+test_mail.wire(name)), b"\0\2")
        self.assertEqual(request(second, 195, pack("<IQ", 900, key), 1), b"\1")
        self.notice(second, 2, 39000)
        with closing(mysql_database.Session(self.db)) as db:
            mid, = db.execute("SELECT id FROM character_mail WHERE character_id=3").fetchone()
            self.assertEqual(request(second, 98, pack("<I", mid), 1), b"\1"+pack("<I", mid))
            self.assertEqual(db.execute("SELECT item_id,additional,durability,avatar_sockets FROM character_items "
                                        "WHERE character_id=3").fetchall(), [(39000, 0, 1, sockets)])

    def test_concurrent_buyout(self):
        """不同频道同时购买同一件商品。只扣一笔，不得双重发货。"""
        seller, first, second = self.market()
        self.assertEqual(request(seller, 193, register(bid=NONE), 2), b"\1")
        key, = unpack_from("<Q", request(seller, 198), 2)
        self.assertEqual(request(second, 195, pack("<IQ", 899, key)), bytes([0, 155]))
        def buy(peer):
            """成功先收到金币增量，失败只有错误应答。"""
            peer.send(195, pack("<IQ", 900, key))
            frame = peer.receive()
            if frame[:2] == (0, 14):
                frame = peer.receive()
                self.assertEqual(frame, (1, 195, b"\1"))
            return frame
        with ThreadPoolExecutor(2) as pool:
            outcome = list(pool.map(buy, (first, second)))
        self.assertCountEqual(outcome, [(1, 195, b"\1"), (1, 195, bytes([0, 154]))])
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute("SELECT COUNT(*) FROM character_mail").fetchone(), (2,))
            self.assertEqual(db.execute("SELECT SUM(gold) FROM character_progress").fetchone()[0], 1500000-10000-900)


if __name__ == "__main__":
    unittest.main()
