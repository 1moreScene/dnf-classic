"""在临时频道重放西海岸选图、扣票、封印房折返、深渊波次和领主结算。"""
from contextlib import closing
from functools import cache
import mysql_database
import struct
import unittest

import test_characters as characters
from test_career_dungeons import route, script
from test_dungeon import Archive, PVF, block
import test_party as party
from test_town_presence import position
from reference_dungeon_exe import DungeonMachine, loading_data


@cache
def dungeon_gate(path):
    """读取当前宽屏 MAP 的地下城门中心，避免沿用旧版地图的横坐标。"""
    source = Archive.open(PVF).read(path).decode('cp949', errors='replace')
    values = map(int, block(source, 'town movable area').split())
    for x, y, width, height, town, area in zip(*[values] * 6, strict=True):
        if (town, area) == (-1, -1):
            return position(x + width // 2, y + height // 2)
    raise AssertionError(path)


class HellPartyServer(unittest.TestCase):
    """协议夹具不读取运行中的用户存档，也不依赖正式服务监听端口。"""
    setUp, start = party.PartyTests.setUp, party.PartyTests.start
    stop, tearDown = party.PartyTests.stop, party.PartyTests.tearDown
    peer, player = party.PartyTests.peer, party.PartyTests.player
    invite, command = party.PartyTests.invite, party.PartyTests.command
    read, update = party.PartyTests.read, party.PartyTests.update
    request = struct.pack('<HBB', 13, 0, 1)

    def join(self, name, *, done=True, tickets=0, level=60):
        """建角后在测试库写入天空之城的解锁任务和破魔石，再通过正式选角加载。"""
        account = self.player(name, False)
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=? WHERE name=?', (level, name))
            db.execute('INSERT INTO character_area SELECT character_id,3,2,474,234,5 FROM characters WHERE name=?', (name,))
            if done:
                db.execute('INSERT INTO character_completed_quests SELECT character_id,2601 FROM characters WHERE name=?', (name,))
            if tickets:
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                           'SELECT character_id,0,105,4151,? FROM characters WHERE name=?', (tickets, name))
        return self.login(account)

    def login(self, account):
        """重新登录测试存档，在城镇待机后才允许选图。"""
        p = self.peer(False)
        p.send(0)
        p.send(1, bytes(2) + characters.wire_string(account) + characters.wire_string(characters.FIXTURE_PASSWORD))
        self.assertEqual(p.receive()[2][0], 1)
        p.roster()
        p.send(4, bytes(1))
        kind, code, body = p.receive()
        self.assertEqual((kind, code, body[0]), (1, 4, 1))
        p.actor = struct.unpack_from('<H', body, 9)[0]
        p.read_player_sync()
        p.send(37, position(474, 234, speed=0))
        self.notice(p, 24, (21, 3, 12, 23, 99))
        return p

    def notice(self, p, opcode, extra=()):
        """只允许穿插明确列出的同步包，重复掉落或无正文命令的错误应答会立即失败。"""
        while True:
            kind, code, data = p.receive()
            self.assertEqual(kind, 0, (opcode, code, data[:16]))
            if code == opcode:
                return data
            self.assertIn(code, extra, (opcode, code, data[:16]))

    def gate(self, *users):
        """从赛利亚房间经西海岸和入口进入 WDM 3。"""
        for p in users:
            for x, y, area, dx, dy in [(474, 330, 0, 667, 186), (2900, 300, 3, 10, 231)]:
                p.send(37, position(x, y))
                self.command(p, 38, struct.pack('<BBHHB', 3, area, dx, dy, 5), bytes(2))
                self.read(p, 24)
            p.send(37, dungeon_gate('map/hendonmyre/d_westcoast.map'))
        self.command(users[0], 15)
        result = []
        for p in users:
            if len(users) > 1:
                self.read(p, 26)
            result.append(struct.unpack('<IBB', self.read(p, 27)))
        self.assertEqual(len(set(result)), 1)
        return result[0]

    def stock(self):
        """借助独立连接检查疲劳和实际持有量，避免只验证通知。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            return db.execute('SELECT used_fatigue,coalesce(additional,0) FROM characters '
                              'LEFT JOIN character_items ON characters.character_id=character_items.character_id AND item_id=4151 '
                              'ORDER BY characters.character_id').fetchall()

    def test_missing_party_ticket(self):
        """全员解锁但队员缺票，保留队长的票及双方疲劳，提示只发送一次。"""
        a = self.join('封印甲', tickets=1)
        b = self.join('封印乙')
        self.invite(a, b)
        self.update([a, b], 0, bytes([0, 4]) + party.seats(0, a, b))
        self.assertEqual(self.gate(a, b), (1, 1, 0))
        a.send(16, self.request)
        for p in (a, b):
            message = self.read(p, 12)
            self.assertEqual(message[7:].decode('gbk'), '玩家[封印乙]缺少[蒸汽之破魔石]1个，无法进入深渊派对。')
        self.assertEqual(a.receive(), (1, 16, bytes([0, 27, 1, 1, 0])))
        self.assertEqual(self.stock(), [(0, 1), (0, 0)])
        self.command(a, 16, struct.pack('<HBB', 13, 0, 0))
        for p in (a, b):
            self.read(p, 28)
            self.assertEqual(self.read(p, 29)[6], 0)

    def test_quest_guard(self):
        """队员无资格时全队不能开启，伪造模式 1 也不扣材料。"""
        a = self.join('验证甲', tickets=1)
        b = self.join('验证乙', done=False, tickets=1)
        self.invite(a, b)
        self.update([a, b], 0, bytes([0, 4]) + party.seats(0, a, b))
        self.assertEqual(self.gate(a, b), (1, 0, 0))
        self.command(a, 16, self.request, b'\0\x15')
        self.assertEqual(self.stock(), [(0, 1), (0, 1)])

    def test_party_paid_entry(self):
        """超过随机触发等级差时仍按付票入口检查，双方库存与开场资料同步。"""
        names = ('挑战队长', '挑战队员')
        a = self.join(names[0], tickets=1)
        b = self.join(names[1], tickets=1, level=51)
        self.invite(a, b)
        self.update([a, b], 0, bytes([0, 4]) + party.seats(0, a, b))
        self.assertEqual(self.gate(a, b), (1, 1, 0))
        for p in (a, b):
            self.assertEqual(self.read(p, 12)[7:].decode('gbk'),
                             '队伍最高60级、最低51级，等级差9级，超过8级，无法开启深渊派对。')
        self.command(a, 16, self.request)
        frames = []
        for p, name in zip((a, b), names):
            self.assertEqual(self.read(p, 14)[:9], struct.pack('<BHHI', 0, 1, 105, 0xffffffff))
            frames.append((self.read(p, 28), self.read(p, 29)))
            self.assertEqual(self.read(p, 221), struct.pack('<I', 1))
            p.send(40, DungeonMachine().loading(*loading_data(self.root, name), mask=0x5566))
        self.assertEqual(frames[0], frames[1])
        self.assertEqual(frames[0][0][-2:], bytes((2, 2)))
        self.assertIn(frames[0][1][6], (1, 2))
        self.assertEqual(self.stock(), [(1, 0), (1, 0)])
        for p in (a, b):
            self.assertEqual(self.read(p, 30), b'')

    def test_ancient_party(self):
        """比尔马克同时消耗免疫胶囊与钢铁之破魔石，A 档第二波不能提前报告死亡。"""
        from test_hellparty_selection import HellSelection
        name = '双层封印'
        account = self.player(name, False)
        HellSelection.unlock(self)
        p = self.login(account)
        party.PartyTests.gate(self, p)
        self.command(p, 15)
        self.assertEqual(self.read(p, 27), struct.pack('<IBB', 0, 1, 0))
        self.command(p, 16, struct.pack('<HBB', 1500, 0, 1))
        self.assertEqual(self.read(p, 14)[:3], struct.pack('<BH', 0, 2))
        self.assertEqual(HellSelection.remaining(self), [])
        self.clear(p, name, 1500, (4, 0), 60038, (2, 1))

    def test_paid_run(self):
        """同一封印房先绕回，再触发。波次尾怪与领主各自只允许结算一次。"""
        name = '封印挑战'
        p = self.join(name, tickets=1)
        self.assertEqual(self.gate(p), (0, 1, 0))
        self.command(p, 16, self.request)
        self.assertEqual(self.read(p, 14)[:9], struct.pack('<BHHI', 0, 1, 105, 0xffffffff))
        self.assertEqual(self.stock(), [(1, 0)])
        self.clear(p, name, 13, (2, 2), 60003, (1, 1))

    def clear(self, p, name, dungeon, seal, seal_map, waves_by_grade):
        """按 DGN 与 MAP 的实际通道离开并返回封印房，校验预留波次和最后的通关结算。"""
        index, mode, maze, bx, by, sx, sy = struct.unpack('<H6B', self.read(p, 28))
        self.assertEqual((index, mode, maze, sx, sy), (dungeon, 0, 0, *seal))
        room = self.read(p, 29)
        grade = room[6]
        self.assertIn(grade, (1, 2))
        wave_count = waves_by_grade[grade - 1]
        values = DungeonMachine().loading(*loading_data(self.root, name), mask=0x5566)
        target = (sx, sy)
        start = tuple(room[:2])
        path = list(route(index, start, target))
        previous = path[-2][0]
        steps = iter(path + list(route(index, target, previous)) + list(route(index, previous, target))
                   + list(route(index, target, (bx, by))))
        cache = {}
        seal_visits = 0
        while True:
            p.send(40, values)
            self.assertEqual(self.notice(p, 30), b'')
            current = tuple(room[:2])
            self.assertEqual(room[6], grade)
            returning = current in cache
            if returning:
                self.assertEqual((len(room), room[7]), (8, 0))
                room = cache[current]
            else:
                self.assertEqual((room[7], room[-1]), (1, 1))
                cache[current] = room
            map_id, count = struct.unpack_from('<HB', room, 8)
            rows = list(struct.iter_unpack('<HBHHBBBB', room[11:11 + 11*count]))
            waves = [r for r in rows if r[0]]
            if not returning:
                for m in sorted((r for r in rows if not r[6]), key=lambda r:r[5] == 3):
                    self.kill(p, m)
            if current == target:
                self.assertEqual(map_id, seal_map)
                self.assertEqual(sorted({m[0] for m in waves}), list(range(1, wave_count + 1)))
                self.assertTrue(all(r[6:] == (1, 0) for r in waves))
                seal_visits += 1
                if seal_visits == 1:
                    p.send(42, struct.pack('<HH25x', waves[0][2], p.actor))
                elif seal_visits == 2:
                    p.send(245)
                    p.send(245)
                    if wave_count > 1:
                        p.send(42, struct.pack('<HH25x', waves[-1][2], p.actor))
                    p.send(48, bytes(38))
                    self.assertEqual(p.receive(), (1, 48, b'\0\x14'))
                    for m in waves:
                        self.kill(p, m)
                    p.send(42, struct.pack('<HH25x', waves[-1][2], p.actor))
            else:
                self.assertFalse(waves)
            if current == (bx, by):
                boss = next(m[2] for m in rows if m[5] == 3)
                break
            dest, i = next(steps)
            gates = list(map(int, script('map', map_id)['pathgate pos']))
            x, y = gates[2*i:2*i + 2]
            p.send(48, struct.pack('<BBII28x', *dest, x + (60, -60, 0, 0)[i], y))
            room = self.notice(p, 29, (37,))
            self.assertEqual(tuple(room[:2]), dest)
        self.assertEqual(seal_visits, 2)
        p.send(127, struct.pack('<HH', p.actor, boss) + values[4:])
        self.notice(p, 127, (37,))
        self.notice(p, 31)
        p.send(49, bytes(28))
        self.notice(p, 34)
        self.notice(p, 35, (14, 37, 5))

    def kill(self, p, m):
        """沿用地图行的 UID，不按模板编号合并同波怪物。"""
        p.send(42, struct.pack('<HH25x', m[2], p.actor))
        self.assertEqual(struct.unpack_from('<H', self.notice(p, 38, (37,)))[0], m[2])
