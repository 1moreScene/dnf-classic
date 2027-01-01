"""在隔离 EXE、临时 MySQL 和独立频道上核对塔内手动丢弃。"""
from contextlib import closing
import struct
import unittest

from unicorn.x86_const import UC_X86_REG_ESP

import mysql_database
import test_apc_tower as tower
from reference_dungeon_exe import DungeonMachine, loading_data


def drop_body(slot, count):
    """角色坐标、主空间、槽、件数和原落地标志。"""
    return struct.pack('<hhBHIB', 250, 168, 0, slot, count, 0)


class OriginalDiscard(unittest.TestCase):
    """保留模块选择、物品虚表调用和实际写包指令。"""

    def test_module_dispatch(self):
        """仅用普通整数存储替代包装值读取，检查原版落地、销毁和拒绝分流。"""
        m = DungeonMachine()
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.write_i(0x108BDD8, m.vector)
        m.write_i(m.owner, 0xD20C14)
        m.write_i(m.table + 0x19AC, 73)
        for module, attach, sealed, count, end in [
            (1, 0, 0, 1, 0x953767),
            (3, 0, 0, 1, 0x95382E),
            (10, 0, 0, 1, 0x95382E),
            (10, 0, 0, 3, 0x953816),
            (10, 1, 0, 1, 0x953767),
            (10, 1, 0, 3, 0x95386B),
            (10, 2, 0, 1, 0x953874),
            (10, 3, 0, 1, 0x953767),
            (10, 3, 1, 1, 0x95382E),
        ]:
            m.write_i(m.vector + 0x18, module)
            m.write_i(m.owner + 0x2C, attach)
            m.write_i(m.owner + 0x30, sealed)
            m.write_i(m.owner + 0xE8, count)
            m.run(0x9537C0, end)
            sp = m.cpu.reg_read(UC_X86_REG_ESP)
            if count > 1:
                self.assertEqual(m.read_i(sp), 4 if end == 0x953816 else 0)
            if end == 0x95382E:
                self.assertEqual(struct.unpack('<III', m.cpu.mem_read(sp, 12)), (73, 1, 0))

    def test_drop_body(self):
        """原 488080 构造命令 50，外部提供角色位置和背包空间。"""
        m = DungeonMachine()
        m.parts = []
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.write_i(m.obj + 0x21C, 0)
        m.write_i(m.owner, m.owner_table)
        m.write_i(m.table, 0)
        for i, coord in enumerate((250, 168)):
            address = m.code + 0x300 + 16 * i
            m.write_i(m.owner_table + 0x98 + 4 * i, address)
            m.cpu.mem_write(address, b'\xb8' + struct.pack('<I', coord) + b'\xc3')
        for i, value in enumerate((73, 2, 0)):
            m.write_i(m.bp + 8 + 4 * i, value)
        m.run(0x48812F, 0x4881DF)
        self.assertEqual(m.parts[0][:3], struct.pack('<BH', 1, 50))
        self.assertEqual(b''.join(m.parts[1:]), drop_body(73, 2))


