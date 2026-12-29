"""临时频道从根特入口实走六种迷宫，验证任务分流、救援、过门和通关。"""
from collections import deque
from contextlib import closing
import re
import mysql_database
import struct
import unittest

from reference_dungeon_exe import DungeonMachine, loading_data
from reference_nudp_exe import OriginalNudp
from test_career_dungeons import GATES, fields, script, source
import test_hellparty_server as channel
import test_party as party
from test_town_presence import position


def path(index, maze, start, boss, via):
    """从频道选中的迷宫读取连通位。先到救援行所在地图，途中不穿过领主房。"""
    archive = source()[0]
    listing = archive.read('dungeon/dungeon.lst').decode('cp949')
    name = re.search(rf'(?m)^{index}\s+`([^`]+)`', listing)[1]
    dgn = fields(archive.read('dungeon/' + name.lower()).decode('cp949'))
    grid = [v[0].strip('`').split() for k, v in dgn if k == 'greed'][maze]
    for goal in [via, boss] if via is not None else [boss]:
        pending = deque([(start, [])])
        seen = {start}
        while pending:
            (x, y), steps = pending.popleft()
            if (x, y) == goal:
                yield from steps
                start = goal
                break
            for i, (dx, dy, mask) in enumerate(GATES):
                dest = x + dx, y + dy
                if dest == boss and goal != boss:
                    continue
                if (ord(grid[y][x]) - 65) & mask and dest not in seen:
                    pending.append((dest, steps + [(dest, i)]))
                    seen.add(dest)
        else:
            raise AssertionError((index, maze, start, goal))


