"""用两条独占频道连接核对角色交易协议、双方状态和数据库最终交付。"""
from contextlib import closing
import struct
import time
import unittest

import mysql_database
import test_npc
import test_party
from reference_skill_exe import OriginalSkills
import test_town_presence
from test_town_presence import position


def quote(space, slot, item, quantity, target, to_slot=0):
    """48D120 发出两端各七字节、数量及库存校验。"""
    return struct.pack("<BHIIBHII", space, slot, item, quantity, target, to_slot, 0, 0)


class OriginalExchange(unittest.TestCase):
    """执行本机原 PE 的窗口命中、金额显示和确认分支，隔离系统鼠标、格式化库和网络。"""

    def test_grid(self):
        """97F4A0 对两侧各 24 格做半开区间判定，原点拖动后间隙仍不可命中。"""
        native = OriginalSkills()
        window = native.allocate(0x300)
        panel = native.allocate(32)
        pointer = native.allocate(8)
        native.write_i(window + 4, panel)
        for i, address in enumerate([0xbcf120, 0xbcf130]):
            native.cpu.mem_write(address, b"\xa1" + struct.pack("<I", pointer + 4*i) + b"\xc3")
        for x, y in [(70, 125), (4, 34)]:
            native.write_i(panel + 20, x)
            native.write_i(panel + 24, y)
            for side, top in enumerate((191, 48)):
                for index in range(24):
                    cx = x + 1 + 30 * (index % 8)
                    cy = y + top + 30 * (index // 8)
                    for dx, dy in [(0, 0), (27, 27), (-1, 0), (0, -1), (28, 0), (0, 28)]:
                        native.write_i(pointer, cx + dx)
                        native.write_i(pointer + 4, cy + dy)
                        expected = side * 24 + index if 0 <= dx < 28 and 0 <= dy < 28 else -1
                        self.assertEqual(native.call(0x97f4a0, [], window), expected)

    def test_gold(self):
        """97F560 的两份金额缓存相互独立。只替代 CRT 写十进制数字和计算长度。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP
        native = OriginalSkills()
        window = native.allocate(0x300)

        def formatting(cpu, address, size, unused):
            """格式化入口不给出逗号位置，保留 EXE 的逐字回填与缓存命中。"""
            stack = cpu.reg_read(UC_X86_REG_ESP)
            buf = native.read_i(stack + 4)
            if address == 0x401cd0:
                text = str(native.read_i(stack + 16))
                cpu.mem_write(buf, (text + "\0").encode("utf-16le"))
                count = len(text)
            else:
                count = 0
                while cpu.mem_read(buf + 2 * count, 2) != bytes(2):
                    count += 1
                    self.assertLess(count, 32)
            cpu.reg_write(UC_X86_REG_EAX, count)

        for address in [0x401cd0, 0xc5abcd]:
            native.cpu.mem_write(address, b"\xc3")
            native.cpu.hook_add(UC_HOOK_CODE, formatting, begin=address, end=address)
        for side in (0, 1):
            native.write_i(window + 0x180 + 4 * side, -1)
        for n in (0, 1, 999, 1000, 123456, 1234567, 2147483647, 2147483647, 0):
            for side in (0, 1):
                value = n if side == 0 else 2147483647 - n
                buf = native.call(0x97f560, [side, value], window)
                self.assertEqual(buf, window + 0x100 + side * 64)
                shown = native.cpu.mem_read(buf, 64).decode("utf-16le").split("\0")[0]
                self.assertEqual(shown, f"{value:,}")

    def test_controls(self):
        """执行 97F7D0，逐毫秒核对两个按钮的可点击边界和各交易格传入窗口 42 的真实物品。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        native = OriginalSkills()
        window, session = native.allocate(0x300), native.allocate(0x80)
        panel, manager = native.allocate(32), native.allocate(0x19a4)
        native.write_i(window + 4, panel)
        native.write_i(window + 8, manager)
        native.write_i(panel + 0x14, 70)
        native.write_i(panel + 0x18, 125)
        native.write_i(0x108c708, session)
        native.write_i(session + 4, 11)
        close, gold, lock = [native.allocate(32) for _ in range(3)]
        for index, control in enumerate((close, gold, lock)):
            native.write_i(window + 0xb8 + index * 4, control)
            native.write_i(control + 12, index + 1)
        native.write_i(0x107f0a0, 0)
        native.write_i(0x104a048, 0)
        # 仅替代公共 CNWindow 更新、气泡时钟、计时器取值和操作系统指针。
        for address in (0x98f750, 0x539980):
            native.cpu.mem_write(address, b"\xc3")
        native.cpu.mem_write(0xbc3b60, bytes.fromhex("8b01 c3"))
        native.cpu.mem_write(0xbc3b90, bytes.fromhex("8b4104 c3"))
        for active, locked, elapsed in [(0, 0, 0), (1, 0, 1000), (1, 0, 1001), (1, 0, 2000),
                                        (1, 0, 2001), (1, 1, 2001), (0, 1, 0)]:
            native.write_i(session + 8, locked)
            for offset in (0x18, 0x48):
                native.write_i(session + offset, active)
                native.write_i(session + offset + 4, elapsed)
            native.call(0x97f7d0, [], window)
            for button, limit in [(gold, 2000), (lock, 1000)]:
                self.assertEqual(native.cpu.mem_read(button + 17, 1)[0],
                                 int(not locked and (not active or elapsed > limit)))
        native.write_i(session + 8, 0)
        native.write_i(panel + 12, 4)
        native.cpu.mem_write(panel + 17, b"\1")
        native.write_i(0x107f0a8, 4)
        pointer = native.allocate(8)
        for i, address in enumerate((0xbcf120, 0xbcf130)):
            native.cpu.mem_write(address, b"\xa1" + struct.pack("<I", pointer + 4*i) + b"\xc3")
        records = []
        tooltip = native.allocate(4)
        table = native.allocate(0x4c)
        native.write_i(tooltip, table)
        callback = native.code + 0xf00
        native.write_i(table + 0x48, callback)
        native.cpu.mem_write(0x951100, b"\xb8" + struct.pack("<I", tooltip) + b"\xc2\x0c\x00")
        native.cpu.mem_write(callback, b"\xc2\x10\x00")

        def capture(cpu, address, size, unused):
            """读取窗口工厂参数及虚表第 48h 项获得的实际定位矩形。"""
            stack = cpu.reg_read(UC_X86_REG_ESP)
            fmt = "<III" if address == 0x951100 else "<IIII"
            records.append(struct.unpack(fmt, cpu.mem_read(stack + 4, struct.calcsize(fmt))))

        for address in (0x951100, callback):
            native.cpu.hook_add(UC_HOOK_CODE, capture, begin=address, end=address)
        for side, top in enumerate((191, 48)):
            bag, slots = native.allocate(36), native.allocate(27 * 4)
            native.write_i(session + 16 + side * 4, bag)
            native.protect(bag + 16, 27)
            native.write_i(bag + 32, slots)
            for index in range(24):
                obj = native.allocate(4)
                native.write_i(slots + (3 + index) * 4, obj)
                x, y = 71 + index % 8 * 30, 125 + top + index // 8 * 30
                native.write_i(pointer, x + 8)
                native.write_i(pointer + 4, y + 8)
                records.clear()
                native.call(0x97f7d0, [], window)
                self.assertEqual(records, [(42, obj, 4), (x, y, 28, 28)])

    def channel(self):
        """建立隔离的原版组包调用环境，记录发送函数接收到的真实字段宽度。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        native = OriginalSkills()
        session = native.allocate(256)
        packets = []

        def capture(cpu, address, size, unused):
            """隔离外部发包器并记录入参，最后一次组包后停止，避免触发外部窗口。"""
            stack = cpu.reg_read(UC_X86_REG_ESP)
            if address == 0xb3ca20:
                packets.append([native.read_i(stack + 4)])
            elif address == 0xb3cb00:
                ptr, length = struct.unpack("<II", cpu.mem_read(stack + 4, 8))
                packets[-1].append(bytes(cpu.mem_read(ptr, length)))
            else:
                cpu.emu_stop()

        for address, pop in [(0xb3ca20, 4), (0xb3cb00, 8), (0xb3db10, 0)]:
            native.cpu.mem_write(address, b"\xc2" + struct.pack("<H", pop))
            native.cpu.hook_add(UC_HOOK_CODE, capture, begin=address, end=address)
        return native, session, packets

    def test_state_packet(self):
        """48CD50、9A27C0、9A2810 直接触发原发包入口，检验命令号和单字节状态。"""
        native, session, packets = self.channel()
        native.write_i(session + 4, 0xffff)
        native.call(0x48cd50, [], session)
        self.assertEqual(packets, [])
        native.write_i(session + 4, 2)
        for address in (0x48cd50, 0x9a27c0, 0x9a2810):
            native.call(address, [], session)
        self.assertEqual(packets, [[26, bytes([s])] for s in (2, 3, 4)])

    def test_weight_and_invitation(self):
        """48CD90 与 48CE60 使用克数差值。对方也给出物品时完成交换可腾出重量。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        native, session, packets = self.channel()
        native.write_i(session + 4, 0xffff)
        native.cpu.mem_write(0xa6c8a0, b"\xb8" + struct.pack("<I", 40000) + b"\xc3")
        for carried in (29000, 40000, 50000):
            native.protect(0x11630c8, carried)
            native.call(0x48cd90, [73], session)
            self.assertEqual(packets[-1], [10, b"I\0", b"\1", struct.pack("<i", 40000 - carried)])
        peer = native.allocate(0x270)
        own, other = native.allocate(32), native.allocate(32)
        native.write_i(session + 4, 73)
        native.write_i(session + 16, own)
        native.write_i(session + 20, other)
        native.cpu.mem_write(0x56e250, b"\xb8" + struct.pack("<I", peer) + b"\xc2\x04\x00")
        alerts = []

        def alert(cpu, address, size, unused):
            """识别原版选取的警告词条，停止在系统对话框构造之前。"""
            alerts.append(native.read_i(cpu.reg_read(UC_X86_REG_ESP) + 4))
            cpu.emu_stop()

        native.cpu.hook_add(UC_HOOK_CODE, alert, begin=0xb2eb90, end=0xb2eb90)
        for available, give, get, allowed in [(1200, 1201, 0, False), (1200, 1201, 1, True),
                                               (-50, 0, 0, True), (-50, 100, 149, False)]:
            native.write_i(peer + 0x26c, available)
            native.protect(own + 8, give)
            native.protect(other + 8, get)
            packets.clear()
            alerts.clear()
            native.call(0x48ce60, [1], session)
            self.assertEqual(packets, [[26, b"\1"]] if allowed else [])
            self.assertEqual(alerts, [] if allowed else [419])
        native.write_i(session + 8, 1)
        native.call(0x48ce60, [1], session)
        self.assertFalse(packets)
        native.call(0x48ce60, [0], session)
        self.assertEqual(packets, [[26, b"\0"]])

    def test_move_packet(self):
        """原 48D120 与 48D3B0 的格映射、满栏和已锁定判定。仅提供临时背包、物品虚方法及假校验值。"""
        native, session, packets = self.channel()
        bag = native.allocate(2048)
        trade = native.allocate(1024)
        spaces = native.allocate(32)
        table = native.allocate(100)
        native.write_i(0x108c6f4, bag)
        native.write_i(session + 4, 7)
        native.write_i(session + 16, trade)
        native.write_i(spaces, bag)
        native.write_i(spaces + 16, trade)
        native.protect(bag + 16, 232)
        native.protect(trade + 16, 27)
        native.cpu.mem_write(0x449930, bytes.fromhex("8b442404 8b0485") + struct.pack("<I", spaces) + b"\xc3")
        native.cpu.mem_write(0x404320, bytes.fromhex("8b442404 8b448140 c20400"))
        native.cpu.mem_write(0x40fee0, bytes.fromhex("31c0 c3"))
        native.cpu.mem_write(0x936050, bytes.fromhex("31c0 c3"))
        for offset, code in [(0x18, "8bc1 c3"), (0x34, "8b410c c3"), (0x44, "31c0 c20400")]:
            address = native.code + 0xe00 + offset
            native.write_i(table + offset, address)
            native.cpu.mem_write(address, bytes.fromhex(code))

        def item(inventory, slot, key, amount):
            """提供两个容器的独立格、物品编号及剩余数量。"""
            obj = native.allocate(16)
            native.write_i(obj, table)
            native.write_i(obj + 8, key)
            native.write_i(obj + 12, amount)
            native.write_i(inventory + 64 + 4 * slot, obj)

        item(bag, 73, 3171, 8)
        item(bag, 0, 0, 30000)
        native.call(0x48d120, [0, 73, 9], session)
        self.assertEqual(packets, [])
        native.call(0x48d120, [0, 73, 5], session)
        self.assertEqual(packets[-1][0], 19)
        self.assertEqual(b"".join(packets[-1][1:]), quote(0, 73, 3171, 5, 4))
        item(trade, 3, 3171, 5)
        native.call(0x48d3b0, [3, 2, 0, 73], session)
        self.assertEqual(packets[-1][0], 19)
        self.assertEqual(b"".join(packets[-1][1:]), struct.pack("<BHIIBHII", 4, 3, 3171, 2, 0, 73, 3171, 0))
        for slot in range(4, 27):
            item(trade, slot, 27106, 1)
        native.call(0x48d120, [0, 73, 5], session)
        self.assertEqual(len(packets), 2)
        native.call(0x48d120, [0, 0, 12345], session)
        self.assertEqual(b"".join(packets[-1][1:]), quote(0, 0, 0, 12345, 4))
        native.write_i(session + 8, 1)
        native.call(0x48d120, [0, 0, 50], session)
        native.call(0x48d3b0, [3, 2, 0, 73], session)
        self.assertEqual(len(packets), 3)


class PlayerExchange(unittest.TestCase):
    """所有写入只发生在测试夹具临时创建的数据库和进程。"""
    setUp, tearDown = test_npc.NpcSession.setUp, test_npc.NpcSession.tearDown
    start, stop = test_npc.NpcSession.start, test_npc.NpcSession.stop
    peer, seed = test_npc.NpcSession.peer, test_npc.NpcSession.seed
    select, cross = test_town_presence.TownPresence.select, test_town_presence.TownPresence.cross
    player, clients = test_party.PartyTests.player, test_party.PartyTests.clients

    def street(self, full=False, expires=0, sockets=None):
        """两角色在同一公开街道相互可见，携带封装短剑、材料和金币。"""
        self.path = self.root / "characters.json"
        items = [(0, 9, 27106, 711, 31, b"", 0), (0, 73, 3171, 20, 0, b"", expires)]
        if sockets is not None:
            items.append((1, 5, 39000, 1, 1, sockets, expires))
        self.a = self.seed(items)
        self.assertEqual(self.a.create("交易乙")[0], b"\1")
        with closing(mysql_database.Session(self.path)) as db, db:
            db.execute("UPDATE characters SET created_at=1500000000")
            db.execute("UPDATE character_items SET sealed=1,enhance_type=128 WHERE slot=9")
            db.execute("UPDATE character_progress SET gold=10000")
            db.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional) "
                       "VALUES(2,0,73,3171,2)")
            if full:
                db.executemany("INSERT INTO character_items(character_id,space,slot,item_id,additional) "
                               "VALUES(2,0,?,27106,711)", [(i,) for i in range(9, 41)])
        self.b = self.peer()
        self.b.roster()
        self.select(self.a, 0)
        self.select(self.b, 1)
        gate = position(474, 326, 2)
        first = self.cross(self.a, gate, 0, 785, 158)
        self.cross(self.b, gate, 0, 785, 158, [(self.a, first)])

    def command(self, peer, opcode, body, answer=b"\1"):
        """确认主动请求的应答，不略过任何异步状态变化。"""
        peer.send(opcode, body)
        self.assertEqual(peer.receive(), (1, opcode, answer))

    def invite(self, accept=True):
        """同号 10/11 的交易子类型为 1，正确传输双方剩余负重、创角时间。"""
        a, b = self.a, self.b
        self.command(a, 10, struct.pack("<HBI", b.actor, 1, 8000))
        self.assertEqual(b.receive(), (0, 7, struct.pack("<HBII", a.actor, 1, 8000, 1500000000)))
        response = struct.pack("<HBI", a.actor, 1, 9500)
        if not accept:
            self.command(b, 11, response + b"\x83", b"\0\0\1")
            self.assertEqual(a.receive(), (1, 11, b"\0\x83\1"))
            return
        self.command(b, 11, response, struct.pack("<BHBB", 1, a.actor, 1, 0))
        self.assertEqual(a.receive(), (0, 8, struct.pack("<HBIBI", b.actor, 1, 9500, 0, 1500000000)))

    def move(self, sender, space, slot, item, count, target, dest, visible):
        """交易回执与对方报价分别核对。物品封装字段仅在最终 13 中同步。"""
        receiver = self.a if sender is self.b else self.b
        reply = struct.pack("<BBHIBH", 1, space, slot, count, target, dest)
        self.command(sender, 19, quote(space, slot, item, count, target),
                     reply + (bytes(4) if target == 4 else b""))
        kind, op, update = receiver.receive()
        self.assertEqual((kind, op, len(update)), (0, 15, 24))
        self.assertEqual(struct.unpack_from("<HII", update), visible)

    def state(self, sender, state, *states):
        """锁定与放弃会同步两端，最终确认的第一次发送不改变另一端按钮。"""
        self.command(sender, 26, bytes([state]))
        for peer in (self.a, self.b):
            for member, value in zip((self.a, self.b), states):
                self.assertEqual(peer.receive(), (0, 17, struct.pack("<HB", member.actor, value)))

    def verify_db(self, completed=False):
        """逐格核对物品归属、封装、耐久与总额，检测重复交付及部分扣款。"""
        with closing(mysql_database.Session(self.path)) as db:
            values = db.execute("SELECT gold FROM character_progress ORDER BY character_id").fetchall()
            self.assertEqual(values, [(10500,), (9500,)] if completed else [(10000,), (10000,)])
            rows = db.execute("SELECT character_id,additional FROM character_items "
                              "WHERE item_id=3171 ORDER BY character_id").fetchall()
            self.assertEqual(rows, [(1, 14), (2, 8)] if completed else [(1, 20), (2, 2)])
            weapon = db.execute("SELECT character_id,additional,durability,sealed,enhance_type "
                                "FROM character_items WHERE item_id=27106 AND sealed=1").fetchall()
            self.assertEqual(weapon, [(2 if completed else 1, 711, 31, 1, 128)])

    def test_settle(self):
        """先拒绝、再接受，改价重置锁，双方最终确认一次生效，不能重复确认。"""
        self.street()
        a, b = self.a, self.b
        self.invite(False)
        self.invite()
        self.command(a, 19, quote(0, 73, 3171, 21, 4), bytes([0, 23, 0, 4]))
        self.command(b, 19, quote(0, 0, 0, 10001, 4), bytes([0, 17, 0, 4]))
        self.move(a, 0, 73, 3171, 4, 4, 3, (3, 3171, 4))
        self.move(a, 0, 73, 3171, 5, 4, 3, (3, 3171, 9))
        self.move(a, 4, 3, 3171, 3, 0, 73, (3, 3171, 6))
        self.move(a, 0, 9, 27106, 1, 4, 4, (4, 27106, 711))
        self.move(a, 4, 4, 27106, 1, 0, 9, (4, 0xffffffff, 711))
        self.move(a, 0, 9, 27106, 1, 4, 4, (4, 27106, 711))
        self.state(a, 1, 1, 0)
        self.move(b, 0, 0, 0, 1000, 4, 0, (0, 0, 1000))
        self.move(b, 4, 0, 0, 500, 0, 0, (0, 0, 500))
        self.state(b, 1, 0, 1)
        self.state(a, 1, 1, 1)
        self.command(b, 19, quote(0, 0, 0, 20, 4), bytes([0, 17, 0, 4]))
        self.state(b, 3)
        self.state(a, 4, 0, 0)
        self.state(a, 1, 1, 0)
        self.state(b, 1, 1, 1)
        self.state(a, 3)
        self.verify_db()
        self.state(b, 3)
        for peer, pairs in [(a, [(0, 0)]), (b, [(3, 73), (4, 9)])]:
            body = struct.pack("<H", len(pairs)) + b"".join(struct.pack("<HH", *p) for p in pairs)
            self.assertEqual(peer.receive(), (0, 18, body))
            for space in (0, 1):
                k, op, data = peer.receive()
                self.assertEqual((k, op, data[0]), (0, 13, space))
        self.verify_db(True)
        self.command(a, 26, b"\3", b"\0\1")
        self.verify_db(True)

    def test_full_and_disconnect(self):
        """一方满栏时必须回滚两人的钱和物，重邀后断线清除临时栏。"""
        self.street(full=True)
        a, b = self.a, self.b
        self.invite()
        self.move(a, 0, 9, 27106, 1, 4, 3, (3, 27106, 711))
        self.move(b, 0, 0, 0, 500, 4, 0, (0, 0, 500))
        self.state(a, 1, 1, 0)
        self.state(b, 1, 1, 1)
        self.state(a, 3)
        self.command(b, 26, b"\3", b"\0\4")
        self.assertEqual(a.receive(), (1, 26, b"\0\4"))
        for p in (a, b):
            self.assertEqual(p.receive(), (0, 16, bytes(2)))
            for space in (0, 1):
                k, op, data = p.receive()
                self.assertEqual((k, op, data[0]), (0, 13, space))
        self.verify_db()
        self.invite()
        self.move(a, 0, 73, 3171, 2, 4, 3, (3, 3171, 2))
        b.close()
        self.assertEqual(a.receive(), (0, 16, bytes(2)))
        self.verify_db()

    def test_deadline_and_cancel(self):
        """正常移动物品前先撤销报价。重邀后限时材料继承原截止秒，不能并入对方同编号永久堆。"""
        expires = int(time.time()) + 86400
        sockets = struct.pack("<HIHI", 1, 0, 1, 0) + bytes(18)
        self.street(expires=expires, sockets=sockets)
        a, b = self.a, self.b
        self.invite()
        self.move(a, 0, 73, 3171, 2, 4, 3, (3, 3171, 2))
        a.send(19, quote(0, 74, 3171, 1, 0, 75))
        for peer in (a, b):
            self.assertEqual(peer.receive(), (0, 16, bytes(2)))
            for space in (0, 1):
                k, op, data = peer.receive()
                self.assertEqual((k, op, data[0]), (0, 13, space))
        k, op, data = a.receive()
        self.assertEqual((k, op, data[0]), (1, 19, 0))
        self.verify_db()
        self.invite()
        self.move(a, 0, 73, 3171, 2, 4, 3, (3, 3171, 2))
        before = int(time.time())
        self.command(a, 19, quote(1, 5, 39000, 1, 4), struct.pack("<BBHIBHI", 1, 1, 5, 1, 4, 4, 0))
        k, op, data = b.receive()
        self.assertEqual((k, op, len(data)), (0, 15, 58))
        slot, item, remaining = struct.unpack_from("<HII", data)
        self.assertEqual((slot, item), (4, 39000))
        self.assertLessEqual(expires - int(time.time()), remaining)
        self.assertLessEqual(remaining, expires - before)
        self.assertEqual(data[20:], struct.pack("<I", 30) + sockets + bytes(4))
        self.state(a, 1, 1, 0)
        self.state(b, 1, 1, 1)
        self.state(a, 3)
        self.state(b, 3)
        self.assertEqual(a.receive(), (0, 18, bytes(2)))
        self.assertEqual(b.receive(), (0, 18, struct.pack("<HHHHH", 2, 3, 74, 4, 0)))
        with closing(mysql_database.Session(self.path)) as db:
            rows = db.execute("SELECT character_id,slot,additional,expires_at FROM character_items "
                              "WHERE item_id=3171 ORDER BY character_id,slot").fetchall()
            self.assertEqual(rows, [(1, 73, 18, expires), (2, 73, 2, 0), (2, 74, 2, expires)])
            avatar = db.execute("SELECT character_id,space,slot,durability,avatar_sockets,expires_at "
                                "FROM character_items WHERE item_id=39000").fetchall()
            self.assertEqual(avatar, [(2, 1, 0, 1, sockets, expires)])

    def test_trade_windows(self):
        """新角色发起交易，接收方在 45、91 看到 6650，打开主窗时不再出现 43。"""
        self.trade_windows(new_sender=True)

    def test_trade_new_target(self):
        """老角色发起交易，收到 8 才弹出 6651，接受方直接进入主窗和普通确认。"""
        self.trade_windows(new_sender=False)

    def test_trade_blacklist(self):
        """发起人黑名单 100 点触发邀请红字，接受人 300 点触发通知 8 后的单独 43。"""
        self.trade_windows(new_sender=True, blacklist=True)

    def trade_windows(self, new_sender, blacklist=False):
        """两角色交换创角时间走相同的交割路径。检查窗口朝向、物品原图与最终实例。"""
        names = ("买卖甲", "买卖乙")
        accounts = [self.player(name, False) for name in names]
        self.path = self.root / "characters.json"
        with closing(mysql_database.Session(self.path)) as db, db:
            # 一端看到未满一周的交易对象，另一端仍走普通的最终确认。
            db.execute("UPDATE characters SET created_at=1500000000 WHERE character_id=?",
                       (2 if new_sender else 1,))
            if blacklist:
                # 公开分值为 black_point - offset_point，独立于角色年龄和通知 8 的信用字节。
                db.executemany("INSERT INTO character_blacklist_reputation(character_id,black_point,offset_point) "
                               "VALUES(?,?,?)", [(1, 123, 23), (2, 301, 1)])
            db.execute("UPDATE character_progress SET gold=10000")
            db.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional,"
                       "durability,sealed,enhance_type) VALUES(1,0,9,27106,711,31,1,128)")
            if not new_sender:
                db.execute("INSERT INTO character_items(character_id,space,slot,item_id,additional,"
                           "durability,sealed,enhance_type) VALUES(1,0,10,27106,712,30,0,128)")
            db.executemany("INSERT INTO character_items(character_id,space,slot,item_id,additional) "
                           "VALUES(?,0,73,3171,?)", [(1, 20), (2, 2)])

        def shot(name):
            """使用客户端当前界面公开检查点，不写入窗口或物品状态。"""
            return dict(type="checkpoint", name=name, screenshot=str(self.root / (name + ".png")))

        def wait(control, **conditions):
            """等待服务端通知产生的实际控件与按钮冷却，不使用固定休眠。"""
            return dict(type="wait_status", control=control, **conditions)

        def click(control):
            """对登记的现有控件模拟按下和释放。"""
            return dict(type="click", control=control)

        sync = dict(type="wait_server")
        street = test_party.gate_events()[:-6]
        start = street + test_party.town.walk("Right", 970) + [
            dict(type="wait_status", town_player=names[1]), test_party.gate_pointer(8),
            dict(type="mouse", down=True), dict(type="mouse", down=False),
            shot("exchange-menu"), click("party-trade"), sync, wait("exchange:gold")]
        if not new_sender:
            start += [wait("dialog-ok"), shot("exchange-new-character"), click("dialog-ok")]
        if blacklist:
            start += [shot("exchange-blacklist"), click("dialog-ok")]
        start += [shot("exchange-open")]
        if not new_sender:
            # 同一物品的未封装实例不可放上交易栏，应当在本地展示 422 后返回。
            start += [dict(type="pointer", x=377, y=219), dict(type="mouse", down=True),
                      dict(type="pointer", x=85, y=330), dict(type="mouse", down=False),
                      shot("exchange-unsealed"), click("dialog-ok")]
        # 在物品栏第一格抓起短剑，拖到本方交易区。材料分两次添加以触发对方的改量提示。
        away = dict(type="pointer", x=15, y=210)
        sell = start + [
            dict(type="pointer", x=347, y=219), dict(type="mouse", down=True),
            dict(type="pointer", x=85, y=330), dict(type="mouse", down=False), sync,
            wait("exchange:own:item:3"), click("inventory:page:2"),
            dict(type="pointer", x=347, y=219), dict(type="right_mouse", down=True),
            dict(type="right_mouse", down=False), shot("exchange-count"),
            dict(type="text", text="4"), click("stack-number:ok"), sync, wait("exchange:own:item:4"),
            dict(type="pointer", x=347, y=219), dict(type="right_mouse", down=True),
            dict(type="right_mouse", down=False), dict(type="text", text="2"),
            click("stack-number:ok"), sync, away,
            wait("exchange:other:money", control_text="500"), shot("exchange-offers"),
            dict(type="pointer", x=243, y=158), shot("exchange-amounts"), away,
            wait("exchange:lock", control_enabled=True), click("exchange:lock"), sync,
            wait("dialog-cancel"), shot("exchange-confirm"), click("dialog-ok"),
            shot("exchange-waiting"), sync,
            wait("trade-result:accept"), shot("exchange-gold-result"), click("trade-result:accept")]
        buy = street + [
            wait("dialog-cancel"), shot("exchange-invitation"), click("dialog-ok"), sync,
            wait("exchange:gold"), shot("exchange-buyer-open"),
            away, wait("exchange:other:item:4"), wait("exchange:item-alert:text:0"),
            shot("exchange-received"), click("exchange:gold"),
            shot("exchange-gold-input"), dict(type="text", text="500"), click("stack-number:ok"), sync,
            wait("exchange:own:money", control_text="500"),
            wait("exchange:gold", control_enabled=True), click("exchange:gold"),
            shot("exchange-gold-edit"), click("stack-number:cancel"),
            wait("exchange:lock", control_enabled=True), click("exchange:lock"), sync,
            wait("dialog-cancel"), shot("exchange-both-locked"), click("dialog-ok"),
            shot("exchange-buyer-waiting"), sync,
            wait("trade-result:accept"), shot("exchange-item-result"), click("trade-result:accept")]
        folder = "player-exchange" if new_sender else "player-exchange/new-target"
        if blacklist:
            folder = "player-exchange/blacklist"
        seller, buyer = self.clients(accounts, [sell, buy], output=folder)

        def controls(frame):
            """读取这一帧的实际绘制状态，用名称区分相同槽号的两端。"""
            return dict(zip(frame["control_names"], frame["ui"]["states"]))

        def check_dialog(frame, invitation=False, question=True):
            """按原始正文的实际折行数核对弹窗原点、正文行距和两个短按钮。"""
            states = controls(frame)
            lines = [control for name, control in states.items() if name.startswith("dialog-message-")]
            self.assertTrue(lines)
            warning = [c for key, c in states.items() if key.startswith("dialog-warning-")]
            expected_warning = blacklist and invitation
            self.assertEqual(bool(warning), expected_warning)
            height = (len(lines) + (9 if expected_warning else 5 if question else 4)) * 13
            x, y = (463, 415 - height) if invitation else (236, (480 - height) // 2)
            self.assertEqual(states["message-body-0-0"]["position"], [x - 11, y - 11])
            for i, line in enumerate(lines):
                self.assertEqual(line["position"], [x + 10, y + 18 + i * 13])
            if expected_warning:
                self.assertEqual(len(warning), 4)
                self.assertEqual(warning[-1]["position"][1] + 12 + 14, states["dialog-ok"]["position"][1])
                # 读取物理宽屏帧，首尾红字和按钮之间必须保持原来的空白。
                from test_ui_runtime import png
                from viewport import INSET
                _, _, rows = png(self.root / "exchange-invitation.png")
                start = (INSET + x + 10) * 3
                red = [j for j in range(y + 18 + len(lines) * 13, y + height - 23)
                       if any(rows[j][k:k+3] == b"\xff\x00\x00" for k in range(start, start + 144*3, 3))]
                self.assertEqual(red[0], warning[0]["position"][1])
                self.assertLess(red[-1], warning[-1]["position"][1] + 12)
                self.assertGreaterEqual(red[-1], warning[-1]["position"][1])
                for i, line in enumerate(warning):
                    self.assertEqual(line["position"], [x + 10, y + 29 + (len(lines) + i) * 13])
                full = "".join(line["text"] for line in warning).replace(" ", "")
                self.assertIn("玩家[买卖甲]是‘赖皮小人’", full)
                self.assertIn("以避免出现损失", full)
            if question:
                self.assertEqual(states["dialog-ok"]["position"], [x + 27, y + height - 23])
                self.assertEqual(states["dialog-cancel"]["position"], [x + 84, y + height - 23])
            else:
                self.assertEqual(states["dialog-ok"]["position"], [x + 56, y + height - 23])
                self.assertNotIn("dialog-cancel", states)
            return "".join(line["text"] for line in lines).replace(" ", "")

        panel = controls(seller["exchange-open"])
        self.assertEqual(panel["exchange:panel"]["position"], [68, 143])
        self.assertEqual(panel["exchange:other:name"]["text"], names[1])
        self.assertEqual(panel["exchange:own:name"]["text"], names[0])
        self.assertEqual(panel["exchange:other:slot:3"]["position"], [70, 172])
        self.assertEqual(panel["exchange:own:slot:26"]["position"], [280, 375])
        self.assertEqual(len([name for name in panel if ":slot:" in name and name.startswith("exchange:")]), 48)
        self.assertIn("exchange:item-alert:text:0", controls(buyer["exchange-received"]))
        self.assertIn("exchange:gold-alert:text:0", controls(seller["exchange-offers"]))
        amounts = controls(seller["exchange-amounts"])
        for i, side, value in [(0, "own", "0 金币"), (1, "other", "5百 金币")]:
            self.assertEqual(amounts[f"exchange:{side}:amount:text:0"]["text"], "Lv.1 " + names[i])
            self.assertEqual(amounts[f"exchange:{side}:amount:text:1"]["text"], value)
        invitation = check_dialog(buyer["exchange-invitation"], invitation=True)
        self.assertNotIn("dialog-ok", controls(buyer["exchange-buyer-open"]))
        self.assertNotIn("dialog-ok", panel)
        seller_confirm = check_dialog(seller["exchange-confirm"])
        buyer_confirm = check_dialog(buyer["exchange-both-locked"])
        if blacklist:
            detail = check_dialog(seller["exchange-blacklist"], question=False)
            self.assertIn("玩家[买卖乙]是‘无耻之徒’", detail)
            self.assertIn("以避免出现损失", detail)
        if new_sender:
            self.assertIn("未满1周", invitation)
            confirm, regular = buyer_confirm, seller_confirm
        else:
            self.assertNotIn("未满1周", invitation)
            new_warning = check_dialog(seller["exchange-new-character"], question=False)
            self.assertIn("未满1周", new_warning)
            self.assertIn("格外注意", new_warning)
            self.assertIn("此类物品无法交易", check_dialog(seller["exchange-unsealed"], question=False))
            self.assertNotIn("exchange:own:item:3", controls(seller["exchange-unsealed"]))
            with closing(mysql_database.Session(self.path)) as db:
                self.assertEqual(db.execute("SELECT character_id,slot,additional FROM character_items "
                                            "WHERE item_id=27106 AND sealed=0").fetchall(), [(1, 10, 712)])
            confirm, regular = seller_confirm, buyer_confirm
        short = f"(玩家[{names[0 if new_sender else 1]}]是新创建的未满1周的角色)"
        self.assertIn(short, confirm)
        self.assertNotIn("格外注意", confirm)
        self.assertIn("再次确认交易物品的信息", regular)
        for frame, value in [("exchange-gold-input", "0"), ("exchange-gold-edit", "500")]:
            self.assertEqual(controls(buyer[frame])["stack-number:input"]["editor"]["text"], value)
        for waiting in (seller["exchange-waiting"], buyer["exchange-buyer-waiting"]):
            self.assertIn("正在等待对方最终确认", check_dialog(waiting, question=False))
        self.assertIn("exchange:other:ready", controls(buyer["exchange-both-locked"]))
        self.assertIn("exchange:own:ready", controls(seller["exchange-confirm"]))
        self.assertIn("500", controls(seller["exchange-gold-result"])["trade-result:name:0"]["text"])
        self.assertIn(names[0], controls(buyer["exchange-item-result"])["trade-result:heading"]["text"])
        for result in [seller["exchange-gold-result"], buyer["exchange-item-result"]]:
            states = controls(result)
            self.assertEqual(states["trade-result:portrait"]["position"], [221, 153])
            self.assertTrue(any(name.startswith("trade-result:face:") for name in states))
            self.assertEqual(states["trade-result:heading"]["position"], [220, 162])
            self.assertEqual(states["trade-result:scroll"]["position"], [424, 191])
        self.verify_db(True)
        # 对方交易格来自通知 15，自己的交易格从原背包复制。两条路径应得到相同的封装框。
        from reference_trade_icon import TradeIcon
        icon = TradeIcon()
        self.assertEqual(seller["exchange-open"]["game_ui"]["data"]["inventory"]["spaces"]["0"]["9"]["sealed"], 1)
        icon.assert_sealed(self, self.root / "exchange-offers.png", (71, 316),
                           background=self.root / "exchange-open.png")
        for name in ("exchange-received", "exchange-both-locked"):
            icon.assert_sealed(self, self.root / (name + ".png"), (71, 173),
                               background=self.root / "exchange-buyer-open.png",
                               locked=name == "exchange-both-locked")
        # 9D158C 的结果行只显示武器原图，不能把 483750 的交易格边框复制过去。
        icon.assert_sealed(self, self.root / "exchange-item-result.png", (218, 192), result=True)


if __name__ == "__main__":
    unittest.main()
