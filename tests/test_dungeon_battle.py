"""在独立进程按正常选角、进图和键盘输入通关，不向游戏写入坐标、怪物状态或伤害。"""
from collections import Counter, deque
from contextlib import closing
from functools import cache
import re
import json
import math
import os
import mysql_database
import struct
import subprocess
import time
import unittest

import test_characters as characters
import test_dungeon_session as session
import test_town_presence as town
from viewport import INSET, SIZE, check_frame


@cache
def equipment_ids():
    """任务通关可能拾到装备，按本版 EQU 注册表区分装备品质种子与堆叠数量。"""
    paths = session.Archive.open(session.PVF).read('equipment/equipment.lst')
    return frozenset(map(int, re.findall(rb'(?m)^\s*(\d+)\s+`', paths)))


def walk(dx, dy):
    """把目标偏移转换为键盘移动。"""
    keys = []
    if abs(dx) > 5:
        keys.append('ArrowLeft' if dx < 0 else 'ArrowRight')
    if abs(dy) > 4:
        keys.append('ArrowUp' if dy < 0 else 'ArrowDown')
    return keys


def route(grid, start, goal, *, margin=True):
    """由地图只读通行样本找通向目标的最近可站立点。"""
    def point(x, y):
        """半格中心对应的世界坐标。"""
        return x * 8, y * 6

    # 避开图块边缘，避免加速度和采样误差让脚底在拐角处碰撞。
    if margin:
        grid = [''.join('1' if min(x, y) and x+1 < len(row) and y+1 < len(grid)
                        and all(grid[j][x-1:x+2] == '111' for j in (y-1, y, y+1)) else '0'
                        for x in range(len(row))) for y, row in enumerate(grid)]
    origin = min(((x, y) for y, row in enumerate(grid) for x, v in enumerate(row) if v == '1'),
                 key=lambda p: math.dist(point(*p), start))
    queue = deque([origin])
    links = {origin: None}
    while queue:
        x, y = queue.popleft()
        for i, j in ((x + 1, y), (x - 1, y), (x, y - 1), (x, y + 1)):
            if 0 <= j < len(grid) and 0 <= i < len(grid[j]) and grid[j][i] == '1' and (i, j) not in links:
                links[i, j] = (x, y)
                queue.append((i, j))
    cursor = min(links, key=lambda p: math.dist(point(*p), goal))
    result = []
    while cursor:
        result.append(point(*cursor))
        cursor = links[cursor]
    return result