class AntberrChannel(unittest.TestCase):
    """使用临时建角、独立数据库和随机端口，按实际通知 28 选择路径。"""

    setUp, start = party.PartyTests.setUp, party.PartyTests.start
    stop, tearDown = party.PartyTests.stop, party.PartyTests.tearDown
    peer, player = party.PartyTests.peer, party.PartyTests.player
    command, read = party.PartyTests.command, party.PartyTests.read
    login, notice = channel.HellPartyServer.login, channel.HellPartyServer.notice

    def rescue(self, p, data, expected):
        """读取普通行号和落点，沿用原 2E 报文，将救援角色登记为下一次击杀者。"""
        index, level, offset = {8824: (600, 35, 0), 8333: (10401, 60, 20)}[expected]
        props = iter(map(int, data['passive object']))
        row, (_, x, y, z) = next((r, v) for r, v in enumerate(zip(*[props] * 4)) if v[0] == expected)
        uid = 0x4321
        body = struct.pack('<HHBHhhhBBHH3xhBBBBi', index, 0, level, uid, x + offset, y + offset,
                           z + offset, 1, 0, 0x21, row, 0, 1, 0, 0, 0, 0)
        native = OriginalNudp()
        p.sock.sendall(native.message(2, 0x2e, body))
        if expected == 8333:
            # 怪物已经扣血至零但死亡动作还未结束，击杀者比 42 先退场。
            p.sock.sendall(native.message(2, 0x17, struct.pack('<HH', 0x111, uid)))
        return uid

    def clear(self, index, maze, expected, *, active=None, done=None, via=None, prop=None):
        """从城镇选图，按服务器实际生成的房间和对象号提交死亡及领主校验。"""
        name = '天界回归'
        account = self.player(name, False)
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.execute('INSERT INTO character_area SELECT character_id,6,4,474,234,5 FROM characters')
            db.executemany('INSERT INTO character_completed_quests SELECT character_id,? FROM characters',
                           [(key,) for key in (4414, done) if key is not None])
            if active is not None:
                db.execute('INSERT INTO character_quests SELECT character_id,?,1 FROM characters', (active,))
        p = self.login(account)
        # 选角回到根特的赛利亚房间。外围经市场，另外两座地下城经工坊街道。
        gates = [(474, 330, 1, 1172, 159)]
        if index == 80:
            gates.extend([(832, 349, 0, 886, 149), (1551, 270, 2, 11, 190)])
        else:
            gates.append((1995, 270, 3, 11, 190))
        for x, y, area, dx, dy in gates:
            p.send(37, position(x, y))
            self.command(p, 38, struct.pack('<BBHHB', 6, area, dx, dy, 5), bytes(2))
            self.read(p, 24)
        p.send(37, position(990, 190))
        self.command(p, 15)
        self.read(p, 27)
        self.command(p, 16, struct.pack('<HBB', index, 0, 0))
        dungeon, mode, layout, bx, by, _, _ = struct.unpack('<H6B', self.notice(p, 28, (14,)))
        self.assertEqual((dungeon, mode, layout), (index, 0, maze))
        room = self.read(p, 29)
        steps = path(index, maze, tuple(room[:2]), (bx, by), via)
        loading = DungeonMachine().loading(*loading_data(self.root, name), mask=0x5566)
        seen = {}
        credited = False
        retired = None
        checked_next = False
        while True:
            p.send(40, loading)
            self.notice(p, 30)
            current = tuple(room[:2])
            if current in seen:
                self.assertEqual((len(room), room[7]), (8, 0))
                data = seen[current]
            else:
                map_id, count = struct.unpack_from('<HB', room, 8)
                data = seen[current] = script('map', map_id)
                rows = list(struct.iter_unpack('<HBHHBBBB', room[11:11 + 11 * count]))
                targets = [r for r in rows if r[5] != 5 or data['ai character'][r[1] * 8 + 4] == '`[monster]`']
                targets.sort(key=lambda r: r[5] == 3)
                if retired is not None and not checked_next and len(targets) > 1:
                    # 新房先给第二个目标提交旧号。若被错误接受，下一条 38 的目标就不是第一行。
                    p.send(42, struct.pack('<HH25x', targets[1][2], retired))
                    checked_next = True
                killer = self.rescue(p, data, prop) if current == via else p.actor
                for m in targets:
                    p.send(42, struct.pack('<HH25x', m[2], killer))
                    self.assertEqual(struct.unpack_from('<H', self.notice(p, 38, (37,)))[0], m[2])
                    if killer != p.actor:
                        credited = True
                        retired = killer
                    killer = p.actor
            if current == (bx, by):
                boss, = [r for r in rows if r[5] == 3]
                self.assertEqual(boss[3], expected)
                break
            dest, i = next(steps)
            x, y = map(int, data['pathgate pos'][2 * i:2 * i + 2])
            p.send(48, struct.pack('<BBII28x', *dest, x + (60, -60, 0, 0)[i], y))
            room = self.notice(p, 29, (37,))
            self.assertEqual(tuple(room[:2]), dest)
        self.assertEqual(credited, via is not None)
        self.assertEqual(checked_next, via is not None)
        p.send(127, struct.pack('<HH', p.actor, boss[2]) + loading[4:])
        self.assertEqual(self.notice(p, 127, (37,)), struct.pack('<BBH', 1, 1, boss[2]))
        self.notice(p, 31)

    def test_outer(self):
        """外围访问 10053 的牢笼，必要时穿过已清空房间折返。"""
        self.clear(80, 0, 61709, via=(1, 1), prop=8824)

    def test_east(self):
        """普通东门进入苏雷德房。"""
        self.clear(81, 1, 61112)

    def test_east_quest(self):
        """进行中 4212 进入卡斯珀房。"""
        self.clear(81, 0, 56501, active=4212)

    def test_south(self):
        """普通南门进入波西克房。"""
        self.clear(82, 1, 61712)

    def test_south_quest(self):
        """进行中 4360 优先于已完成 4363。"""
        self.clear(82, 0, 61712, active=4360, done=4363)

    def test_south_gt(self):
        """完成 4363 进入 GT-9600 路线，通讯器支援退场后才收到本房击杀。"""
        self.clear(82, 2, 61710, done=4363, via=(0, 0), prop=8333)


if __name__ == '__main__':
    unittest.main()