class TowerDiscard(unittest.TestCase):
    """复用两塔频道测试的独立库、实际选图与各自连接。"""
    setUp, tearDown = tower.TowerChannel.setUp, tower.TowerChannel.tearDown
    start, stop = tower.TowerChannel.start, tower.TowerChannel.stop
    peer, player, login = tower.TowerChannel.peer, tower.TowerChannel.player, tower.TowerChannel.login
    invite, update = tower.TowerChannel.invite, tower.TowerChannel.update
    command, notice, read = tower.TowerChannel.command, tower.TowerChannel.notice, tower.TowerChannel.read
    gate, enter, select_tower = tower.TowerChannel.gate, tower.TowerChannel.enter, tower.TowerChannel.select_tower

    def player_with_items(self, name):
        """先在专用夹具建角，选角前放入普通消耗品、无色和两张门票。"""
        account = self.player(name, False)
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60 WHERE name=?', (name,))
            db.execute('INSERT INTO character_area SELECT character_id,3,2,474,234,5 FROM characters WHERE name=?',
                       (name,))
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                           'SELECT character_id,0,?,?,? FROM characters WHERE name=?',
                           [(41, 1110, 3, name), (73, 3037, 7, name), (105, 4183, 2, name)])
        return self.login(account)

    def inventory(self, name):
        """按当前背包逐槽计算加载值和销毁命令校验值。"""
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            rows = db.execute('SELECT slot,item_id,additional FROM character_items JOIN characters USING(character_id) '
                              'WHERE space=0 AND name=? ORDER BY slot', (name,)).fetchall()
        currency, skills = loading_data(self.root, name)
        stack = [(slot, item, count, None, 0) for slot, item, count in rows]
        check = DungeonMachine().inventory(currency, [], stack, 0x5566)
        loading = DungeonMachine().loading(currency, skills, 0x5566)
        return rows, struct.pack('<I', check) + loading[4:]

    def ready(self, users, names, floor):
        """核对通知 155，等待所有席位加载完成。楼层切换时不能丢物品。"""
        rooms = [self.notice(p, 155, (37, 14)) for p in users]
        self.assertEqual(len(set(rooms)), 1)
        self.assertEqual(struct.unpack_from('<H', rooms[0])[0], floor)
        self.command(users[0], 50, drop_body(73, 1), bytes([0, 23, 0]))
        for p, name in zip(users, names, strict=True):
            p.send(40, self.inventory(name)[1])
        for p in users:
            self.notice(p, 30, (37, 14))
        self.command(users[0], 169, b'\1')
        return rooms[0]

    def drop(self, users, slot, item, count):
        """来源只扣一次，同房每个席位收到同一份无归属地面记录。"""
        host = users[0]
        self.command(host, 50, drop_body(slot, count), struct.pack('<BBHI', 1, 0, slot, count))
        if len(users) > 1:
            self.read(host, 14)
        notices = [self.read(p, 40) for p in users]
        if len(users) == 1:
            self.read(host, 14)
        self.assertEqual(len(set(notices)), 1)
        uid = struct.unpack_from('<H', notices[0])[0]
        self.assertEqual(notices[0], struct.pack('<HhhHIBIHIBH', uid, 250, 168, host.actor, item, 0,
                                                count, 0, 0, 0, 0))
        return struct.pack('<H14x', uid)

    def check_tower(self, dungeon, members):
        """实测拒绝、普通无色落地、队友拾取、重复请求和未拾物品的跨层清理。"""
        names = ['丢物甲', '丢物乙'][:members]
        users = [self.player_with_items(name) for name in names]
        host = users[0]
        self.enter(users, dungeon)
        room = self.ready(users, names, 1)
        rows, loading = self.inventory(names[0])
        self.assertEqual(rows, [(41, 1110, 3), (73, 3037, 7), (105, 4183, 1)])
        for slot, count in [(73, 8), (105, 1)]:
            self.command(host, 50, drop_body(slot, count), bytes([0, 23, 0]))
        # 不能把本该落地的可交易物改成销毁。门票不允许落地，确认销毁走命令 18。
        self.command(host, 18, struct.pack('<BBHHII', 0, 1, 1, 73, 3037, 1) + loading[:4], bytes([0, 23, 0]))
        self.assertEqual(self.inventory(names[0])[0], rows)
        self.command(host, 18, struct.pack('<BBHHII', 0, 1, 1, 105, 4183, 1) + loading[:4],
                     struct.pack('<BBBHI', 1, 0, 1, 105, 1))
        self.read(host, 14)
        pickup = self.drop(users, 73, 3037, 2)
        self.assertEqual(self.inventory(names[0])[0], [(41, 1110, 3), (73, 3037, 5)])
        self.command(users[-1], 46, pickup)
        picked = [self.read(p, 39) for p in users]
        self.assertEqual(len(set(picked)), 1)
        recipient = struct.unpack_from('<H', picked[0], 8)[0]
        winner = next(p for p in users if p.actor == recipient)
        self.read(winner, 14)
        self.command(host, 46, pickup, bytes([0, 21]))
        # 普通药在死亡之塔不能使用，在迷妄之塔饮用后处于冷却，两者均可继续落地。
        for attempt in range(2):
            accepted = dungeon == 11001 and attempt == 0
            check = self.inventory(names[0])[1][:4]
            self.command(host, 47, struct.pack('<HB', 41, 0) + check,
                         struct.pack('<BHB', 1, 41, 0) if accepted else bytes([0, 19, 0]))
            if accepted:
                self.read(host, 14)
        abandoned = self.drop(users, 41, 1110, 1)
        self.assertNotEqual(pickup, abandoned)
        for row in struct.iter_unpack('<BHHBBBB', room[9:9 + 9 * room[8]]):
            host.send(42, struct.pack('<HH25x', row[1], host.actor))
            for p in users:
                self.assertEqual(struct.unpack_from('<H', self.notice(p, 38, (37, 14)))[0], row[1])
        self.command(host, 169, b'\2' + bytes(8))
        host.send(48, struct.pack('<BBII28x', 1, 0, 300, 300))
        self.ready(users, names, 2)
        self.command(host, 46, abandoned, bytes([0, 21]))
        for p, name in zip(users, names, strict=True):
            stacks = {item: count for _, item, count in self.inventory(name)[0]}
            self.assertEqual(stacks[3037], 7 - 2 * (p == host) + 2 * (p == winner))
            self.assertEqual(stacks[1110], 3 - (p == host) * (1 + (dungeon == 11001)))

    def test_death(self):
        """死亡之塔单人拾回。"""
        self.check_tower(11000, 1)

    def test_illusion(self):
        """迷妄之塔双人分配。"""
        self.check_tower(11001, 2)
