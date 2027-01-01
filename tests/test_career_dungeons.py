"""在独立频道重放转职时的隐藏地图、通关与难度权限。"""
from collections import deque
from contextlib import closing
from functools import cache
import os
import re
import mysql_database
import struct
import unittest

import test_characters as characters
from test_career_chains import source, title
from test_dungeon_battle import equipment_ids
from test_town_presence import enter_street, walk, position
from test_skill_quickslot import ENTER
from reference_dungeon_exe import DungeonMachine, loading_data
from quest_audit import fields


def script(folder, index):
    """按客户端登记表读取地下城和房间，不用开发服的固定随机数。"""
    pvf = source()[0]
    listing = pvf.read(f'{folder}/{folder}.lst').decode('cp949')
    path = re.search(rf'(?m)^{index}\s+`([^`]+)`', listing)[1]
    return dict(fields(pvf.read(f'{folder}/{path.lower()}').decode('cp949')))


def check_death(test, peer, row, body):
    """校验 38 中的地图实例。精英、精英 APC 与转移领主位置的假领主必须紧接同一计数的 50。"""
    uid, drops = struct.unpack_from('<HB', body)
    test.assertEqual(uid, row[2])
    offset = 3 + drops * struct.calcsize('<HIIHBHH')
    reserved, marks, moved = struct.unpack_from('<BBB', body, offset)
    test.assertEqual(reserved, 0)
    test.assertIn(moved, (0, 1))
    test.assertEqual(len(body), offset + 3 + 2 * moved)
    if row[5] in (1, 6) or moved:
        test.assertLessEqual(marks, 127)
        test.assertEqual(peer.receive(), (0, 50, bytes([marks])))


# 与 MAP 的 pathgate pos 同序，分别是左、右、上、下。
GATES = [(-1, 0, 4), (1, 0, 1), (0, -1, 2), (0, 1, 8)]


def route(index, start, boss):
    """从 DGN 的迷宫格子独立找本次起点到领主房的最短路径。"""
    grid = script('dungeon', index)['greed'][0].strip('`').split()
    queue = deque([(start, [])])
    seen = {start}
    while queue:
        (x, y), steps = queue.popleft()
        if (x, y) == boss:
            return iter(steps)
        for i, (dx, dy, bit) in enumerate(GATES):
            dest = x+dx, y+dy
            if (ord(grid[y][x])-65) & bit and dest not in seen:
                queue.append((dest, steps+[(dest, i)]))
                seen.add(dest)
    raise AssertionError((index, start, boss))


@cache
def gran_gates():
    """从当前宽屏 MAP 分别取出发门和反向门的中心，避免沿用旧入口的坐标。"""
    from test_town_areas import entries
    pvf = source()[0]
    route = [(5, 'gate_hendon'), (2, 'hendon_auction'), (0, 'hendon'), (6, 'd_hendon')]
    centers = {}
    for area, name in route:
        text = pvf.read(f'map/hendonmyre/{name}.map').decode('cp949')
        for x, y, width, height, town, other in entries(text, 'town movable area', 6):
            if town in (2, -1):
                centers[area, other] = x + width // 2, y + height // 2
    return centers


