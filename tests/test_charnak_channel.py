"""在临时频道走完斯顿雪域的七个副本，包含双人通关和仅限单人进入的任务迷宫。"""
from contextlib import closing
import mysql_database
import struct
import unittest

from reference_dungeon_exe import DungeonMachine, loading_data
from test_antberr_channel import path
from test_career_dungeons import script
import test_hellparty_server as channel
import test_party as party
from test_town_presence import position


class CharnakChannel(unittest.TestCase):
    """只在本次启动的临时服建角和设置等级。协议提交死亡，战斗过程另由房间回放验证。"""

    setUp, start = party.PartyTests.setUp, party.PartyTests.start
    stop, tearDown = party.PartyTests.stop, party.PartyTests.tearDown
    player = party.PartyTests.player
    invite, update = party.PartyTests.invite, party.PartyTests.update
    command, read = party.PartyTests.command, party.PartyTests.read
    login = channel.HellPartyServer.login

    def notice(self, p, opcode, extra=()):
        """带难度资格的角色选角时，在城镇通知 24 前核对地下城权限通知 5。"""
        expect = channel.HellPartyServer.notice
        if opcode == 24 and self.rank:
            permissions = expect(self, p, 5, extra)
            self.assertEqual(permissions, struct.pack('<HHB', 1, 141, self.rank))
        return expect(self, p, opcode, extra)

    def peer(self, login=True):
        """本地调试版建立角色档案时可能与其余离屏回放并行，保留充足的读取时间。"""
        client = party.PartyTests.peer(self, login)
        client.sock.settimeout(90)
        return client

    def party_member(self, name, quest, difficulty):
        """以新角色从雪域赛丽亚房间出发，在测试库预置进行中任务与所需难度资格。"""
        account = self.player(name, False)
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60 WHERE name=?', (name,))
            db.execute('INSERT INTO character_area SELECT character_id,5,1,474,234,5 FROM characters WHERE name=?',
                       (name,))
            if difficulty:
                db.execute('INSERT INTO dungeon_permissions SELECT character_id,141,? FROM characters WHERE name=?',
                           (difficulty, name))
            if quest:
                db.execute('INSERT INTO character_quests SELECT character_id,?,1 FROM characters WHERE name=?',
                           (quest, name))
        self.rank = difficulty
        return self.login(account)

    def clear(self, dungeon, maze, boss_id, quest=None):
        """每间房各连接均确认加载，按 DGN 通路和 MAP 门位移动，检查全员收到领主校验及通关。"""
        # DungeonLoader 的 cant giveup 会排除多人任务迷宫，难度取原任务狩猎条件。
        definition = script('quest', quest) if quest else {}
        difficulty = int(definition['int data'][1]) if quest else 0
        names = ['雪域甲'] if definition.get('cant giveup') == ['1'] else ['雪域甲', '雪域乙']
        users = [self.party_member(name, quest, difficulty) for name in names]
        leader = users[0]
        if len(users) > 1:
            self.invite(*users)
            self.update(users, 0, bytes([0, 4]) + party.seats(0, *users))
        for p in users:
            for x, y, area, dx, dy in [(474, 330, 0, 1271, 481), (42, 405, 2, 861, 417)]:
                p.send(37, position(x, y))
                self.command(p, 38, struct.pack('<BBHHB', 5, area, dx, dy, 5), bytes(2))
                self.read(p, 24)
            p.send(37, position(26, 410))
        self.command(leader, 15)
        for p in users:
            if len(users) > 1:
                self.read(p, 26)
            self.read(p, 27)
        self.command(leader, 16, struct.pack('<HBB', dungeon, difficulty, 0))
        frames = [self.notice(p, 28, (14,)) for p in users]
        self.assertEqual(len(set(frames)), 1)
        index, rank, layout, bx, by, _, _ = struct.unpack('<H6B', frames[0])
        self.assertEqual((index, rank, layout), (dungeon, difficulty, maze))
        machine = DungeonMachine()
        masks = [machine.loading(*loading_data(self.root, name), mask=0x5566) for name in names]
        route = None
        maps = []
        while True:
            rooms = [self.notice(p, 29, (37,)) for p in users]
            self.assertEqual(len(set(rooms)), 1)
            a = rooms[0]
            for p, mask in zip(users, masks, strict=True):
                p.send(40, mask)
            for p in users:
                self.assertEqual(self.notice(p, 30), b'')
            current = tuple(a[:2])
            if route is None:
                route = path(dungeon, maze, current, (bx, by), None)
            map_id, count = struct.unpack_from('<HB', a, 8)
            maps.append(map_id)
            data = script('map', map_id)
            rows = list(struct.iter_unpack('<HBHHBBBB', a[11:11+11*count]))
            for row in sorted(rows, key=lambda r: r[5] in (3, 8)):
                if row[3] == 1034 or (row[5] == 5 and data['ai character'][row[1]*8+4] != '`[monster]`'):
                    continue
                leader.send(42, struct.pack('<HH25x', row[2], leader.actor))
                for p in users:
                    received = self.notice(p, 38, (37,))
                    self.assertEqual(struct.unpack_from('<H', received)[0], row[2])
            if current == (bx, by):
                bosses = [r for r in rows if r[5] in (3, 8)]
                expected = boss_id if isinstance(boss_id, tuple) else (boss_id,)
                self.assertCountEqual([r[3] for r in bosses], expected)
                break
            dest, i = next(route)
            x, y = map(int, data['pathgate pos'][2*i:2*i+2])
            leader.send(48, struct.pack('<BBII28x', *dest, x + (60, -60, 0, 0)[i], y))
        for i, boss in enumerate(bosses, 1):
            leader.send(127, struct.pack('<HH', leader.actor, boss[2]) + masks[0][4:])
            for p in users:
                self.assertEqual(self.notice(p, 127, (37,)), struct.pack('<BBH', 1, int(i == len(bosses)), boss[2]))
        for p in users:
            self.assertEqual(self.notice(p, 31), b'')
        print(dungeon, maze, len(users), difficulty, maps, boss_id)

    def test_ice_heart(self):
        """冰心少年保留需要保护的 1034。"""
        self.clear(41, 0, 1030)

    def test_ridge(self):
        """两位领主都提交确认后才能收到通关。"""
        self.clear(40, 0, (1017, 1014))

    def test_ricu(self):
        """利库天井按频道分配的领主位置行进。"""
        self.clear(42, 0, 61705)

    def test_white_land(self):
        """白色废墟按频道分配的领主位置行进。"""
        self.clear(43, 0, 61707)

    def test_palace(self):
        """冰雪宫殿清场不要求击杀友方 AI 角色。"""
        self.clear(44, 0, 61704)

    def test_scasa(self):
        """斯卡萨之巢核对 9310 的领主。"""
        self.clear(45, 0, 61456)

    def test_bwanga(self):
        """没有进行中的任务时选择完整的修炼场。"""
        self.clear(141, 0, 61806)

    def test_hawkeye(self):
        """霍克伊为 4002 迷宫的任务领主。"""
        self.clear(141, 1, 56035, 4002)

    def test_malaga(self):
        """马拉加为 4003 迷宫的任务领主。"""
        self.clear(141, 2, 56037, 4003)

    def test_larry(self):
        """莱里特·拉里为 4004 迷宫的任务领主。"""
        self.clear(141, 3, 56038, 4004)

    def test_medusa(self):
        """美杜莎莎为 4005 迷宫的任务领主。"""
        self.clear(141, 4, 56036, 4005)

    def test_snowstorm(self):
        """4006 末房以类型 8 的雪山雀瑟为领主。"""
        self.clear(141, 5, 20607, 4006)

    def test_final_training(self):
        """4007 再次进入布万加领主房。"""
        self.clear(141, 6, 61806, 4007)


if __name__ == '__main__':
    unittest.main()