class DungeonBattle(unittest.TestCase):
    """真实客户端、独立频道和临时数据库之间的回归。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    create = session.DungeonSession.create
    loading_peer = session.DungeonSession.loading_peer

    def test_replay_death_and_gate(self):
        """未清房、冒用攻击人、重复击杀、越过门区及折返不会刷新战利品或怪物。"""
        peer, values = self.loading_peer(inventory=True, materials=[(73, 3033, 10)])
        peer.send(40, values)
        self.assertEqual(peer.receive(), (0, 30, b''))
        room, rows, start, _ = self.first_room
        other, gate, back = ((1, 0), (1070, 216), (48, 233)) if room == 3 else ((0, 0), (48, 233), (1070, 216))

        def move(dest, xy):
            """独立构造 48 号命令，长度为三十八字节。"""
            peer.send(48, struct.pack('<BBII28x', *dest, *xy))

        def kill(uid, actor):
            """发送零贡献行的普通怪物死亡命令。"""
            peer.send(42, struct.pack('<HH25x', uid, actor))

        def clear(monsters):
            """重复杀同一编号，不重复下发通知 38 或经验。"""
            for row in monsters:
                kill(row[2], self.dungeon_actor)
                kind, opcode, body = peer.receive()
                self.assertEqual((kind, opcode, struct.unpack_from('<H', body)[0]), (0, 38, row[2]))
                self.assertEqual(len(body), 6 + 17 * body[2])
                self.assertEqual(peer.receive()[:2], (0, 37))
                kill(row[2], self.dungeon_actor)

        kill(rows[0][2], self.dungeon_actor ^ 1)
        move(other, gate)
        self.assertEqual(peer.receive(), (1, 48, b'\0\x14'))
        clear(rows)
        move(other, (0, 0))
        self.assertEqual(peer.receive(), (1, 48, b'\0\x12'))
        move(other, gate)
        kind, opcode, body = peer.receive()
        self.assertEqual((kind, opcode, tuple(body[:2]), body[7]), (0, 29, other, 1))
        second = list(struct.iter_unpack('<HBHHBBBB', body[11:11+11*body[10]]))
        self.assertGreater(min(r[2] for r in second), max(r[2] for r in rows))
        peer.send(40, values)
        self.assertEqual(peer.receive(), (0, 30, b''))
        clear(second)
        move(start, back)
        kind, opcode, body = peer.receive()
        self.assertEqual((kind, opcode, tuple(body[:2]), body[7], len(body)), (0, 29, start, 0, 8))
        # 重返已清空的地图也必须重新确认加载，扣料和耐久均不能改写校验中的快照。
        consume = struct.pack('<BBHHII', 0, 1, 2, 73, 3033, 10) + values[:4]
        peer.send(18, consume)
        self.assertEqual(peer.receive(), (1, 18, bytes([0, 23, 0])))
        peer.send(0x33, bytes([9]))
        self.assertEqual(peer.receive(), (1, 0x33, bytes([0, 0x15])))
        peer.send(40, values)
        self.assertEqual(peer.receive(), (0, 30, b''))
        peer.send(18, consume)
        self.assertEqual(peer.receive(), (1, 18, struct.pack('<BBBHI', 1, 0, 1, 73, 10)))
        self.assertEqual(peer.receive()[:2], (0, 14))
        peer.send(0x33, bytes([9]))
        self.assertEqual(peer.receive(), (1, 0x33, bytes([1, 9])))
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            self.assertEqual(db.execute('SELECT used_fatigue,cumulative_fatigue FROM characters').fetchone(), (2, 2))
            self.assertEqual(db.execute('SELECT durability FROM character_items WHERE space=3 AND slot=9').fetchone(), (16,))
            self.assertIsNone(db.execute('SELECT 1 FROM character_items WHERE space=0 AND slot=73').fetchone())

    def test_replay_settlement(self):
        """独立检查掉落拾取、加载值、领主校验、提前提交和重复翻牌。"""
        self.settlement(None, 10)

    def test_common_skill_guild_settlement(self):
        """在加载后切换公会技能等级，通关只按基础经验加成，频道经验保持独立。"""
        self.settlement(None, 10, guild=True)

    def test_return_after_clear(self):
        """收到通关通知后立即退图，尚未翻牌也不得触发虚弱。"""
        self.settlement(None, 10, return_after_clear=True)

    def test_other_channel_settlement(self):
        """格兰之森推荐表包含洛兰，但经验适用范围不包含洛兰。"""
        self.settlement(10, 0)

    def test_final_boss_timeout(self):
        """先杀领主，保留全房普通怪。频道在空闲时补结算，并拒绝过早及迟到的无主报告。"""
        self.settlement(None, 10, boss_first=True)

    def test_avatar_settlement(self):
        """装备装扮时独立核对通知 35 偏移 13、当次经验增量和持久化结果。"""
        self.settlement(None, 10, avatar=True)

    def test_stacked_clear_bonuses(self):
        """同一局穿装扮、带出战宠物并使用秘药，SSS 评分和各项加成独立取整。"""
        self.settlement(None, 10, avatar=True, creature=True, potion=True, top_rank=True)

    def test_inactive_avatar_settlement(self):
        """进图穿戴的装扮结算时已到期，另有一件永久装扮仅放在背包，均不能加经验。"""
        self.settlement(None, 10, expired_avatar=True)

    def test_idle_cards(self):
        """结算后不提交选牌，频道只下发免费牌并在一分钟后自动返回城镇。"""
        self.settlement(None, 10, idle=True)

    def settlement(self, channel, percent, boss_first=False, avatar=False, return_after_clear=False,
                   idle=False, potion=False, guild=False, *, creature=False, expired_avatar=False, top_rank=False):
        """通过同一实际通关路径核对通知 35 的频道经验与奖励席位。"""
        p, values = self.loading_peer(channel=channel, avatar=avatar or expired_avatar, creature=creature,
                                      materials=[(3,7559,1)] if potion else (),
                                      level=18 if return_after_clear else None, last_point=return_after_clear)

        growth_frames = []

        def receive():
            """区分清房后宠物升级的详情和任务通知，以及十八级击杀低级怪时可选的进度帧。"""
            frame = p.receive()
            while creature and frame[:2] in ((0, 102), (0, 103)):
                if frame[1] == 102:
                    level, exp = struct.unpack("<BI", frame[2])
                    self.assertEqual(exp, len(growth_frames) + 1)
                    self.assertGreaterEqual(level, growth_frames[-1] if growth_frames else 1)
                    growth_frames.append(level)
                else:
                    instance, stomach = struct.unpack("<II", frame[2])
                    self.assertGreater(instance, 0)
                    self.assertLess(stomach, 100)
                frame = p.receive()
            if creature and frame[:2] == (0, 2):
                self.assertEqual(frame[2][0], 1)
                self.assertEqual(p.receive()[:2], (0, 21))
                frame = p.receive()
            if return_after_clear and frame[:2] == (0, 37):
                self.assertEqual(frame[2][0], 18)
                frame = p.receive()
            return frame

        _, rows, pos, boss = self.first_room
        steps = ([(0, 0)] if pos[0] else []) + [(0, 1), (0, 2)] + ([boss] if boss[0] else [])
        rooms = len(steps) + 1
        items = Counter()
        currency, _ = session.loading_data(self.root, '加载校验')
        original_gold = currency[0]
        db_path = self.root / 'characters.json'
        p.send(40, values)
        self.assertEqual(receive(), (0, 30, b''))
        if potion:
            # 首房使用一件远古精灵的秘药，后续各房仍用独立的快照校验。
            p.send(47, struct.pack('<HB',3,0)+values[:4])
            self.assertEqual(receive(),(1,47,bytes([1,3,0,0])))
            self.assertEqual(receive()[:2],(0,14))
        p.send(49, bytes(28))
        p.send(74, bytes(2))
        p.send(46, bytes(16))
        self.assertEqual(receive(), (1, 46, b'\0\x15'))
        remaining = set()
        previous_kill, normal_kills, checked = 0, {}, False
        while True:
            for row in rows:
                uid = row[2]
                if boss_first and pos == boss and row[5] != 3:
                    remaining.add(uid)
                    p.send(42, struct.pack('<HH25x', uid, 65535))
                    continue
                # 对照同种、同级、同类型怪物，第二次击杀前加入公会，击杀后再退出。
                key = row[3:6]
                compare = guild and not checked and normal_kills.get(key, 0) >= 5
                if compare:
                    with closing(mysql_database.Session(db_path)) as db, db:
                        db.execute("INSERT INTO guilds(guild_id,name) VALUES(1,'Citris')")
                        db.execute("INSERT INTO guild_state(guild_id,master) SELECT 1,character_id FROM characters")
                        db.execute("INSERT INTO guild_members SELECT character_id,1,1 FROM characters")
                        db.execute("INSERT INTO guild_skills VALUES(1,201,20)")
                death = struct.pack('<HH25x', uid, self.dungeon_actor)
                p.send(42, death)
                kind, opcode, body = receive()
                self.assertEqual((kind, opcode, struct.unpack_from('<H', body)[0]), (0, 38, uid))
                if not return_after_clear:
                    progress = receive()
                    self.assertEqual(progress[:2], (0, 37))
                    if guild:
                        current = struct.unpack_from('<I', progress[2], 1)[0]
                        if compare:
                            base = normal_kills[key]
                            self.assertEqual(current - previous_kill, base + base * 20 // 100)
                            with closing(mysql_database.Session(db_path)) as db, db:
                                db.execute("DELETE FROM guilds WHERE guild_id=1")
                            checked = True
                        normal_kills[key] = current - previous_kill
                        previous_kill = current
                for drop, item, amount, *_ in struct.iter_unpack('<HIIHBHH', body[3:-3]):
                    request = struct.pack('<H14x', drop)
                    p.send(46, request)
                    self.assertEqual(receive(), (1, 46, b'\1'))
                    kind, opcode, picked = receive()
                    self.assertEqual((kind, opcode, picked[:4]), (0, 39, struct.pack('<HH', drop, self.dungeon_actor)))
                    self.assertEqual(receive()[:2], (0, 14))
                    items[item] += amount
                    p.send(46, request)
                    self.assertEqual(receive(), (1, 46, b'\0\x15'))
            if pos == boss:
                break
            dest = steps.pop(0)
            # 洛兰 4 的左门、3 和 8 的下门，以及 11 的右门。
            xy = (48, 233) if dest[0] < pos[0] else (1300, 216) if dest[0] > pos[0] else (560, 348)
            p.send(48, struct.pack('<BBII28x', *dest, *xy))
            kind, opcode, body = receive()
            self.assertEqual((kind, opcode, tuple(body[:2])), (0, 29, dest))
            rows = list(struct.iter_unpack('<HBHHBBBB', body[11:11+11*body[10]]))
            pos = dest
            with closing(mysql_database.Session(db_path)) as db:
                # 46B3E9、45B0EB 以装备数量一、属性和耐久计算，材料采用堆数和有效天数。
                main = db.execute('SELECT slot,item_id,additional,attribute,durability,enchant '
                                  'FROM character_items WHERE space=0 ORDER BY slot')
                bag = [(slot,key,1,attribute,durability) if key in equipment_ids()
                       else (slot,key,count,None,max(0,days))
                       for slot,key,count,attribute,durability,days in main]
            currency[0] = original_gold + items[0]
            checksum = session.DungeonMachine().inventory(currency, [], bag, 0x5566)
            p.send(40, struct.pack('<I', checksum) + values[4:])
            self.assertEqual(receive(), (0, 30, b''))
        uid = next(row[2] for row in rows if row[5] == 3)
        check = struct.pack('<HH', self.dungeon_actor, uid) + values[4:]
        p.send(127, check[:-1] + bytes([check[-1] ^ 1]))
        p.send(49, bytes(28))
        p.send(127, check)
        before = time.monotonic()
        self.assertEqual(receive(), (0, 127, b'\1\1' + struct.pack('<H', uid)))
        if boss_first:
            self.assertGreater(len(remaining), 1)
            # 先在校验成功后正常接收一只敌人的无主死亡，其余留给一秒超时。
            first = remaining.pop()
            p.send(42, struct.pack('<HH25x', first, 65535))
            self.assertEqual(receive()[:2], (0, 38))
            self.assertEqual(receive()[:2], (0, 37))
            pending = set(remaining)
            while pending:
                kind, opcode, body = receive()
                self.assertGreaterEqual(time.monotonic() - before, 0.95)
                self.assertEqual((kind, opcode), (0, 38))
                pending.remove(struct.unpack_from('<H', body)[0])
                if pending:
                    self.assertEqual(receive()[:2], (0, 37))
        self.assertEqual(receive(), (0, 31, b''))
        if return_after_clear:
            p.send(45)
            self.assertEqual([p.receive()[:2] for _ in range(3)], [(0, 23), (0, 24), (0, 3)])
            # 最后一点允许完成整场，已用量封顶，累计量仍按进入的格子增加。
            self.assertEqual(p.receive(), (0, 36, struct.pack('<4H', 156, 156, rooms, 0)))
            with closing(mysql_database.Session(db_path)) as db:
                self.assertEqual(db.execute('SELECT level,stamina FROM character_progress JOIN characters USING(character_id)').fetchone(), (18, 100))
            return
        if boss_first:
            self.assertEqual(p.receive()[:2], (0, 37))
            for obj in remaining:
                p.send(42, struct.pack('<HH25x', obj, self.dungeon_actor))
        p.send(127, check)
        with closing(mysql_database.Session(db_path)) as db:
            previous = db.execute('SELECT experience FROM character_progress').fetchone()[0]
            if creature:
                uid, growth = db.execute(
                    'SELECT i.creature_uid,c.experience FROM character_items i JOIN character_creatures c '
                    'USING(character_id,creature_uid) WHERE i.space=3 AND i.slot=19 AND i.item_id=63003'
                ).fetchone()
                self.assertGreater(uid, 0)
                self.assertEqual(growth, rooms)
                self.assertEqual(len(growth_frames), rooms)
        if expired_avatar:
            # 保留到期的穿戴行，核对命令 49 会重新核验期限，不依赖下次选角或在线清理。
            with closing(mysql_database.Session(db_path)) as db, db:
                self.assertEqual(db.execute(
                    'UPDATE character_items SET expires_at=UNIX_TIMESTAMP() '
                    'WHERE space=3 AND slot=0 AND item_id=39000'
                ).rowcount, 1)
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id) '
                           'SELECT character_id,1,0,39000 FROM characters WHERE name=?', ('加载校验',))
        if guild:
            self.assertTrue(checked)
            with closing(mysql_database.Session(db_path)) as db, db:
                db.execute("INSERT INTO guilds(guild_id,name) VALUES(1,'Citris')")
                db.execute("INSERT INTO guild_state(guild_id,master) SELECT 1,character_id FROM characters")
                db.execute("INSERT INTO guild_members SELECT character_id,1,1 FROM characters")
                db.execute("INSERT INTO guild_skills VALUES(1,201,10)")
        p.send(49, struct.pack('<16xHH8x', 70, 70) if top_rank else bytes(28))
        result, progress, permission = (p.receive() for _ in range(3))
        if progress[2][0] > 1:
            # 地下城过滤街道身份帧，升级时单独发送详细属性。
            self.assertEqual((permission[:2],permission[2][0]),((0,2),1))
            permission=p.receive()
        self.assertEqual([f[:2] for f in (result, progress, permission)], [(0, 34), (0, 37), (0, 5)])
        kind, opcode, reward = p.receive()
        self.assertEqual((kind, opcode), (0, 35))
        base = struct.unpack_from('<I', reward, 1)[0]
        self.assertGreater(base, 0)
        if top_rank:
            self.assertEqual((result[2][0], result[2][6]), (99, 100))
        rank_gain = base * 30 // 100 if top_rank else 0
        channel_gain = max(1, base * percent // 100) if percent else 0
        avatar_gain = max(1, base * 2 // 100) if avatar else 0
        pet_gain = max(1, base * 5 // 100) if creature else 0
        item_gain = base if potion else 0
        # 35 的 46 字节固定头，装扮在偏移 13，秘药在 22，频道在 34，出战宠物在 42。
        self.assertEqual(struct.unpack_from('<4IB7I', reward, 1),
                         (base, rank_gain, 0, avatar_gain, 0, 0, item_gain, 0, 0, channel_gain, 0, pet_gain))
        total = previous + base + rank_gain + channel_gain + avatar_gain + pet_gain + item_gain
        if guild:
            total += base * 10 // 100
        self.assertEqual(struct.unpack_from('<I', progress[2], 1)[0], total)
        with closing(mysql_database.Session(db_path)) as db:
            self.assertEqual(db.execute('SELECT experience FROM character_progress').fetchone()[0], total)
        # 通知 35 第一项金币，第二项可选装备，校验装备品级种子原样入库。
        count, item, gold = struct.unpack_from('<BII', reward, 47)
        self.assertIn(count, (1, 2))
        self.assertEqual(item, 0)
        if count == 2:
            equipment, seed = struct.unpack_from('<II', reward, 56)
            self.assertGreater(equipment, 0)
            self.assertLess(seed, 1 << 31)
            items[equipment] = items.get(equipment, 0) + seed
        self.assertEqual(len(reward), 47 + 4 + 8 * count + 16)
        p.send(49, bytes(28))
        p.send(72)
        self.assertEqual(p.receive(), (1, 72, bytes([1])))
        p.send(73)
        self.assertEqual(p.receive(), (1, 73, struct.pack('<B4H', 1, 1, 65535, 65535, 65535)))
        if idle:
            p.sock.settimeout(75)
            start = time.monotonic()
        else:
            p.send(74, bytes(2))
        card = p.receive()
        self.assertEqual(card[:2], (1, 74))
        for _ in range(count):
            self.assertEqual(p.receive()[:2], (0, 14))
        if idle:
            self.assertGreaterEqual(time.monotonic() - start, 3.8)
            self.assertEqual(card[2], bytes([1, 0, 255, 0] + [255, 255, 0] * 3))
            self.assertEqual(p.receive(), (1, 75, bytes([1, 1, 2])))
            self.assertGreaterEqual(time.monotonic() - start, 63.8)
            self.assertEqual([p.receive()[:2] for _ in range(3)], [(0, 23), (0, 24), (0, 3)])
            return
        p.send(74, bytes(2))
        self.assertEqual(p.receive(), card)
        p.send(46, bytes(16))
        self.assertEqual(p.receive(), (1, 46, b'\0\x15'))
        with closing(mysql_database.Session(db_path)) as db:
            # 重复报告分数和翻牌后，通关经验仍只入账一次。
            self.assertEqual(db.execute('SELECT experience FROM character_progress').fetchone()[0], total)
            self.assertEqual(db.execute('SELECT gold FROM character_progress').fetchone()[0],
                             original_gold + items.pop(0, 0) + gold)
            self.assertEqual(dict(db.execute('SELECT item_id,sum(additional) FROM character_items WHERE space=0 GROUP BY item_id')), items)

    def test_goblin_walk(self):
        """洛兰首房走进视野后松键，重复同毫秒更新，检查一整轮步行动画。"""
        self.play(1, walk_only=True)

    def check_goblin_walk(self, client):
        """接近后交替长短帧与同毫秒重绘。核对同一只怪物每次采样的帧号和行走方向。"""
        uid = None
        frames = []
        elapsed = 0
        y_sign = 0
        turn = 0
        crossed = None
        cadence = (1, 33, 2, 17, 7, 16, 1, 50)
        for tick in range(300):
            interval = 32 if uid is None else cadence[tick % len(cadence)]
            # 完成第四帧时怪物已走入镜头，实际渲染两次以核对同一时刻的主体像素。
            capture = elapsed < 4 * 333 <= elapsed + interval
            for ms in (interval, 0):
                step = dict(ms=ms, keys={'ArrowLeft': uid is None})
                if capture:
                    step['screenshot'] = str(self.root / f'walk-{ms}.png')
                client.stdin.write(json.dumps(step) + '\n')
                client.stdin.flush()
                snapshot = json.loads(client.stdout.readline())
                monsters = snapshot['battle']['monsters']
                if uid is None and ms:
                    uid = next((m['uid'] for m in monsters
                                if m['index'] == 1 and m['state'] == 'Moving'), None)
                elif ms:
                    elapsed += ms
                if uid is None:
                    continue
                m = next(m for m in monsters if m['uid'] == uid)
                state = m['state'], m['frame'], m['position']
                if ms:
                    if elapsed:
                        x0, y0 = first[2][:2]
                        x, y = m['position'][:2]
                        tx, ty = snapshot['position'][:2]
                        self.assertLessEqual(abs(x - tx), abs(x0 - tx))
                        self.assertLessEqual(abs(x - x0), math.ceil(ms * 42.9 / 1000))
                        self.assertLessEqual(abs(y - y0), math.ceil(ms * 28.5 / 1000))
                        # X 持续追近。斜行的 Y 可越过目标行，501948 到期前仍保持原方向。
                        if y != y0:
                            sign = 1 if y > y0 else -1
                            if sign != y_sign:
                                self.assertGreater((ty - y0) * sign, 0)
                                if y_sign:
                                    # 方向变化与首个整数坐标变化相差至多一个像素和一个采样间隔。
                                    self.assertGreaterEqual(elapsed - turn + max(cadence)
                                                            + math.ceil(1000 / 28.5), 400)
                                turn, y_sign, crossed = elapsed, sign, None
                            if (y - ty) * sign > 0:
                                if crossed is None:
                                    self.assertLessEqual((y0 - ty) * sign, 0)
                                    crossed = elapsed
                                # D2A768 模式 5、7 的移动时长上限。禁止背离目标一直走。
                                self.assertLessEqual(elapsed - crossed, 599)
                                self.assertLessEqual(abs(y - ty), math.ceil(599 * 28.5 / 1000))
                    first = state
                    continue
                self.assertEqual(state, first)
                self.assertEqual(m['state'], 'Moving')
                self.assertEqual(m['frame'], elapsed // 333 % 6)
                if capture:
                    x, y, z = m['position']
                    cx, cy = session.camera(snapshot)
                    x, y = x - cx + INSET, y - z + 120 - cy
                    width, height, before = session.png(self.root / f'walk-{interval}.png')
                    self.assertEqual((width, height), SIZE)
                    _, _, after = session.png(self.root / 'walk-0.png')
                    self.assertTrue(0 <= x < width and 0 <= y < height)
                    left, right = max(0, x - 20) * 3, min(width, x + 20) * 3
                    for row in range(max(0, y - 50), y):
                        self.assertEqual(before[row][left:right], after[row][left:right])
                if not frames or frames[-1] != m['frame']:
                    frames.append(m['frame'])
                if len(frames) == 7:
                    self.assertEqual(frames, [0, 1, 2, 3, 4, 5, 0])
                    self.assertLess(elapsed - 6 * 333, interval)
                    return
        self.fail(f'洛兰普通哥布林未完成步行循环，uid={uid}，帧序列={frames}')

    def test_ridge_upper_slash(self):
        """正式山脊首房装备无影剑，确认上挑和追加段同时命中后，存活的怪物离地再落地。"""
        # MAP 5601 的第二名战士在右门左侧 106、上方 25，门图块合入后再向左修正 12 像素。
        source = session.Archive.open(session.PVF).read('map/charnakridge/s5601.map').decode('cp949')
        gx, gy = session.numbers(source, 'pathgate pos', 8)[2:4]
        spawn = list(map(int, session.block(source, 'monster').split()[13:16]))
        self.assertEqual(spawn, [gx - 106, gy - 25, 0])
        resolved = [spawn[0] - 12, spawn[1], spawn[2]]
        self.create()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.execute('REPLACE INTO character_area SELECT character_id,5,0,100,200,4 FROM characters')
            db.execute('REPLACE INTO character_items(character_id,space,slot,item_id,durability) '
                       'SELECT character_id,3,9,27098,35 FROM characters')
        actions = [dict(type='wait_server'), dict(type='key', key='Enter'), dict(type='wait_server'),
                   *town.enter_street()]
        for direction, ms in [('Down', 480), ('Left', 550), ('Up', 470), ('Left', 3930),
                              ('Up', 600), ('Left', 1350), ('Left', 3900)]:
            actions += [*town.walk(direction, ms), dict(type='tick', milliseconds=2100)]
        actions += [dict(type='click', control='worldmap-dungeon-0'), dict(type='click', control='worldmap-start'),
                    dict(type='wait_server'), dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                    dict(type='tick', milliseconds=2400), dict(type='stream_inputs')]
        events = self.root / 'events.json'
        events.write_text(json.dumps(actions), encoding='utf8')
        command = [characters.CLIENT, '--characters', '--account', 'test', '--server',
                   f'{self.address[0]}:{self.address[1]}', '--events', events, '--inspect']
        with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                              encoding='utf8', cwd=characters.ROOT,
                              env=dict(os.environ, DNF_PASSWORD=characters.FIXTURE_PASSWORD,
                                       DNF_CONFIG_DIR=str(self.root))) as client:
            try:
                held, keys, peaks = [], {}, {}
                down_frames = {}
                gate_uid = None
                gate_moved = False
                rest = 0
                for i in range(420):
                    keys = {k: k in held for k in set(held) | set(keys)}
                    client.stdin.write(json.dumps(dict(ms=32, keys=keys)) + '\n')
                    client.stdin.flush()
                    r = json.loads(client.stdout.readline())
                    if not i:
                        self.assertEqual(r['map_index'], 5601)
                        self.assertIn(27098, [e['item'] for e in r['appearance']])
                    held = []
                    monsters = r['battle']['monsters']
                    if not i:
                        for gate in r['gates']:
                            if gate['object'] in (604, 605):
                                self.assertEqual(gate['position'], [gx, gy])
                                gate_uid = monsters[1]['uid']
                                self.assertEqual(monsters[1]['position'], resolved)
                    if gate_uid is not None:
                        gate_moved |= any(m['uid'] == gate_uid and m['position'][0] < resolved[0] for m in monsters)
                    if peaks:
                        for m in monsters:
                            uid, z = m['uid'], m['position'][2]
                            if uid in peaks:
                                self.assertGreater(m['hp'], 0)
                                if m['state'] == 'Damage':
                                    # 7BDBA4 → 866820 写入 2 2 2 3 3，反弹应从 2 进入 3。
                                    frames = down_frames.setdefault(uid, [])
                                    if not frames or frames[-1] != m['frame']:
                                        frames.append(m['frame'])
                                if peaks[uid] and not z and m['state'] == 'Damage' and m['frame'] == 3:
                                    self.assertEqual(down_frames[uid], [0, 1, 2, 3])
                                    del peaks[uid]
                                else:
                                    peaks[uid] = max(z, peaks[uid])
                        if not peaks:
                            if gate_uid is not None:
                                self.assertTrue(gate_moved)
                            break
                        continue
                    struck = [m for m in monsters if 0 < m['hp'] < m['max_hp']]
                    if struck:
                        self.assertTrue(r['z_cooling'])
                        self.assertGreater(r['combo'][0], len(struck))
                        peaks = {m['uid']: m['position'][2] for m in struck}
                        down_frames = {m['uid']: [m['frame']] for m in struck if m['state'] == 'Damage'}
                        continue
                    if r['phase'] != 'Ready':
                        continue
                    x, y, _ = r['position']
                    target = min(monsters, key=lambda m: math.dist(m['position'][:2], (x, y)))
                    tx, ty, _ = target['position']
                    dx, dy = tx - x, ty - y
                    if abs(dx) < 93 and abs(dy) < 16 and r['facing'] == ('Left' if dx < 0 else 'Right'):
                        rest += 1
                        if rest >= 12 and i % 2 == 0:
                            held = ['KeyS']
                    else:
                        rest = 0
                        held = walk(dx, dy)
                else:
                    self.fail(f'山脊上挑未完成浮空和落地，未落地目标及最高点 {peaks}')
                client.communicate('null\n', timeout=30)
                self.assertEqual(client.returncode, 0)
            except BaseException:
                client.kill()
                client.wait(timeout=10)
                raise

    def test_single_hit_recovery(self):
        """洛兰单击后松键，跟踪同一只存活的哥布林，直到它自主移动或反击。"""
        self.play(1, recovery_only=True)

    def test_lorien(self):
        """一级鬼剑士在洛兰从首房打到投掷兵，完成免费翻牌与经验持久化。"""
        self.play(1)

    def test_lorien_inside(self):
        """洛兰深处的牛头兵、普通怪与领主使用同一套通关流程。"""
        self.play(2)

    def play(self, index, recovery_only=False, walk_only=False):
        """按实际怪物、角色位置和门区驱动回放，检查角色死亡、领主检查、奖励及重新登录。"""
        self.create()
        db_path = self.root / 'characters.json'
        actions = session.gate_events()
        if index == 2:
            with closing(mysql_database.Session(db_path)) as db, db:
                db.execute('UPDATE characters SET level=2')
            actions.append(dict(type='click', control='worldmap-dungeon-1'))
        actions += [dict(type='click', control='worldmap-start'), dict(type='wait_server'),
                    dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                    dict(type='tick', milliseconds=2400), dict(type='stream_inputs'), *session.return_to_selection()]
        # 同一连接再次选角，检查真实城镇门是否只在洛兰深处通关后放行。
        actions += [dict(type='checkpoint', name='returned'), dict(type='key', key='Enter'),
                    dict(type='wait_server'), *town.enter_street(), *town.walk('Down', 600),
                    *town.walk('Left', 3460), dict(type='tick', milliseconds=town.STREET_WAIT)]
        if recovery_only or walk_only:
            actions = actions[:actions.index(dict(type='stream_inputs')) + 1]
        events = self.root / 'events.json'
        events.write_text(json.dumps(actions), encoding='utf8')
        command = [str(characters.CLIENT), '--characters', '--account', 'test', '--server',
                   f'{self.address[0]}:{self.address[1]}', '--events', str(events), '--inspect']
        with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                              encoding='utf8', cwd=characters.ROOT,
                              env=dict(os.environ, DNF_PASSWORD=characters.FIXTURE_PASSWORD)) as client:
            try:
                if walk_only:
                    self.check_goblin_walk(client)
                else:
                    self.fight(client, index, recovery_only=recovery_only)
                    if not recovery_only:
                        # 领取回执早于牌面淡出，等右上角操作面板出现再通过系统菜单回城。
                        for _ in range(100):
                            client.stdin.write(json.dumps(dict(ms=160)) + '\n')
                            client.stdin.flush()
                            if json.loads(client.stdout.readline())['battle']['result_stage'] == 'finished':
                                break
                        else:
                            self.fail('翻牌结束后未进入 EPLP')
                output, _ = client.communicate('null\n', timeout=15)
                self.assertEqual(client.returncode, 0)
                if recovery_only or walk_only:
                    return
                final = json.loads(output)
                returned = final['checkpoints']['returned']
                self.assertEqual(returned['flow']['page'], 'select')
                self.assertIsNone(returned['dungeon'])
                self.assertEqual(final['town']['entry']['town'], 2 if index == 2 else 1)
                if index == 1:
                    self.assertEqual(final['game_ui']['npc_dialog']['tutorial'], 19)
            except BaseException:
                client.kill()
                client.wait(timeout=10)
                raise
        with closing(mysql_database.Session(db_path)) as db:
            exp, gold = db.execute('SELECT experience,gold FROM character_progress').fetchone()
            self.assertGreaterEqual(gold, self.reward[2])
            self.assertGreater(exp, self.reward[0])
            self.assertEqual(db.execute('SELECT dungeon_id,difficulty FROM dungeon_permissions').fetchall(), [(index, 1)])
        peer = self.peer()
        peer.roster()
        peer.send(4, b'\0')
        self.assertEqual(peer.receive()[:2], (1, 4))
        peer.read_player_sync()
        self.assertEqual(peer.receive(), (0, 5, struct.pack('<HHB', 1, index, 1)))

    def fight(self, client, index, pair=None, recovery_only=False, *, frame_limit=4500):
        """从上一帧读取场景，下一帧仅交给客户端键盘和时间。"""
        keys, seen, rooms = {}, set(), set()
        path, goal, current = [], None, None
        trace = []
        gauges = set()
        impact = False
        commands = set()
        pieces, fading, rest, wait_again = set(), False, False, False
        confirmed_alpha = {}
        idle_frames = piece_frames = 0
        # 洛兰第一只存活且受击的哥布林。只按一次普通攻击后松键，防止连段掩盖硬直卡死。
        check_recovery = recovery_only
        driver = None
        struck, reactions = None, []
        samples = []
        held = []
        grid = None
        clicked = False
        samples_taken = set()
        for i in range(frame_limit):
            keys = {k: k in held for k in set(held) | set(keys)}
            step = dict(ms=32, keys=keys, passable=grid is None)
            if i and b.get('reward'):
                step['ms'] = 160
            if i and pair is None and isinstance(index, int):
                stage = b.get('result_stage')
                timing = b.get('finale_ms', 0)
                sample = None
                if 0 < timing < 3200:
                    sample = next((f'finale-{t}' for t in (32, 1600, 2380, 2800)
                                   if timing >= t and f'finale-{t}' not in samples_taken), None)
                if (stage == 'score' and b['result_ms'] >= 6600 * 4 // 5
                        or stage == 'rank' and b['result_ms'] >= 8200 * 4 // 5
                        or stage == 'experience' and b['result_ms'] >= 10600 * 4 // 5 or stage in ('deal','cards')):
                    sample = stage
                if sample and sample not in samples_taken:
                    samples_taken.add(sample)
                    step['screenshot'] = str(self.root / f'{sample}-{index}.png')
                elif stage == 'cards' and index == 1 and not clicked:
                    step['click'] = [396, 150]
                    clicked = True
            if i == 30 or impact and not (self.root / "impact.png").exists():
                step['screenshot'] = str(self.root / ('impact.png' if impact and i != 30 else 'battle.png'))
            if i and pair is None and b['pieces']:
                piece_frames += 1
                # 留出命中闪光的时间，取尸块已散开的帧。
                if piece_frames == 8:
                    step['screenshot'] = str(self.root / 'death.png')
            if pair is None and idle_frames >= 60 and samples and not (self.root / 'rest.png').exists():
                step['screenshot'] = str(self.root / 'rest.png')
            if check_recovery and pair is None and len(reactions) in (1, 30):
                step['screenshot'] = str(self.root / f'monster-recovery-{len(reactions)}.png')
            # 渲染下一帧时目标可能切换，按回读时的类型为截图命名。
            capture = i and pair is None and b['gauge'] and b['gauge']['kind'] not in gauges and 'screenshot' not in step
            if capture:
                pending = self.root / f'capture-{i}.png'
                step['screenshot'] = str(pending)
            if pair is None:
                client.stdin.write(json.dumps(step) + '\n')
                client.stdin.flush()
                line = client.stdout.readline()
                self.assertTrue(line, trace[-5:])
                r = json.loads(line)
                if 'screenshot' in step:
                    check_frame(step['screenshot'])
            else:
                r = pair(step)
            b = r['battle']
            if gauge := b['gauge']:
                if capture and gauge['kind'] not in gauges:
                    pending.rename(self.root / f"hp-{index}-{gauge['kind']}.png")
                    gauges.add(gauge['kind'])
                target = next(m for m in b['monsters'] if m['identity'] == gauge['identity'])
                for key in ('hp', 'max_hp', 'kind'):
                    self.assertEqual(gauge[key], target[key])
                self.assertTrue(gauge['label'].startswith(f"Lv{target['level']} "))
                self.assertEqual(gauge['current'], gauge['total'] * target['hp'] // target['max_hp'])
                self.assertEqual(gauge['dead'], target['hp'] == 0)
                if target['index'] == 1 and target['level'] == 1 and target['kind'] == 0:
                    self.assertEqual(target['max_hp'], 44)
                    if index == 1:
                        self.assertEqual(gauge['total'], 140)
            impact |= b['impacts'] > 0
            commands.update(o['state'] for o in b['monsters'])
            if r['phase'] != 'Ready':
                held = []
                grid = None
                time.sleep(.01)
                continue
            if current != r['start']['position']:
                current = r['start']['position']
                grid, path, goal = None, [], None
                rooms.add(tuple(current))
                ids = {m['uid'] for m in b['monsters']}
                self.assertFalse(ids & seen)
                seen.update(ids)
            # 组队从队员切回队长输入时，两人站在不同位置，重新规划到门区的路线。
            if driver != r['controller']:
                driver = r['controller']
                path, goal = [], None
            grid = r.get('passable', grid)
            x, y, _ = r['position']
            alive = [o for o in b['monsters'] if o['hostile'] and o['hp'] > 0]
            self.assertEqual(b['open'], all(m['confirmed'] for m in b['monsters'] if m['hostile']))
            # 从正式客户端读回动作、各图层的透明度及已创建的 PTL 子图，不能只检查 HP。
            fading |= any(0 < m['alpha'] < 255 for m in b['monsters'] if not m['hp'])
            for name, frame, _ in b['pieces']:
                self.assertIn(frame, range(4))
                pieces.add(name.lower())
            if isinstance(index, int) and pair is None:
                # 终幕慢放只影响战斗时钟，频道 38 可能先于 50E979 到达。
                # 已确认的主体只能继续淡出，不能重新出现，更不能留到结算。
                for m in b['monsters']:
                    if not m['confirmed']:
                        continue
                    self.assertEqual(m['hp'], 0, m)
                    alpha = m['alpha'] if m['visible'] else 0
                    self.assertLessEqual(alpha, confirmed_alpha.get(m['uid'], 255), m)
                    confirmed_alpha[m['uid']] = alpha
                    if m['visible']:
                        self.assertEqual(m['state'], 'Down', m)
                        self.assertGreater(alpha, 0, m)
                        self.assertTrue(0 < b['finale_ms'] < 3850, m)
                        self.assertIn(b['result_stage'], (None, 'waiting'), m)
                if not alive and len(rooms) == 1 and b['open'] and idle_frames < 110:
                    idle_frames += 1
                    held = []
                    if (r['motion'] or '').lower().endswith('/rest.ani'):
                        rest = True
                        samples.append([i, r['motion'], r['frame'], len(b['pieces'])])
                    continue
                if alive and len(rooms) == 2 and not wait_again and idle_frames < 140:
                    idle_frames += 1
                    held = []
                    if (r['motion'] or '').lower().endswith('/stay.ani'):
                        wait_again = True
                    continue
            if check_recovery:
                if struck is None:
                    struck = next((m['uid'] for m in alive if m['state'].startswith('Knockback(')), None)
                if struck is not None:
                    target = next(m for m in alive if m['uid'] == struck)
                    reactions.append([i, target['state'], target['frame'], target['hp'], target['position']])
                    held = []
                    if len(reactions) < 60:
                        continue
                    name = 'monster-recovery' if pair is None else f'monster-recovery-{index}'
                    report = characters.ROOT / f'artifacts/dungeon/{name}.json'
                    report.parent.mkdir(exist_ok=True, parents=True)
                    report.write_text(json.dumps(reactions), 'utf8')
                    for picture in self.root.glob('monster-recovery-*.png'):
                        (report.parent / picture.name).write_bytes(picture.read_bytes())
                    self.assertEqual(len({v[3] for v in reactions}), 1, reactions[:12])
                    self.assertTrue(any(v[1] == 'Moving' or v[1].startswith('Attack(') for v in reactions),
                                    (reactions[0], reactions[-1]))
                    self.assertGreater(reactions[0][3], 0)
                    self.assertGreater(len({v[4][0] for v in reactions if v[1].startswith('Knockback(')}), 1)
                    return
            state = (r['map_index'], len(alive), r['hp'], b['clear'], b['claimed'])
            if not trace or state != trace[-1][1] or i % 100 == 0:
                trace.append((i, state, (x, y), r['state'], [(m['index'], m['hp'], m['position']) for m in alive]))
            self.assertGreater(r['hp'], 0, trace[-4:])
            if b['claimed']:
                self.assertTrue(b['clear'] and b['open'] and b['result'] and b['reward'])
                self.assertFalse(check_recovery, '未触发存活怪物的单次受击检查')
                self.assertTrue(impact)
                if pair is None and isinstance(index, int):
                    self.assertTrue({0, 3} <= gauges, gauges)
                self.assertIn('Moving', commands)
                self.assertTrue(any(state.startswith('Attack(') for state in commands))
                self.assertIn(3, [m['kind'] for m in b['monsters']])
                self.assertEqual(current, r['boss'])
                self.assertGreater(len(rooms), 1)
                self.reward = b['reward']
                if pair is None and isinstance(index, int):
                    self.assertTrue({'score', 'rank', 'experience', 'cards', 'finale-32', 'finale-1600'} <= samples_taken, samples_taken)
                    self.assertEqual(b['owners'], [255, 255, 0, 255] if index == 1 else [0, 255, 255, 255])
                step = dict(ms=640, screenshot=str(self.root / 'clear.png'), keys={k:False for k in keys})
                client.stdin.write(json.dumps(step) + '\n')
                client.stdin.flush()
                self.assertEqual(json.loads(client.stdout.readline())['battle']['reward'], self.reward)
                break
            held = []
            if grid is None or b['moving'] or r['phase'] != 'Ready' or not alive and not b['open'] or b['clear']:
                time.sleep(.01)
                continue
            if alive:
                a = min(alive, key=lambda o: math.dist((x, y), o['position'][:2]))
                tx, ty, _ = a['position']
                dx, dy = tx - x, ty - y
                # 远处同一行的敌人起手时沿斜线接近，避免排队吃投掷物。只改变按键，不改属性或判定。
                incoming = any(abs(x - m['position'][0]) > 96 and abs(y - m['position'][1]) < 28
                               and m['state'].startswith('Attack') and m['frame'] < 4 for m in alive)
                # 洛兰深处的远程怪较密集，在远处起手时跳过投掷物，落地前用空中攻击。
                if index == 2 and incoming and abs(dx) > 85 and r['state'] == 'Standing' and i % 2:
                    held = ['KeyC', 'ArrowLeft' if dx < 0 else 'ArrowRight']
                    continue
                if index == 2 and r['position'][2] > 10:
                    held = ['ArrowLeft' if dx < 0 else 'ArrowRight']
                    if abs(dx) < 110 and i % 2:
                        held.append('KeyX')
                    continue
                if incoming and abs(dx) > 86 and abs(dy) <= 32:
                    held = ['ArrowLeft' if dx < 0 else 'ArrowRight', 'ArrowUp' if y > 285 else 'ArrowDown']
                    goal = None
                    continue
                if abs(dx) > 84 or abs(dy) > 32:
                    if goal is None or math.dist(goal, (tx, ty)) > 64:
                        goal = tx, ty
                        path = route(grid, (x, y), goal)
                        # 狭窄拐角加一圈余量后可能无法接近目标。原始样本本身已检查角色脚底尺寸。
                        if abs(path[0][0] - tx) > 84 or abs(path[0][1] - ty) > 32:
                            path = route(grid, (x, y), goal, margin=False)
                    while path and math.dist(path[-1], (x, y)) <= 10:
                        path.pop()
                    if path:
                        ax, ay = path[-1]
                        held = walk(ax - x, ay - y)
                        continue
                goal = None
                if abs(dy) > 5:
                    held.append('ArrowUp' if dy < 0 else 'ArrowDown')
                face = 'Left' if dx < 0 else 'Right'
                if abs(dx) > 25 or r['facing'] != face:
                    held.append('Arrow' + face)
                # 怪物会后退、起身并反击。重新对齐朝向，在进入攻击距离时用鬼斩或上挑起手。
                if abs(dy) <= 13 and abs(dx) <= 91 and r['facing'] == face:
                    # 洛兰深处敌人密集，迎面进入攻击范围时提前挥剑，避免走到重叠后再起手。
                    if index == 2 and i % 2 == 0 and abs(dx) <= 64:
                        held.append('KeyZ' if not r['z_cooling'] and abs(dx) <= 52 and i % 6 == 4 else 'KeyX')
                    elif not check_recovery and i % 6 == 1 and a['position'][2] < 55:
                        held.append('KeyA')
                    elif abs(dx) <= 55 and i % 2 == 0 and a['position'][2] < 85:
                        held.append('KeyZ' if not check_recovery and not r['z_cooling'] and abs(dx) < 50 and i % 6 == 4 else 'KeyX')
            else:
                gate = min((g for g in r['gates'] if g['destination'] is not None),
                           key=lambda g: (tuple(g['destination']) in rooms,
                                          math.dist(g['destination'], r['boss']), -g['destination'][1]))
                tx, ty = gate['position']
                if b["locked"]:
                    # 清场时可能还站在上一道门里。先离开脚下的门，再朝通往领主的出口寻路。
                    entrance = min((g for g in r['gates'] if g['destination'] is not None),
                                   key=lambda g: math.dist(g['position'], (x, y)))
                    held = [{'Left':'ArrowRight','Right':'ArrowLeft','Down':'ArrowUp','Up':'ArrowDown'}[entrance['direction']]]
                    goal = None
                    continue
                tx += {'Left': 50, 'Right': -50}.get(gate['direction'], 0)
                if goal != (tx, ty) or path and math.dist(path[-1], (x, y)) > 60:
                    goal = tx, ty
                    path = route(grid, (x, y), goal)
                while path and math.dist(path[-1], (x, y)) <= 10:
                    path.pop()
                target = path[-1] if path else goal
                held = walk(target[0] - x, target[1] - y)
                if not path or not held:
                    held = ['Arrow' + gate['direction']]
        else:
            self.fail(str(([(v[0],v[1][0]) for v in trace[1:] if v[1][1]==0][:12],trace[-3:], goal, path[-4:], r['gates'],b["moving"],b["locked"],r["phase"])))
        folder = characters.ROOT / 'artifacts/dungeon'
        folder.mkdir(exist_ok=True, parents=True)
        if isinstance(index, int) and pair is None:
            for sample in samples_taken:
                picture = self.root / f'{sample}-{index}.png'
                (folder / picture.name).write_bytes(picture.read_bytes())
            for picture in self.root.glob('hp-*.png'):
                (folder / picture.name).write_bytes(picture.read_bytes())
            self.assertTrue(rest and wait_again, (rest, wait_again, samples[:3]))
            self.assertGreater(len({row[2] for row in samples}), 1, samples[:5])
            self.assertEqual(samples[-1][-1], 0)
            self.assertTrue(fading)
            self.assertIn('monster/common/m0001.img' if index == 1 else 'monster/common/m0009.img', pieces)
            (folder / f'death-{index}.png').write_bytes((self.root / 'death.png').read_bytes())
            (folder / f'rest-{index}.png').write_bytes((self.root / 'rest.png').read_bytes())
            (folder / f'rest-{index}.json').write_text(json.dumps(samples), 'utf8')
        for name in ('clear', 'battle', 'impact'):
            (folder / f'{name}-{index}.png').write_bytes((self.root / f'{name}.png').read_bytes())
        (folder / f'clear-{index}.json').write_text(json.dumps(dict(trace=trace, final=r), indent=2), 'utf8')