class CareerDungeons(unittest.TestCase):
    """只在临时数据库还原截图中的等级、已接任务和洛兰记录。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui

    def tearDown(self):
        """先关闭检查连接，避免 Windows 占用临时数据库。"""
        if hasattr(self, 'db'):
            self.db.close()
        characters.CharacterTests.tearDown(self)

    def create(self, job=0, active=((501, 4), (806, 1)), done=(101, 804, 805, 864, 1901)):
        """未预置地图主线、通关道具、格兰之森难度或转职结果。"""
        with closing(self.peer()) as p:
            p.roster()
            self.assertEqual(p.create('解锁回归', job)[0], b'\1')
        self.db = mysql_database.Session(self.root/'characters.json')
        with self.db as db:
            db.execute('UPDATE characters SET level=34')
            db.execute('UPDATE character_progress SET experience=?,sp_awarded_level=34', (source()[-1][32],))
            db.executemany('INSERT INTO dungeon_permissions SELECT character_id,?,1 FROM characters', [(1,), (2,)])
            db.execute('INSERT INTO character_area SELECT character_id,2,2,846,271,5 FROM characters')
            db.executemany('INSERT INTO character_quests SELECT character_id,?,? FROM characters', active)
            db.executemany('INSERT IGNORE INTO character_completed_quests SELECT character_id,? FROM characters',
                           [(key,) for key in done])

    def login(self, p=None):
        """核对频道下发的账号难度，进入赫顿玛尔的赛利亚房间。"""
        if p is None:
            p = self.peer()
        else:
            p.send(7)
            self.assertEqual(p.receive(), (1, 7, b'\1\0'))
        p.roster()
        p.send(4, bytes(1))
        kind, op, body = p.receive()
        self.assertEqual((kind, op, body[0]), (1, 4, 1))
        p.actor = struct.unpack_from('<H', body, 9)[0]
        p.read_player_sync()
        kind, op, data = p.receive()
        self.assertEqual((kind, op), (0, 5))
        p.permissions = dict(struct.iter_unpack('<HB', data[2:]))
        p.send(37, position(474, 234, speed=0))
        self.until(p, 24, (21, 3, 12, 23, 99))
        return p

    def until(self, p, op, extra=()):
        """只跳过本次操作允许穿插的通知。"""
        while True:
            kind, code, data = p.receive()
            self.assertEqual((kind, code in extra or code == op), (0, True), (op, code, data[:16]))
            if code == op:
                return data

    def quest(self, p, key, op=33, ok=True):
        """实际接取、放弃和交付，检查可接列表中的后继任务。"""
        if op == 36 and ok:
            self.quest(p, key, 35)
        tail = {35: bytes(1), 36: struct.pack('<HH', 0, 1)}.get(op, b'')
        p.send(op, struct.pack('<H', key) + tail)
        kind, code, data = p.receive()
        if (kind, code) in ((0, 4), (0, 33)):
            # 救援后提前回城，虚弱恢复会补发体力与角色身份。
            self.until(p, 2)
            kind, code, data = p.receive()
        self.assertEqual((kind, code, data[0]), (1, op, int(ok)), (key, data))
        if ok and op in (34, 36):
            offered = self.until(p, 21, (2, 14, 19, 37))
            return {k for k, in struct.iter_unpack('<H', offered[3:])}

    def gate(self, p):
        """经过拍卖场、赫顿玛尔和格兰之森入口，等到通知 27。"""
        centers = gran_gates()
        for origin, area in [(5, 2), (2, 0), (0, 6)]:
            x, y = centers[origin, area]
            dx, dy = centers[area, origin]
            p.send(37, position(x, y))
            p.send(38, struct.pack('<BBHHB', 2, area, dx, dy, 5))
            self.assertEqual(p.receive(), (1, 38, bytes(2)))
            self.until(p, 24, (23,))
        p.send(37, position(*centers[6, -1]))
        p.send(15)
        self.assertEqual(p.receive(), (1, 15, b'\1'))
        self.until(p, 27)

    def clear(self, p, index, difficulty, rescue=False, score=0):
        """重放正式过门、死亡和结算命令，不直接写任务进度或通关记录。"""
        p.send(16, struct.pack('<HBB', index, difficulty, 0))
        self.assertEqual(p.receive(), (1, 16, b'\1'))
        d, mode, maze, bx, by, _, _ = struct.unpack('<H6B', self.until(p, 28))
        self.assertEqual((d, mode, maze), (index, difficulty, 0))
        room = self.until(p, 29)
        target = (bx, by)
        if rescue:
            coords = list(map(int, script('dungeon', index)['boss map']))
            target, = set(zip(coords[::2], coords[1::2])) - {target}
        steps = route(index, tuple(room[:2]), target)
        currency, skills = loading_data(self.root, '解锁回归')
        machine = DungeonMachine()
        values = machine.loading(currency, skills, 0x5566)
        bag = self.db.execute('SELECT slot,item_id,additional,attribute,durability,enchant '
                              'FROM character_items WHERE space=0 ORDER BY slot')
        main = [(slot, item, 1, attr, durability) if item in equipment_ids()
                else (slot, item, n, None, max(0, days)) for slot, item, n, attr, durability, days in bag]
        if main:
            values = struct.pack('<I', DungeonMachine().inventory(currency, [], main, 0x5566)) + values[4:]
        while True:
            p.send(40, values)
            self.until(p, 30)
            map_id, count = struct.unpack_from('<HB', room, 8)
            if index == 1000:
                self.assertEqual(map_id == 2828, rescue and tuple(room[:2]) == target)
            mobs = list(struct.iter_unpack('<HBHHBBBB', room[11:11+11*count]))
            for row in sorted(mobs, key=lambda r: r[5] == 3):
                p.send(42, struct.pack('<HH25x', row[2], p.actor))
                check_death(self, p, row, self.until(p, 38, (37,)))
            if rescue and tuple(room[:2]) == target:
                p.send(35, struct.pack('<HB', 851, 0))
                reply = p.receive()
                if reply[:2] == (0, 37):
                    reply = p.receive()
                self.assertEqual(reply, (1, 35, struct.pack('<BHI', 1, 851, 0)))
                p.send(45)
                self.until(p, 36, (23, 24, 3))
                return
            if tuple(room[:2]) == (bx, by):
                boss = next(m[2] for m in mobs if m[5] == 3)
                break
            dest, i = next(steps)
            gates = list(map(int, script('map', map_id)['pathgate pos']))
            x, y = gates[2*i:2*i+2]
            p.send(48, struct.pack('<BBII28x', *dest, x + (60, -60, 0, 0)[i], y))
            room = self.until(p, 29, (37,))
            self.assertEqual(tuple(room[:2]), dest)
        p.send(127, struct.pack('<HH', p.actor, boss) + values[4:])
        reply = p.receive()
        if reply[:2] == (0, 37):
            reply = p.receive()
        self.assertEqual(reply, (0, 127, b'\1\1' + struct.pack('<H', boss)))
        self.until(p, 31)
        p.send(49, struct.pack('<16xH10x', score))
        self.until(p, 34)
        self.until(p, 35, (14, 37, 5))
        p.send(45)
        self.until(p, 36, (23, 24, 3))

    def test_sword(self):
        """剑魂 4 单独在途不能开图，接取辛达主线、普通通关、交付后再打冒险。"""
        self.create()
        with closing(self.login()) as p:
            self.quest(p, 203, ok=False)
            self.gate(p)
            p.send(16, struct.pack('<HBB', 1000, 0, 0))
            self.assertEqual(p.receive(), (1, 16, b'\0\x15'))
        with closing(self.login()) as p:
            for key in (201, 202):
                self.quest(p, key)
                self.assertIn(key+1, self.quest(p, key, 36))
            self.quest(p, 203)
            self.gate(p)
            p.send(16, struct.pack('<HBB', 1000, 1, 0))
            self.assertEqual(p.receive(), (1, 16, b'\0\x08'))
            self.clear(p, 1000, 0)
            self.assertEqual(self.db.execute('SELECT additional FROM character_items WHERE item_id=3081').fetchone(), (1,))
            self.quest(p, 806, 36, False)
            self.quest(p, 203, 36)
        with closing(self.login()) as p:
            self.assertEqual(p.permissions[1000], 1)
            self.gate(p)
            self.clear(p, 1000, 1)
            self.quest(p, 806, 36)
            self.assertEqual(self.db.execute('SELECT grow_type FROM characters').fetchone(), (1,))

    def test_summoner(self):
        """接取救援后去非领主候选格，清场触发 35，回城交付开启下一步。"""
        self.create(3, (), (101, 201, 202, 203, 849, 850))
        with closing(self.login()) as p:
            self.quest(p, 851)
            self.gate(p)
            self.clear(p, 1000, 0, rescue=True)
        with closing(self.login()) as p:
            self.assertIn(852, self.quest(p, 851, 36))
            self.quest(p, 852)
            self.gate(p)
            self.clear(p, 1000, 0)
        with closing(self.login()) as p:
            self.gate(p)
            self.clear(p, 1000, 1, score=70)
            self.quest(p, 852, 36, False)
        with closing(self.login()) as p:
            self.assertEqual(p.permissions[1000], 2)
            self.gate(p)
            self.clear(p, 1000, 2)
            self.assertIn(853, self.quest(p, 852, 36))

    def test_ammunition(self):
        """女弹药专家三张图逐张通关普通、冒险，检查另一张隐藏图和单人通关规则。"""
        self.create(5, (), (101, 201, 202, 203))
        with closing(self.login()) as p:
            self.quest(p, 5110)
            self.gate(p)
            p.send(16, struct.pack('<HBB', 9, 0, 0))
            self.assertEqual(p.receive(), (1, 16, b'\0\x15'))
        with closing(self.login()) as p:
            for key, index in [(5110, 9), (5111, 8), (5112, 1000)]:
                if index != 9:
                    self.login(p)
                self.quest(p, 116 if index == 9 else key)
                self.gate(p)
                self.clear(p, index, 0)
                self.quest(p, key, 36, False)
                if index == 9:
                    self.quest(p, 116, 36)
                self.login(p)
                self.assertEqual(p.permissions[index], 1)
                self.gate(p)
                self.clear(p, index, 1)
                self.quest(p, key, 36)
        self.assertEqual(self.db.execute('SELECT grow_type FROM characters').fetchone(), (4,))

    @staticmethod
    def gran_gate():
        """从赫顿玛尔的赛利亚房间步行到格兰之森选图界面。"""
        events = ENTER + enter_street()
        for direction, ms in [('Down', 550), ('Left', 1300), ('Down', 640), ('Down', 650),
                              ('Left', 3000), ('Left', 6500)]:
            events += walk(direction, ms)
            if ms in (640, 3000, 6500):
                events.extend([dict(type='wait_server'), dict(type='tick', milliseconds=6000)])
        return events

    def selection(self, name, expected, enter=None):
        """正式客户端从赛利亚房间步行到格兰之森，检查列表和所选难度后进入首房。"""
        events = self.gran_gate()
        if enter is not None:
            dungeon, difficulty, heading = enter
            events += [dict(type='click', control=f'worldmap-dungeon-{expected.index(dungeon)}')]
            events += [dict(type='click', control='worldmap-next')] * difficulty
        screen = self.root/f'{name}-map.png'
        events += [dict(type='checkpoint', name='map', screenshot=str(screen))]
        if enter is not None:
            events += [dict(type='click', control='worldmap-start'), dict(type='wait_server'),
                       dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                       dict(type='tick', milliseconds=2400)]
        report, image = self.ui(events, name)
        point = report['checkpoints']['map']
        selection = point['worldmap']
        self.assertEqual([d['id'] for d in selection['dungeons']], expected)
        if enter is not None:
            self.assertEqual(selection['difficulty'], difficulty)
            self.assertEqual(report['dungeon']['phase'], 'Ready')
            labels = dict(zip(report['control_names'], report['ui']['states']))
            self.assertEqual(labels['current-dungeon']['text'], heading)
        if os.environ.get('DNF_CAREER_REPORT'):
            folder = characters.ROOT/'artifacts/career'
            folder.mkdir(parents=True, exist_ok=True)
            (folder/f'{name}-map.png').write_bytes(screen.read_bytes())
            (folder/f'{name}.png').write_bytes(image.read_bytes())

    def test_selection(self):
        """复现截图，验证两张隐藏图的独立解锁、普通通关后的难度按钮及实际入场。"""
        self.create()
        ordinary = list(range(3, 9))
        self.selection('gran-locked', ordinary)
        with closing(self.login()) as p:
            self.quest(p, 116)
        self.selection('gran-frost', ordinary + [9])
        with closing(self.login()) as p:
            self.quest(p, 116, 34)
            for key in (201, 202):
                self.quest(p, key)
                self.quest(p, key, 36)
            self.quest(p, 203)
        self.selection('gran-active', ordinary + [1000])
        # 单独验证频道重启后仍能恢复已有任务和地图权限。
        self.stop()
        self.start()
        with closing(self.login()) as p:
            self.gate(p)
            self.clear(p, 1000, 0)
            self.quest(p, 203, 36)
        self.selection('gran-adventure', ordinary + [1000], (1000, 1, '暗黑雷鸣废墟 - 冒险'))

    def test_frost(self):
        """女枪手从 G.S.D 的开图任务进入冰霜幽暗密林，检查客户端首房。"""
        self.create(5, (), (101,))
        with closing(self.login()) as p:
            self.quest(p, 116)
            self.quest(p, 5110)
        self.selection('gran-frost-entry', list(range(3, 10)), (9, 0, '冰霜幽暗密林 - 普通'))

    def test_sinda(self):
        """34 级角色保留两条在途任务，经辛达本人菜单领取开图第一步。"""
        from test_npc import click
        self.create()
        events = ENTER + enter_street() + walk('Down', 550) + walk('Right', 1300)
        events += [dict(type='tick', milliseconds=300)] + click(469, 277)
        events += [dict(type='click', control='npc:quest'),
                   dict(type='checkpoint', name='offers', screenshot=str(self.root/'offers.png')),
                   dict(type='click', control='quest:row:201'), dict(type='key', key='Escape'),
                   dict(type='click', control='quest:accept'), dict(type='wait_server')]
        result, _ = self.ui(events, 'sinda')
        point = result['checkpoints']['offers']
        labels = dict(zip(point['control_names'], point['ui']['states']))
        self.assertEqual(labels['quest:row:201:name']['text'], '辛达丢失的锤子')
        self.assertEqual({k for k, in self.db.execute('SELECT quest_id FROM character_quests')}, {501, 806, 201})
        self.assertEqual(self.db.execute('SELECT additional FROM character_items WHERE item_id=3080').fetchone(), (1,))
        if os.environ.get('DNF_CAREER_REPORT'):
            folder = characters.ROOT/'artifacts/career'
            folder.mkdir(parents=True, exist_ok=True)
            (folder/'sinda-menu.png').write_bytes((self.root/'offers.png').read_bytes())


class CareerRoutes(unittest.TestCase):
    """从 QST、MAP、WDM 和 DGN 独立核对各转职条件，不给所有隐藏图设置通行。"""

    def test_routes(self):
        """逐条取最高必要难度，按怪物实际分布补出没有写明地下城的任务物品。"""
        pvf, rows, routes, _, _ = source()
        worlds = {}
        for world in (2, 3):
            data = list(map(int, script('worldmap', world)['dungeon']))
            for dungeon, key in zip(data[::2], data[1::2], strict=True):
                worlds.setdefault(dungeon, set()).add(key)
        self.assertEqual(worlds[1000], {203})
        self.assertEqual(worlds[9], {4, 116})
        self.assertTrue(rows[4]['hidden'])
        for key, pre in [(116, []), (201, []), (202, [[201]]), (203, [[202]])]:
            self.assertEqual(rows[key]['pre'], pre)
            self.assertLessEqual(rows[key]['levels'][0], 18)
            self.assertFalse(rows[key]['hidden'])

        monsters = {}
        listing = pvf.read('map/map.lst').decode('cp949')
        for path in re.findall(r'`([^`]+\.map)`', listing, re.I):
            raw = pvf.read('map/'+path.lower()).decode('cp949', 'replace')
            if '[dungeon]' not in raw or '[greed]' not in raw:
                continue
            tags = dict(fields(raw))
            for dungeon in set(map(int, tags['dungeon'])) & worlds.keys():
                # 可选附加参数会改变记录长度，按复制类型定位每条摆放的八个前导整数。
                for enemy in re.findall(r'(-?\d+)\s+(?:-?\d+\s+){7}`\[(?:fixed|ratio|half)\]`',
                                        ' '.join(tags.get('monster', []))):
                    monsters.setdefault(int(enemy), set()).add(dungeon)

        # 各行按 CHR 成长编号排列，难度依次为普通、冒险、勇士。
        expected = [
            [{1000:1}, {1000:0}, {1000:0}, {1000:0}],
            [{8:0}, {7:0,8:0,1000:0}, {1000:1}, {1000:1}],
            [{7:0,8:0,1000:0}, {7:1,8:1,1000:1}, {8:2}, {1000:0}],
            [{5:0,9:0,8:0,1000:0}, {1000:2}, {7:0,8:0,1000:1}, {8:0,9:0,5:0,1000:0,11:1}],
            [{8:1,1000:0}, {8:0,1000:1}, {1000:1}],
            [{7:0,8:0,1000:0}, {7:1,8:1,1000:1}, {8:1,1000:1}, {9:1,8:1,1000:1}],
        ]
        self.assertEqual(len(routes), sum(map(len, expected)))
        for (job, growth), order in routes.items():
            needs = {}
            for key in order:
                row = rows[key]
                if row['change'] != 1:
                    continue
                q = script('quest', key)
                targets = []
                if row['kind'] in ('condition under clear', 'hunt monster'):
                    targets.append(row['data'][:2])
                elif row['kind'] == 'clear map':
                    dungeon, mode, room, chance = map(int, q['appear map'])
                    self.assertEqual((room, chance), (row['data'][0], 100))
                    targets.append((dungeon, mode))
                else:
                    self.assertIn(row['kind'], ('meet npc', 'seeking'))
                drops = list(map(int, q.get('monster reward item', [])))
                lowest = {}
                for i in range(0, len(drops), 7):
                    enemy, dungeon, mode, item, _, chance, _ = drops[i:i+7]
                    self.assertGreater(chance, 0)
                    if dungeon == -1:
                        dungeon, = monsters[enemy]
                    self.assertIn(dungeon, monsters[enemy])
                    lowest[dungeon, item] = min(lowest.get((dungeon, item), mode), mode)
                targets.extend((d, n) for (d, _), n in lowest.items())
                for dungeon, mode in targets:
                    self.assertTrue(worlds[dungeon] & {-1, 116, 203})
                    self.assertLessEqual(int(script('dungeon', dungeon)['minimum required level'][0]), 18)
                    needs[dungeon] = max(needs.get(dungeon, 0), mode)
            self.assertEqual(needs, expected[job][growth-1], (job, title(job, growth)))
