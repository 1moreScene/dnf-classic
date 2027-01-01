"""用独立频道收发和两个离屏正式客户端验证城镇组队、选图、加载与对等动作。"""
from viewport import INSET, WIDTH, camera_x, check_frame
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import json
import os
import re
import socket
import mysql_database
import struct
import subprocess
import unittest

import test_characters as characters
from reference_dungeon_exe import DungeonMachine, loading_data
from test_dungeon_session import gate_events, map_span
import test_town_presence as town
from test_town_presence import position


def gate_pointer(x):
    """将洛兰门口两位角色的躯干位置从世界坐标换到居中街道的指针坐标。"""
    left = camera_x(0, map_span('map/elvengard/d_elvengard.map'))
    return dict(type='pointer', x=x-left-INSET, y=320)


def seats(leader, *members):
    """按四个原座位生成独立通知，空位必须为三个 FF。"""
    rows = [struct.pack('<HB', m.actor, 1) if m else b'\xff'*3 for m in members]
    return b''.join(rows).ljust(12, b'\xff') + bytes([leader])


class PartyTests(unittest.TestCase):
    """每次使用隔离数据库、证书、随机端口，独立账号分别持有一条连接。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    select = town.TownPresence.select

    def player(self, name, enter=True, job=0, *, avatar=False, title=None):
        """注册、登录、建角，记录服务端实际分配的 ActorId。"""
        account = 'test' + str(len(self.peers))
        body = bytes(2) + characters.wire_string(account) + characters.wire_string(characters.FIXTURE_PASSWORD)
        client = self.peer(False)
        client.send(0)
        client.send(0xffff, body)
        self.assertEqual(client.receive(), (1, 0xffff, b'\1'))
        client.close()
        p = self.peer(False)
        p.send(0)
        p.send(1, body)
        self.assertEqual(p.receive()[2][0], 1)
        p.roster()
        self.assertEqual(p.create(name, job)[0], b'\1')
        if title is not None:
            with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
                db.execute('UPDATE characters SET level=55 WHERE name=?', (name,))
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id) '
                           'SELECT character_id,3,10,? FROM characters WHERE name=?', (title, name))
        if avatar:
            with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id) '
                           'SELECT character_id,3,0,39000 FROM characters WHERE name=?', (name,))
        if not enter:
            p.close()
            return account
        self.select(p, 0)
        return p

    def read(self, p, opcode, kind=0):
        """不跳过任何组队或应答包，忽略与本次断言无关的街道增量和资料。"""
        while True:
            k, op, body = p.receive()
            if (k, op) == (kind, opcode):
                return body
            self.assertEqual(k, 0)
            self.assertIn(op, (2, 3, 6, 22, 23, 24, 25))

    def command(self, p, opcode, body=b'', expect=b'\1'):
        """核验当前命令回包，避免将另一玩家的广播误认作应答。"""
        p.send(opcode, body)
        self.assertEqual(self.read(p, opcode, 1), expect)

    def invite(self, a, b, leader=None):
        """请求目标是队员时，实际收到通知 7 和作答的必须是该队队长。"""
        recipient = leader or b
        self.command(a, 10, struct.pack('<HBI', b.actor, 0, 7))
        self.assertEqual(self.read(recipient, 7), struct.pack('<HBIHH', a.actor, 0, 7, 156, 100))
        self.command(recipient, 11, struct.pack('<HBI', a.actor, 0, 0), struct.pack('<BHB', 1, a.actor, 0))
        self.assertEqual(self.read(a, 8), struct.pack('<HBI', recipient.actor, 0, a.actor))

    def update(self, clients, mode, data):
        """核验通知九的 Citris 标题、席位和队长字段，无自定义标题长度前缀。"""
        for p in clients:
            self.assertEqual(self.read(p, 9), struct.pack('<HHB', 1, 1, mode) + data)

    def test_inspection(self):
        """查询允许同频道非队友，离线目标无应答，双方连接和各自 USERINFO 不串线。"""
        a = self.player('查阅者')
        b = self.player('被查阅者', avatar=True)
        a.send(8, struct.pack('<HB', 0xffff, 3))
        for viewer, target, avatar in [(a, b, True), (b, a, False)]:
            viewer.send(8, struct.pack('<HB', target.actor, 3))
            body = self.read(viewer, 2)
            self.assertEqual(struct.unpack_from('<BHH', body), (3, 1, target.actor))
            self.assertEqual(body[-33:], bytes(33))
            pos = 13 + struct.unpack_from('<I', body, 9)[0]
            count = body[pos]
            pos += 1
            items = {}
            for _ in range(count):
                slot, item = struct.unpack_from('<BI', body, pos)
                items[slot] = item
                pos += 23
                if slot < 9:
                    pos += 4 + struct.unpack_from('<I', body, pos)[0]
            self.assertEqual(items.get(0), 39000 if avatar else None)
            self.assertEqual(len(body), pos + 1 + 2 * body[pos] + 4 + 33)
        self.invite(a, b)

    def test_inspection_refresh_and_channel(self):
        """跨频道不能查阅。换下装扮后重查，同频道返回值应逐字节匹配新穿戴。"""
        a = self.player('查看装备')
        b = self.player('变更装备', avatar=True)
        c = self.peer()
        c.change_channel(10)
        c.roster()
        self.assertEqual(c.create('异频道')[0], b'\1')
        self.select(c, 0)
        a.send(8, struct.pack('<HB', c.actor, 3))
        a.send(8, struct.pack('<HB', b.actor, 3))
        before = self.read(a, 2)
        self.assertEqual(struct.unpack_from('<BHH', before), (3, 1, b.actor))
        b.send(19, struct.pack('<BHIIBHII', 1, 4, 0, 1, 3, 0, 39000, 0))
        self.assertEqual(b.receive(), (1, 19, struct.pack('<BBHIBH', 1, 1, 4, 1, 3, 0)))
        self.assertEqual(b.receive()[:2], (0, 14))
        self.assertEqual(b.receive()[2][0], 0)
        details = b.receive()[2]
        self.assertEqual(details[0], 1)
        a.send(8, struct.pack('<HB', b.actor, 3))
        after = self.read(a, 2)
        if after[0] == 0:
            after = self.read(a, 2)
        self.assertNotEqual(after, before)
        self.assertEqual(after, b'\3' + details[1:] + bytes(33))

        # 交换两个快捷槽后无穿戴通知，查看装备也必须立即使用当前槽序。
        self.command(b, 30, bytes([1, 0]), bytes([1, 0, 1]))
        a.send(8, struct.pack('<HB', b.actor, 3))
        moved = self.read(a, 2)
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            rows = db.execute('SELECT skill_id,s.level FROM character_skills s '
                              'JOIN character_skill_slots USING(character_id,skill_id) '
                              'JOIN characters USING(character_id) '
                              'WHERE name=? AND s.level>0 ORDER BY character_skill_slots.slot_index',
                              ('变更装备',)).fetchall()
        skills = bytes([len(rows)]) + b''.join(bytes(row) for row in rows)
        self.assertNotEqual(moved, after)
        self.assertEqual(moved, after[:-37-len(skills)] + skills + after[-37:])

    def test_members(self):
        """冒领、重复同意、队员邀请、调整人数、转交、踢人、离队及最后一人解散。"""
        users = a, b, c, d = [self.player('组队' + x) for x in '甲乙丙丁']
        invalid = struct.pack('<HBI', a.actor, 0, 0)
        self.command(c, 11, invalid, bytes([0, 19, 0]))
        self.invite(a, b)
        self.update(users, 0, bytes([0, 4])+seats(0, a, b))
        self.command(b, 11, invalid, bytes([0, 19, 0]))
        self.command(a, 12, bytes([2, 2]))
        self.update(users, 1, bytes([2, 2]))
        self.command(c, 10, struct.pack('<HBI', a.actor, 0, 0), bytes([0, 4, 0]))
        self.command(a, 12, bytes([3, 4]))
        self.update(users, 1, bytes([3, 4]))
        self.invite(b, c)
        self.update(users, 2, seats(0, a, b, c))
        self.command(c, 14, b'\0', bytes([0, 8]))
        self.command(a, 131, b'\1')
        for p in (a, b, c):
            self.assertEqual(self.read(p, 26), b'\1')
        self.update(users, 2, seats(1, a, b, c))
        self.command(b, 14, b'\0')
        for p in (a, b, c):
            self.assertEqual(self.read(p, 10), bytes(2))
        self.update(users, 2, seats(1, None, b, c))
        self.invite(d, c, b)
        self.update(users, 2, seats(1, d, b, c))
        self.command(b, 13)
        self.update(users, 2, seats(0, d, None, c))
        d.close()
        self.update((a, b, c), 2, seats(2, None, None, c))
        self.command(c, 13)
        self.update((a, b, c), 3, b'')

    def gate(self, p):
        """由两次过门进入洛兰入口区域，最后移动至选图触发位置。"""
        for x, y, direction, area, dx, dy in [(474, 326, 2, 0, 785, 158), (1554, 261, 6, 2, 8, 247)]:
            p.send(37, position(x, y, direction))
            self.command(p, 38, struct.pack('<BBHHB', 1, area, dx, dy, 5), bytes(2))
            self.read(p, 24)
        p.send(37, position(650, 241, 6))

    def loading(self, count, *, avatar_seat=None, summon_title=None):
        """全队选图，比较所有人的两条地图通知并独立计算加载值。"""
        names = ['同图' + x for x in '甲乙丙丁'[:count]]
        users = [self.player(name, avatar=(seat == avatar_seat),
                             **({'title': summon_title} if seat == 1 and summon_title else {}))
                 for seat, name in enumerate(names)]
        a, b = users[:2]
        for i, p in enumerate(users[1:], 2):
            self.invite(a, p)
            self.update(users, 0 if i == 2 else 2, (bytes([0, 4]) if i == 2 else b'') + seats(0, *users[:i]))
        self.gate(a)
        self.command(a, 15, expect=bytes([0, 14]))
        for p in users[1:]:
            self.gate(p)
        self.command(b, 15, expect=bytes([0, 8]))
        for cancel in (True, False):
            self.command(a, 15)
            for p in users:
                own = self.read(p, 23)
                while own[3] != 255:
                    own = self.read(p, 23)
                self.assertEqual(struct.unpack('<HBBHHBB', own), (p.actor, 1, 255, 650, 241, 6, 3))
                self.assertEqual(self.read(p, 26), b'\0')
                self.assertEqual(self.read(p, 27), struct.pack('<IBB', 1, 0, 0))
                if summon_title:
                    self.assertEqual(self.read(p, 12)[7:].decode('gbk'),
                                     '队伍最高55级、最低1级，等级差54级，超过8级，无法开启深渊派对。')
            if cancel:
                a.send(142)
                for p in users:
                    self.read(p, 24)
        self.command(b, 16, struct.pack('<HBB', 1, 0, 0), bytes([0, 8]))
        self.command(a, 16, struct.pack('<HBB', 1, 0, 0))
        frames = [(self.read(p, 28), self.read(p, 29)) for p in users]
        self.assertEqual(len(set(frames)), 1)
        self.assertEqual(frames[0][0][:3], bytes([1, 0, 0]))
        self.assertIn(struct.unpack_from('<H', frames[0][1], 8)[0], (3, 4))
        self.first_map = frames[0]
        machine = DungeonMachine()
        masks = [machine.loading(*loading_data(self.root, name), mask=0x5566) for name in names]
        if summon_title:
            currency, _ = loading_data(self.root, names[1])
            items = DungeonMachine().inventory(currency, [(10, summon_title, 1, 0, 0)], [], 0x5566)
            masks[1] = struct.pack('<I', items) + masks[1][4:]
        return users, masks

    def test_four_players(self):
        """最后一人确认前任何角色都不能开场。"""
        users, bodies = self.loading(4)
        for p, body in zip(users[:-1], bodies[:-1], strict=True):
            p.send(40, body)
        users[0].sock.settimeout(.25)
        with self.assertRaises(socket.timeout):
            users[0].receive()
        users[0].sock.settimeout(5)
        users[-1].send(40, bodies[-1])
        for p in users:
            self.assertEqual(self.read(p, 30), b'')

    def test_disconnect(self):
        """加载时队长掉线，移除该席等待并向仍在线的成员确认。"""
        (a, b), (_, body) = self.loading(2)
        b.send(40, body)
        a.close()
        self.update((b,), 2, seats(1, None, b))
        self.assertEqual(self.read(b, 26), bytes([1]))
        self.assertEqual(self.read(b, 30), b'')

    def clients(self, accounts, scripts, *, output='party'):
        """同时执行所有离屏客户端，再统一归档截图及读回各自状态。"""
        folder = characters.ROOT/'artifacts'/output
        folder.mkdir(exist_ok=True, parents=True)

        def run(index, events):
            """独立账户使用同一临时端口，不调用操作系统窗口输入。"""
            path = self.root/(str(index)+'.json')
            path.write_text(json.dumps(events, ensure_ascii=False), encoding='utf-8')
            result = subprocess.run([str(characters.CLIENT), '--characters', '--account', accounts[index],
                                     '--server', '%s:%d' % self.address, '--events', str(path), '--inspect'],
                                    env=dict(os.environ, DNF_PASSWORD=characters.FIXTURE_PASSWORD),
                                    cwd=characters.ROOT, capture_output=True,
                                    timeout=float(os.environ.get('DNF_TEST_UI_TIMEOUT', '70')))
            return result.returncode, result.stderr.decode('utf-8', errors='replace'), result.stdout

        with ThreadPoolExecutor(max_workers=len(accounts)) as pool:
            tasks = [pool.submit(run, i, events) for i, events in enumerate(scripts)]
            results = [task.result() for task in tasks]
        for path in self.root.glob('*.png'):
            check_frame(path)
            (folder/path.name).write_bytes(path.read_bytes())
        self.assertEqual([r[0] for r in results], [0]*len(accounts), [r[1] for r in results])
        return [json.loads(r[2])['checkpoints'] for r in results]

    def assert_bars(self, point, names, town=False):
        """逐席核对原屏幕坐标、对应角色、队长图标、血蓝槽和城镇操作区域，保留空位。"""
        states = dict(zip(point['control_names'], point['ui']['states']))
        party = point['party']['own']
        drawn = set()
        for seat in range(4):
            key = f'party-bar-{seat}'
            actor = party['members'][seat] if party and names else None
            if actor is None:
                self.assertFalse(any(c.startswith(key + '-') for c in states))
                continue
            x = 4 + 95 * seat
            self.assertEqual(states[key+'-background']['position'], [x, 4])
            self.assertEqual(states[key+'-end']['position'], [x+88, 17])
            self.assertEqual(states[key+'-hp']['position'], [x+29, 19])
            self.assertEqual(states[key+'-mp']['position'], [x+29, 27])
            self.assertEqual(key+'-leader' in states, seat == party['leader'])
            self.assertTrue(any(c.startswith(key+'-face') for c in states))
            label = f'{key}-name-{actor}'
            self.assertEqual(states[label]['position'], [x+31, 4])
            drawn.add(states[label]['text'])
            control = point['control_names'].index(label)
            rects = [h['rect'] for h in point['ui']['hits'] if h['control'] == control]
            other = actor != point['active_character']['status']['actor_id']
            self.assertEqual(rects, [[x, 4, 92, 29]] if town or other else [])
        self.assertEqual(drawn, set(names))

    def test_town_stamina(self):
        """独立协议队长使用非满虚弱值。正式客户端必须按队长身份裁剪两个槽，不能误用本机属性。"""
        account = self.player('普通队员', False)
        host = self.peer()
        host.roster()
        self.assertEqual(host.create('虚弱队长')[0], b'\1')
        # 只改临时库。取不能整除 100 的百分比，检查截断方向和座位顺序。
        stamina = 37
        with closing(mysql_database.Session(self.root/'characters.json')) as database, database:
            database.execute('UPDATE character_progress SET stamina=? WHERE character_id IN ('
                             'SELECT character_id FROM characters WHERE name=?)', (stamina, '虚弱队长'))
        self.select(host, 0)
        self.command(host, 12, bytes([1, 4]))
        self.update([host], 0, bytes([1, 4])+seats(0, host))
        events = gate_events()[:3] + [
            dict(type='wait_status', party_count=1), dict(type='key', key=']'),
            dict(type='click', control='party-details-1'), dict(type='click', control='party-join-1'),
            dict(type='wait_server'), dict(type='wait_status', party_size=2),
            dict(type='checkpoint', name='weak', screenshot=str(self.root/'weak.png'))]
        with ThreadPoolExecutor(max_workers=1) as pool:
            guest = pool.submit(self.clients, [account], [events])
            host.sock.settimeout(30)
            applicant, = struct.unpack_from('<H', self.read(host, 7))
            host.send(11, struct.pack('<HBI', applicant, 0, 0))
            point = guest.result()[0]['weak']
        self.assert_bars(point, ['虚弱队长', '普通队员'], town=True)
        self.assert_gauges('weak', [(59 * stamina // 100,) * 2, (59, 59)])

    def assert_gauges(self, name, widths):
        """独立解码 Base.img，逐座位比对实际血蓝条以及未填充的背景像素。"""
        from test_town import TownReference
        reference = TownReference()
        actual = b''.join(characters.png(self.root/(name+'.png'))[2])
        reference.canvas = bytearray(len(actual))
        for index, (hp, mp) in enumerate(widths):
            x = 4 + index * 95
            reference.sprite('interface/base.img', 173, (x, 4), clip=(0, 0, x+88, 480))
            for frame, y, height, extent in ((176, 19, 5, hp), (177, 27, 3, mp)):
                reference.sprite('interface/base.img', frame, (x+29, y), clip=(0, 0, x+29+extent, 480))
                for row in range(y, y+height):
                    off = (row*WIDTH+INSET+x+29)*3
                    self.assertEqual(actual[off:off+59*3], reference.canvas[off:off+59*3], (name, index, row))

    def test_dungeon_member_level(self):
        """队长能选洛兰深处，队员等级不足时点名提示，关闭后两人仍能进入洛兰。"""
        accounts = [self.player(n, False) for n in ('选图队长', '见习队员')]
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute("UPDATE characters SET level=2 WHERE name='选图队长'")
        gate = gate_events()
        start = gate[:-6] + [dict(type='wait_status', town_players=1)]
        sync = dict(type='wait_server')
        ready = dict(type='wait_status', party_size=2, connected=True)
        load = [dict(type='wait_status', room=True), dict(type='tick', milliseconds=1000), sync,
                dict(type='tick', milliseconds=2400), dict(type='checkpoint', name='room')]
        leader = start + [dict(type='key', key=']'), dict(type='click', control='party-edit'),
                          dict(type='click', control='party-save'), sync, dict(type='wait_status', invitation=True),
                          dict(type='key', key='Enter'), sync, ready] + gate[-6:] + [
            dict(type='click', control='worldmap-dungeon-1'), dict(type='click', control='worldmap-start'), sync,
            dict(type='checkpoint', name='blocked', screenshot=str(self.root/'member-level.png')),
            dict(type='click', control='dialog-ok'), dict(type='click', control='worldmap-dungeon-0'),
            dict(type='click', control='worldmap-start'), sync] + load
        guest = start + [dict(type='wait_status', party_count=1), dict(type='key', key=']'),
                         dict(type='click', control='party-details-1'), dict(type='click', control='party-join-1'),
                         sync, ready] + load
        a, b = self.clients(accounts, [leader, guest])
        self.assertEqual(a['blocked']['flow']['modal']['message'], '因[见习队员]的Lv不足， 无法进入该地下城。')
        for point in (a['room'], b['room']):
            self.assertEqual(point['dungeon']['phase'], 'Ready')
            self.assertIsNone(point['flow']['modal'])
        self.assertEqual(a['room']['dungeon']['start'], b['room']['dungeon']['start'])

    def test_clients(self):
        """角色悬停、左键释放、同意、队伍标志、队长选图、共用首房、双向动作和断线移除。"""
        self.run_clients(0)

    def test_missile(self):
        """队长施法时，队员通过创建通知收到同一颗魔法星弹，且没有重复施法扣蓝。"""
        self.run_clients(3)

    def test_awakened_clients(self):
        """两个已觉醒角色核对组队名称、城镇与地下城双方实际动作层。"""
        self.run_clients(0, awakened=True)

    def run_clients(self, host_job, *, awakened=False):
        """复用两名真实角色的邀请、组队、首房装载和网络路由。"""
        accounts = [self.player('城镇队长', False, host_job), self.player('城镇队员', False)]
        if awakened:
            with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
                db.executemany('UPDATE characters SET level=50,grow_type=? WHERE name=?',
                               [(17, '城镇队长'), (19, '城镇队员')])
                db.execute("INSERT INTO character_items(character_id,space,slot,item_id,durability) "
                           "SELECT character_id,3,15,16902,25 FROM characters WHERE name='城镇队员'")
                db.execute("INSERT INTO character_expert_jobs SELECT character_id,1,225 "
                           "FROM characters WHERE name='城镇队员'")
                db.executemany("INSERT INTO pvp_record SELECT character_id,?,? FROM characters WHERE name=?",
                               [(2, 1, '城镇队长'), (0, 3, '城镇队员')])
        folder = characters.ROOT/'artifacts/party'
        folder.mkdir(exist_ok=True)

        def shot(name):
            """存下与实际动作状态相同帧的正式渲染画面。"""
            return dict(type='checkpoint', name=name, screenshot=str(self.root/(name+'.png')))

        def wait(**conditions):
            """等待真实网络对象，回放不写入角色和队伍状态。"""
            return dict(type='wait_status', **conditions)

        def press(key, duration):
            """通过实际物理键触发动作，推进角色时钟后释放。"""
            return ([dict(type='physical_key_state', key=key, down=True)] +
                    [dict(type='tick', milliseconds=min(32, duration-ms)) for ms in range(0, duration, 32)] +
                    [dict(type='physical_key_state', key=key, down=False)])

        sync = dict(type='wait_server')
        gate = gate_events()
        loading = [wait(room=True), dict(type='tick', milliseconds=1000), sync, dict(type='tick', milliseconds=2400)]
        host = gate[:-6] + town.walk('Right', 970) + [wait(town_player='城镇队员'), shot('street'),
                            gate_pointer(224), shot('self'),
                            gate_pointer(8), dict(type='right_mouse', down=True),
                            dict(type='right_mouse', down=False), shot('hover'),
                            dict(type='tick', milliseconds=180), shot('animated'),
                            dict(type='mouse', down=True), shot('pressed'), dict(type='mouse', down=False), shot('menu'),
                            dict(type='click', control='party-request'), sync, wait(party_size=2, connected=True),
                            shot('party'), dict(type='pointer', x=102, y=5),
                            dict(type='mouse', down=True), dict(type='tick', milliseconds=100),
                            dict(type='mouse', down=False), shot('bar-menu'),
                            gate_pointer(8), dict(type='mouse', down=True),
                            dict(type='mouse', down=False), shot('dismissed'),
                            dict(type='key', key=']'), shot('list'), dict(type='click', control='party-edit'), shot('edit'),
                            dict(type='click', control='party-title-toggle'), shot('preset'), dict(type='click', control='party-preset-4'),
                            dict(type='click', control='party-count-toggle'), dict(type='click', control='party-capacity-3'),
                            dict(type='click', control='party-save'), sync]
        if awakened:
            inspect = [dict(type='click', control='party-inspect'), wait(inspecting='城镇队员')]
            at = host.index(dict(type='click', control='party-request'))
            host[at:at] = inspect + [
                shot('inspect-town'), dict(type='pointer', x=364, y=173), shot('inspect-belt'),
                dict(type='pointer', x=345, y=223), dict(type='wheel', lines=-100), shot('inspect-scroll'),
                dict(type='click', control='another:page:1'), shot('inspect-avatar'),
                dict(type='click', control='game-window:another:close'), shot('inspect-close'),
                dict(type='key', key='M'), gate_pointer(8),
                dict(type='mouse', down=True), dict(type='mouse', down=False)]
        host += gate[-6:] + [dict(type='click', control='worldmap-start'), sync] + loading + [shot('host')]
        if awakened:
            host += [dict(type='pointer', x=102, y=5), dict(type='mouse', down=True),
                     dict(type='mouse', down=False), shot('inspect-menu')] + inspect + [
                     shot('inspect-dungeon'), dict(type='key', key='Escape'), shot('inspect-escape')]
        host += [dict(type='physical_key_state', key='ArrowRight', down=True), dict(type='tick', milliseconds=160),
                 shot('local-walk'), wait(member_moving=True), dict(type='physical_key_state', key='ArrowRight', down=False)]
        host += press('KeyX', 70) + [shot('local-attack'), wait(member_state='Jump', member_airborne=True),
                                                              shot('remote-jump'), dict(type='tick', milliseconds=1100)]
        host += (press('KeyA', 512) if host_job == 3 else press('KeyZ', 0))
        host += [shot('local-skill'), wait(party_size=1), shot('alone')]
        guest = gate[:-6] + [wait(invitation=True), shot('invite'), dict(type='pointer', x=290, y=280),
                             dict(type='mouse', down=True), dict(type='tick', milliseconds=100),
                             dict(type='mouse', down=False), sync, wait(party_size=2, connected=True), shot('member'),
                             dict(type='pointer', x=10, y=10), dict(type='mouse', down=True),
                             dict(type='mouse', down=False), shot('member-menu'), dict(type='pointer', x=350, y=270),
                             dict(type='right_mouse', down=True), dict(type='right_mouse', down=False),
                             shot('right-closed'), wait(worldmap=True)]
        guest += loading + [shot('guest'), wait(member_moving=True), shot('remote-walk'),
                            dict(type='physical_key_state', key='ArrowLeft', down=True), wait(member_state='NormalAttack'),
                            dict(type='physical_key_state', key='ArrowLeft', down=False), shot('remote-attack')]
        skill_wait = wait(member_object=23007) if host_job == 3 else wait(member_skill=True)
        guest += press('KeyC', 224) + [shot('local-jump'), skill_wait, shot('remote-skill'),
                                       dict(type='key', key='Escape'), dict(type='click', control='system:town'), sync]
        a, b = self.clients(accounts, [host, guest], output='career/party' if awakened else 'party')
        if awakened:
            for point in (a['inspect-town'], a['inspect-dungeon']):
                states = dict(zip(point['control_names'], point['ui']['states']))
                self.assertIn('城镇队长', states['personal:name']['text'])
                self.assertIn('城镇队员', states['another:name']['text'])
                self.assertEqual(states['personal:job']['text'], '[剑圣]')
                self.assertEqual(states['another:job']['text'], '[狱血魔神]')
                self.assertEqual(states['another:name']['position'][0] - states['personal:name']['position'][0], 280)
                self.assertIn('another:attribute-value:2', states)
                self.assertIn('225 / ', states['another:expert']['text'])
                self.assertEqual(states['personal:expert']['text'], '无')
                for panel in ('personal', 'another'):
                    self.assertNotIn(panel + ':cof', states)
                    self.assertNotIn(panel + ':cof-label', states)
                    self.assertIn(panel + ':blacklist', states)
                for panel, counts, rate in [('personal', '2胜 1败', '(66.67%)'), ('another', '0胜 3败', '(0.00%)')]:
                    self.assertEqual(states[panel+':duel-counts']['text'], counts)
                    self.assertEqual(states[panel+':duel-rate']['text'], rate)
                    # 两个角色的决斗等级均为 10 级。图标与光效第 0 帧的右边缘为 5 + 30。
                    self.assertGreater(states[panel+':duel-counts']['position'][0],
                                       states[panel+':rank']['position'][0] + 35)
                self.assertNotEqual(states['personal:attribute-value:7']['text'],
                                    states['another:attribute-value:7']['text'])
                self.assertNotIn('personal:equipment:15', states)
                self.assertNotIn('another:page:2', states)
            self.assertIn('another:attribute-value:29', a['inspect-scroll']['control_names'])
            self.assertIn('personal:attribute-value:0', a['inspect-scroll']['control_names'])
            self.assertEqual(a['inspect-belt']['ui']['item_info']['id'], 16902)
            self.assertIn('another:avatar-background', a['inspect-avatar']['control_names'])
            self.assertIn('personal:name', a['inspect-avatar']['control_names'])
            self.assertNotIn('another:page:0', a['inspect-close']['control_names'])
            self.assertIn('personal:name', a['inspect-close']['control_names'])
            self.assertNotIn('party-kick', a['inspect-menu']['control_names'])
            self.assertNotIn('another:name', a['inspect-escape']['control_names'])
            info = dict(zip(a['list']['control_names'], a['list']['ui']['states']))
            self.assertCountEqual([state['text'] for name, state in info.items()
                                   if re.fullmatch('party-(info-)?job-[0-3]', name)], ['剑圣', '狱血魔神'])
            for point in (a['party'], b['member'], a['host'], b['guest'], b['remote-attack'], a['remote-jump']):
                paths = [(n, p['parameters'].get('path', '')) for n, p in
                         zip(point['control_names'], point['ui']['parameters']) if n.startswith('appearance-')]
                for name, expected in [('城镇队长', ['weaponmaster']), ('城镇队员', ['berserker_eye', 'berserker'])]:
                    self.assertCountEqual([p.split('/growtype/')[1].split('/')[0] for n, p in paths
                                           if name in n and '/growtype/' in p], expected)
            return
        if host_job == 3:
            local = a['local-skill']['dungeon']
            remote = b['remote-skill']['dungeon']['others'][0]
            for actor in (local,remote):
                self.assertEqual(actor['passive_objects'], [23007])
                self.assertTrue(actor['motion'].endswith('/onehandthrow2.ani'))
                self.assertEqual(actor['state'], 'Casting')
            # 0x19 当场扣蓝，后续自然恢复走严格超过 1000ms 才发送的 0x0D。
            self.assertEqual(local['skill_mp'], remote['mp'])
            self.assertLess(local['skill_mp'], a['host']['dungeon']['mp'])
            if local['mp'] != remote['mp']:
                self.assertTrue(local['mp_pending'])
                self.assertGreater(local['mp'], remote['mp'])
            self.assertLess(local['mp'], a['host']['dungeon']['mp'])
            return
        self.assertEqual(a['self']['ui']['cursor']['frame'], 62)
        self.assert_bars(a['street'], [])
        self.assert_bars(a['alone'], [])
        for state in (a['host'], b['guest']):
            self.assert_bars(state, ['城镇队长', '城镇队员'])
        for state in [a['party'], b['member']]:
            self.assert_bars(state, ['城镇队长', '城镇队员'], town=True)
            self.assertEqual(len([s for s in state['control_names'] if s.endswith('-party')]), 2)
        for name in ('hover', 'animated', 'pressed'):
            ui = a[name]['ui']
            self.assertNotIn('party-menu', a[name]['control_names'])
            self.assertEqual(ui['cursor']['frame'], 124 + ui['elapsed_ms'] // 180 % 4)
        self.assertNotEqual(a['animated']['ui']['cursor']['frame'], a['hover']['ui']['cursor']['frame'])
        self.assertEqual(a['menu']['ui']['cursor']['frame'], 62)
        header = a['menu']['control_names'].index('party-target')
        self.assertEqual(a['menu']['ui']['states'][header]['position'], [max(0, gate_pointer(8)['x']) + 20, 326])
        self.assertTrue(any(c.startswith('party-target-face:') for c in a['menu']['control_names']))
        for state in (a['bar-menu'], b['member-menu']):
            self.assertIn('party-menu-leave', state['control_names'])
        for action in ('party-host', 'party-kick', 'party-request'):
            self.assertNotIn(action, b['member-menu']['control_names'])
        self.assertNotIn('party-menu', b['right-closed']['control_names'])
        sounds = [c['Play']['tag'] for c in a['alone']['audio']['commands'] if 'Play' in c]
        for tag, count in [('COMMAND_SHOW', 2), ('COMMAND_SELECT', 1), ('PARTY_JOIN', 1), ('PARTY_LEAVE', 1)]:
            self.assertEqual(sounds.count(tag), count, tag)
        self.assertIn('party-host', a['bar-menu']['control_names'])
        self.assertIn('party-kick', a['bar-menu']['control_names'])
        self.assertNotIn('party-menu', a['dismissed']['control_names'])
        self.assertEqual(a['list']['ui']['cursor']['frame'], 62)
        self.assertIn('party-request', a['menu']['control_names'])
        self.assertIn('party-yes', b['invite']['control_names'])
        self.assertIn('party-leave', a['list']['control_names'])
        self.assertEqual(a['party']['party']['own'], b['member']['party']['own'])
        left, right = a['host']['dungeon'], b['guest']['dungeon']
        for point in (a['host'], b['guest'], a['remote-jump']):
            controls = dict(zip(point['control_names'], point['ui']['states']))
            styles = dict(zip(point['control_names'], point['ui']['parameters']))
            labels = [key for key in controls if re.fullmatch(r'actor-\d+-name', key)]
            self.assertCountEqual([controls[key]['text'] for key in labels], ['城镇队长', '城镇队员'])
            for key in labels:
                level = key.removesuffix('name') + 'level'
                self.assertRegex(controls[level]['text'], r'^Lv\.\d+$')
                for label in (key, level):
                    self.assertTrue(controls[label]['visible'])
                    self.assertEqual(styles[label]['parameters']['rgba'], [255, 231, 0, 255])
        self.assertEqual(left['start'], right['start'])
        self.assertEqual(a['host']['party']['own']['title'], 4)
        self.assertEqual(b['guest']['party']['own']['capacity'], 3)
        for local, remote in [(left, right), (right, left)]:
            self.assertEqual(local['position'], remote['others'][0]['position'])
        for local, remote in [(a['local-walk'], b['remote-walk']), (a['local-attack'], b['remote-attack']),
                              (b['local-jump'], a['remote-jump'])]:
            self.assertEqual(local['dungeon']['state'], remote['dungeon']['others'][0]['state'])
            self.assertEqual(local['dungeon']['motion'], remote['dungeon']['others'][0]['motion'])
        self.assertEqual(a['local-attack']['dungeon']['position'], b['remote-attack']['dungeon']['others'][0]['position'])
        self.assertGreater(a['remote-jump']['dungeon']['others'][0]['position'][2], 0)
        skill = a['local-skill']['dungeon']
        other = b['remote-skill']['dungeon']['others'][0]
        self.assertTrue(skill['z_cooling'] and other['z_cooling'])
        self.assertLess(skill['mp'], left['mp'])
        self.assertEqual(skill['mp'], other['mp'])
        self.assertEqual(skill['motion'], other['motion'])
        self.assertEqual(a['alone']['dungeon']['others'], [])
        # 队长扣蓝不改变队员或任一血条。
        maximum = a['local-skill']['game_ui']['status']['attributes']['values']['[mp max]']['base']
        for name in ('party', 'member', 'host', 'local-skill', 'remote-skill'):
            mp = 59 * skill['mp'] // maximum if name.endswith('-skill') else 59
            self.assert_gauges(name, [(59, mp), (59, 59)])
        proof = {k: v['dungeon'] for k, v in {**a, **b}.items() if v.get('dungeon')}
        (folder/'verification.json').write_text(json.dumps(proof, ensure_ascii=False, indent=2), encoding='utf-8')


    def test_four_clients(self):
        """队长创建队伍，三人通过队伍列表申请加入，四个实际客户端各自观察其他三人。"""
        names = ['同房' + ch for ch in '甲乙丙丁']
        accounts = [self.player(name, False) for name in names]

        def shot(name):
            """将每个进程的首房渲染存放在独立路径。"""
            return dict(type='checkpoint', name=name, screenshot=str(self.root/(name+'.png')))

        def act(key, duration=0):
            """通过公共按键转发启动攻击、跳跃或职业技能。"""
            return ([dict(type='physical_key_state', key=key, down=True)] +
                    [dict(type='tick', milliseconds=min(32, duration-ms)) for ms in range(0, duration, 32)] +
                    [dict(type='physical_key_state', key=key, down=False)])

        gate = gate_events()
        start = gate[:-6] + [dict(type='wait_status', town_players=3)]
        sync = dict(type='wait_server')
        roster = dict(type='key', key=']')
        accept = [dict(type='wait_status', invitation=True), dict(type='click', control='party-yes'), sync]
        together = [dict(type='wait_status', party_size=4, connected=True)]
        load = [dict(type='wait_status', room=True), dict(type='tick', milliseconds=1000), sync,
                dict(type='tick', milliseconds=2400)]
        leader = start + [roster, dict(type='click', control='party-edit'), dict(type='click', control='party-save'),
                          sync, dict(type='wait_status', party_size=1)] + accept*3 + together + [shot('four-town')] + gate[-6:]
        leader += [dict(type='click', control='worldmap-start'), sync] + load + [shot('four-0')]
        leader += act('KeyX') + [dict(type='wait_status', member_state='Jump', members=3, member_airborne=True), shot('three-jumps'),
                                 dict(type='tick', milliseconds=1100)] + act('KeyZ') + [dict(type='wait_status', party_size=1)]
        scripts = [leader]
        for i in range(1, 4):
            join = start + [dict(type='wait_status', party_count=1), roster, shot('roster-'+str(i)),
                            dict(type='click', control='party-details-1'), shot('details-'+str(i)),
                            dict(type='click', control='party-join-1'), sync] + together + load
            join += [shot('four-'+str(i)), dict(type='wait_status', member_state='NormalAttack')] + act(['ArrowLeft', 'ArrowRight', 'ArrowUp'][i-1], 560) + act('KeyC',224)
            join += [dict(type='wait_status', member_skill=True), dict(type='key', key='Escape'), dict(type='click', control='system:town'), sync]
            scripts.append(join)
        results = self.clients(accounts, scripts)
        self.assert_bars(results[0]['four-town'], names, town=True)
        room = results[0]['four-0']['dungeon']['start']
        for i, states in enumerate(results):
            if i:
                preview = states['details-'+str(i)]
                self.assertIsNone(preview['party']['own'])
                self.assertIn('party-join-1', preview['control_names'])
                self.assertIn('party-info-job-0', preview['control_names'])
                self.assertTrue(any(ctrl.startswith('party-face-0:') for ctrl in preview['control_names']))
            self.assert_bars(states['four-'+str(i)], names)
            dungeon = states['four-'+str(i)]['dungeon']
            self.assertEqual(dungeon['start'], room)
            self.assertEqual({v['name'] for v in dungeon['others']}, set(names)-{names[i]})
        self.assertEqual([v['state'] for v in results[0]['three-jumps']['dungeon']['others']], ['Jump']*3)


    def test_town_dialogs(self):
        """申请加入已有队伍，队长点队友条退出，余下成员选择解散，再次请求时对方选否。"""
        accounts = [self.player(n, False) for n in ('申请甲', '申请乙')]
        gate = gate_events()[:-6]
        sync = dict(type='wait_server')
        opened = dict(type='key', key=']')
        def click(key):
            """通过按钮实际命中区域回放点击。"""
            return dict(type='click', control='party-'+key)

        host = gate + [dict(type='wait_status', town_players=1), opened, click('edit'), click('save'), sync,
                       dict(type='wait_status', invitation=True), click('yes'), sync,
                       dict(type='wait_status', party_size=2), dict(type='pointer', x=102, y=5),
                       dict(type='mouse', down=True), dict(type='mouse', down=False), click('menu-leave'), sync,
                       dict(type='wait_status', party_count=0), dict(type='wait_status', invitation=True),
                       click('no'), dict(type='checkpoint', name='declined'), dict(type='key', key='Escape'), dict(type='click', control='system:character'), sync]
        menu = [gate_pointer(8), dict(type='mouse', down=True), dict(type='mouse', down=False)]
        guest = gate + town.walk('Right', 970) + [dict(type='wait_status', party_count=1)] + menu
        guest += [dict(type='checkpoint', name='apply', screenshot=str(self.root/'apply.png')), click('request'), sync,
                  dict(type='wait_status', party_size=1),
                  dict(type='checkpoint', name='keep', screenshot=str(self.root/'keep.png')), click('no'), sync,
                  dict(type='wait_status', party_count=0)] + menu + [click('request'), sync,
                  dict(type='wait_status', town_players=0), dict(type='checkpoint', name='done')]
        a, b = self.clients(accounts, [host, guest])
        self.assertIsNone(a['declined']['invitation'])
        self.assertTrue(b['keep']['party']['keep'])
        self.assertIsNone(b['done']['party']['own'])


    def test_transfer_and_kick(self):
        """两个玩家相隔一段距离，分别从远端角色的实际位置左键转交及请出。"""
        accounts = [self.player(n, False) for n in ('交接甲', '交接乙')]

        def context(x, name):
            """按城镇画面上角色躯干像素打开菜单，保存点击前的控件和图像。"""
            return [gate_pointer(x), dict(type='mouse', down=True),
                    dict(type='mouse', down=False),
                    dict(type='checkpoint', name=name, screenshot=str(self.root/(name+'.png')))]

        sync = dict(type='wait_server')
        start = gate_events()[:-6]
        host = start + town.walk('Right', 970) + [dict(type='wait_status', town_player='交接乙')]
        host += context(8, 'request') + [dict(type='click', control='party-request'), sync,
                                        dict(type='wait_status', leader=True, party_size=2)]
        host += context(8, 'transfer') + [dict(type='click', control='party-host'), sync,
                                         dict(type='wait_status', party_size=0), dict(type='checkpoint', name='out')]
        member = start + [dict(type='wait_status', invitation=True), dict(type='click', control='party-yes'), sync,
                          dict(type='wait_status', leader=True, party_size=2), dict(type='tick', milliseconds=1600)]
        member += context(224, 'kick') + [dict(type='click', control='party-kick'), sync,
                                          dict(type='wait_status', party_size=1), dict(type='click', control='party-yes'),
                                          dict(type='checkpoint', name='kept'), dict(type='wait_status', town_players=0)]
        a, b = self.clients(accounts, [host, member])
        self.assert_bars(a['transfer'], ['交接甲','交接乙'], town=True)
        self.assert_bars(b['kick'], ['交接甲','交接乙'], town=True)
        self.assert_bars(b['kept'], ['交接乙'], town=True)
        self.assert_bars(a['out'], [])
        self.assertEqual(a['transfer']['party']['own']['leader'], 0)
        self.assertEqual(b['kick']['party']['own']['leader'], 1)
        self.assertIsNone(a['out']['party']['own'])
        self.assertEqual(b['kept']['party']['own']['members'][0], None)
        self.assertFalse(b['kept']['party']['keep'])

    def test_invitation_owner_changes(self):
        """转交和离队都会重建 PartyIdentity，旧队员发出的邀请也必须失效。"""
        users = a, b, c, d = [self.player('旧邀' + x) for x in '甲乙丙丁']
        self.invite(a, b)
        self.update(users, 0, bytes([0, 4])+seats(0, a, b))
        self.invite(b, c)
        self.update(users, 2, seats(0, a, b, c))
        for transfer in (True, False):
            self.command(c, 10, struct.pack('<HBI', d.actor, 0, 0))
            self.assertEqual(self.read(d, 7)[:2], struct.pack('<H', c.actor))
            if transfer:
                self.command(a, 131, b'\1')
                for p in (a, b, c):
                    self.assertEqual(self.read(p, 26), b'\1')
                self.update(users, 2, seats(1, a, b, c))
            else:
                self.command(a, 13)
                self.update(users, 2, seats(1, None, b, c))
            self.command(d, 11, struct.pack('<HBI', c.actor, 0, 0), bytes([0, 19, 0]))
        self.invite(c, d)
        self.update(users, 2, seats(1, d, b, c))

    def test_selection_disconnect(self):
        """选图中队长掉线，异区收到活动状态，余下成员的回城快照不能包含掉线者。"""
        users = a, b, c = [self.player('回城' + x) for x in '甲乙丙']
        self.invite(a, b)
        self.update(users, 0, bytes([0, 4])+seats(0, a, b))
        self.gate(a)
        self.gate(b)
        self.command(a, 15)
        for p in (a, b):
            self.assertEqual(self.read(p, 26), b'\0')
            self.assertEqual(self.read(p, 27), struct.pack('<IBB', 1, 0, 0))
        self.assertEqual(self.read(c, 3), struct.pack('<BHBHB', 2, a.actor, 1, b.actor, 1))
        a.close()
        self.update((b, c), 2, seats(1, None, b))
        for p in (b, c):
            self.assertEqual(self.read(p, 3), struct.pack('<BHB', 1, b.actor, 0))
        own = self.read(b, 23)
        self.assertEqual(self.read(b, 24), town.users(own))
        self.assertEqual(self.read(c, 6), struct.pack('<H', a.actor))
        self.command(b, 15)
        self.assertEqual(self.read(b, 26), b'\1')
        self.assertEqual(self.read(b, 27), bytes(6))

    def test_party_name_wire(self):
        """零号标题携带 31 字节以内的正文，Citris 通知必须略去长度和队名。"""
        a = self.player('自定队名')
        for raw in (b'a\0b', b'x'*32):
            self.command(a, 12, b'\0'+struct.pack('<I', len(raw))+raw+b'\3', bytes([0, 19]))
        raw = ('甲'*15+'1').encode('gbk')
        self.command(a, 12, b'\0'+struct.pack('<I', len(raw))+raw+b'\3')
        self.update([a], 0, bytes([0, 3])+seats(0, a))
        self.command(a, 12, b'\2\4')
        self.update([a], 1, b'\2\4')

    def test_custom_name_client(self):
        """正式客户端从预设点入编辑框，验证空名、百分号、中文输入及回车创建。"""
        account = self.player('队名编辑', False)
        edit = dict(type='click', control='party-title')
        save = dict(type='click', control='party-save')
        enter = dict(type='key', key='Enter')
        script = gate_events()[:3] + [dict(type='key', key=']'), dict(type='click', control='party-edit'),
            edit, save, dict(type='checkpoint', name='empty'), enter,
            edit, dict(type='text', text='洛兰%'), save, dict(type='checkpoint', name='percent'), enter,
            edit, dict(type='key', key='SelectAll', control_key=True), dict(type='commit', text='一起去洛兰'),
            dict(type='checkpoint', name='draft', screenshot=str(self.root/'custom-name.png')), enter,
            dict(type='wait_server'), dict(type='wait_status', party_size=1), dict(type='checkpoint', name='done')]
        result, = self.clients([account], [script])
        self.assertIn('请输入队伍名', str(result['empty']['flow']['modal']))
        self.assertIn('含有无法使用的特殊字符', str(result['percent']['flow']['modal']))
        self.assertEqual(result['draft']['party']['draft'], '一起去洛兰')
        self.assertEqual(result['done']['party']['own']['title'], 0)


    def test_room_motion_changes(self):
        """两端逐步转向再停下，观察方通过起跳回执，验证同房增量、冷却与座位移除。"""
        accounts = [self.player(n, False) for n in ('转向甲', '转向乙')]
        gate = gate_events()
        start = gate[:-6] + [dict(type='wait_status', town_players=1)]
        sync = dict(type='wait_server')
        roster = dict(type='key', key=']')

        def wait(**args):
            """仅在另一进程真实更新队友执行器后继续。"""
            return dict(type='wait_status', **args)

        def action(key, duration=0):
            """通过物理键和分段时钟触发连续多次网络更新。"""
            return ([dict(type='physical_key_state', key=key, down=True)]
                    + [dict(type='tick', milliseconds=min(32, duration-i)) for i in range(0, duration, 32)]
                    + [dict(type='physical_key_state', key=key, down=False)])

        load = [wait(room=True), dict(type='tick', milliseconds=1000), sync, dict(type='tick', milliseconds=2400)]
        ready = wait(party_size=2, connected=True)
        leader = start + [roster, dict(type='click', control='party-edit'),
            dict(type='click', control='party-title-toggle'), dict(type='click', control='party-preset-3'),
            dict(type='click', control='party-save'), sync, wait(invitation=True),
            dict(type='key', key='Enter'), sync, ready] + gate[-6:] + [dict(type='click', control='worldmap-start'), sync]
        leader += load + action('ArrowRight', 320) + action('ArrowLeft', 128) + action('KeyX', 32)
        leader += [dict(type='checkpoint', name='strike'), wait(member_state='Jump', member_airborne=True),
                   dict(type='checkpoint', name='jump'), dict(type='tick', milliseconds=1100)]
        leader += action('KeyZ') + [wait(party_size=1), dict(type='checkpoint', name='remaining')]
        guest = start + [wait(party_count=1), roster, dict(type='click', control='party-details-1'),
                         dict(type='checkpoint', name='details', screenshot=str(self.root/'join-details.png')),
                         dict(type='click', control='party-join-1'), sync, ready,
                         wait(worldmap=True)] + load + [wait(member_state='NormalAttack'), dict(type='checkpoint', name='strike')]
        guest += action('KeyC', 224) + [dict(type='checkpoint', name='jump'), wait(member_skill=True),
                                        dict(type='key', key='Escape'), dict(type='click', control='system:town'), sync]
        a, b = self.clients(accounts, [leader, guest])
        self.assertIn('party-info-name-0', b['details']['control_names'])
        self.assertIn('party-join-1', b['details']['control_names'])
        self.assertEqual(a['strike']['party']['own']['title'], 3)
        for own, peer, label in ((a, b, 'strike'), (b, a, 'jump')):
            local = own[label]['dungeon']
            remote = peer[label]['dungeon']['others'][0]
            for key in ('state', 'facing', 'motion'):
                self.assertEqual(remote[key], local[key])
            self.assertEqual(local['start'], peer[label]['dungeon']['start'])
        self.assertGreater(a['jump']['dungeon']['others'][0]['position'][2], 0)
        self.assertEqual(a['remaining']['dungeon']['others'], [])


    def test_private_party_seats(self):
        """两人各在自己的房间，按队伍信息查看异区头像并从原座位移交、请出。"""
        accounts = [self.player(n, False) for n in ('名册甲', '名册乙')]
        start = gate_events()[:3]
        roster = dict(type='key', key=']')
        sync = dict(type='wait_server')

        def click(suffix):
            """依次点击原窗口行及菜单按钮。"""
            return dict(type='click', control='party-'+suffix)

        a = start + [roster, click('edit'), click('save'), sync, dict(type='wait_status', invitation=True),
            click('yes'), sync, dict(type='wait_status', party_size=2, leader=True),
            dict(type='pointer', x=90, y=25), dict(type='mouse', down=True), dict(type='mouse', down=False),
            dict(type='checkpoint', name='own-menu'), dict(type='key', key='Escape'), roster,
            dict(type='checkpoint', name='members', screenshot=str(self.root/'private-members.png')),
            click('seat-1'), click('inspect'), dict(type='wait_status', inspecting='名册乙'),
            dict(type='checkpoint', name='inspect-member'), roster,
            click('seat-1'), click('host'), sync, dict(type='wait_status', party_size=0),
            dict(type='checkpoint', name='out')]
        b = start + [dict(type='wait_status', party_count=1), roster, click('details-1'),
            dict(type='checkpoint', name='preview'), click('join-1'), sync,
            dict(type='wait_status', leader=True, party_size=2), roster, click('seat-0'),
            dict(type='checkpoint', name='private-menu'), click('kick'), sync,
            dict(type='wait_status', party_size=1), click('yes'), dict(type='checkpoint', name='kept')]
        host, guest = self.clients(accounts, [a, b])
        self.assert_bars(host['own-menu'], ['名册甲', '名册乙'], town=True)
        self.assertIn('party-menu-leave', host['own-menu']['control_names'])
        self.assertNotIn('party-inspect', host['own-menu']['control_names'])
        self.assertIn('another:name', host['inspect-member']['control_names'])
        self.assertNotIn('another:name', host['out']['control_names'])
        self.assertIn('party-target-face', guest['private-menu']['control_names'])
        self.assertIn('party-menu-leave', guest['private-menu']['control_names'])
        self.assertIn('party-bar-1-face', host['own-menu']['control_names'])
        self.assertIn('party-face-0', guest['preview']['control_names'])
        self.assertIn('party-face-1', host['members']['control_names'])
        self.assertIsNone(host['out']['party']['own'])
        self.assertEqual(guest['kept']['party']['own']['leader'], 1)
        self.assertIsNone(guest['kept']['party']['own']['members'][0])


    def test_pending_invitation_during_selection(self):
        """发起人单人选图时撤销请求，返回门点后同街道观察者重新收到身份和位置。"""
        a, b = [self.player(n) for n in ('待答甲', '待答乙')]
        self.gate(a)
        self.gate(b)
        self.command(a, 10, struct.pack('<HBI', b.actor, 0, 7))
        self.assertEqual(self.read(b, 7)[:2], struct.pack('<H', a.actor))
        self.command(a, 15)
        self.assertEqual(self.read(a, 27), bytes(6))
        self.assertEqual(self.read(b, 3), struct.pack('<BHB', 1, a.actor, 1))
        self.command(b, 11, struct.pack('<HBI', a.actor, 0, 0), bytes([0, 19, 0]))
        a.send(142)
        self.assertEqual(self.read(b, 3), struct.pack('<BHB', 1, a.actor, 0))
        self.assertEqual(self.read(b, 2), a.identity)
        self.assertEqual(self.read(b, 23), struct.pack('<HBBHHBB', a.actor, 1, 2, 650, 241, 6, 3))
        self.invite(a, b)
        self.update([a, b], 0, bytes([0, 4])+seats(0, a, b))
