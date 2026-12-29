"""跨快捷栏、组队和地下城加载的边界。只使用临时服务和私有 EXE 映像。"""
from contextlib import closing
import mysql_database
import struct
import unittest

import test_party as party
from test_skill_quickslot import bar, drag
from reference_dungeon_exe import DungeonMachine, loading_data


class EntryReview(unittest.TestCase):
    """复用频道客户端夹具，独立驱动槽位和房间生命周期。"""
    setUp = party.PartyTests.setUp
    start = party.PartyTests.start
    stop = party.PartyTests.stop
    tearDown = party.PartyTests.tearDown
    peer = party.PartyTests.peer
    select = party.PartyTests.select
    player = party.PartyTests.player
    command = party.PartyTests.command
    read = party.PartyTests.read
    invite = party.PartyTests.invite
    update = party.PartyTests.update
    gate = party.PartyTests.gate
    clients = party.PartyTests.clients

    def clients_at_gate(self, guest_job=0, size=2, wait_guest=True):
        """正式客户端在洛兰入口组队，等待全部对等连接建立。"""
        accounts = [self.player('折返'+n, False, guest_job if i else 0) for i,n in enumerate('甲乙丙丁'[:size])]
        gate = party.gate_events()
        start = gate[:-6] + [dict(type='wait_status', town_players=size-1)]
        roster = dict(type='key', key=']')
        sync = dict(type='wait_server')
        ready = dict(type='wait_status', party_size=size, connected=True)
        accept = [dict(type='wait_status', invitation=True), dict(type='click', control='party-yes'), sync]
        host = start + [roster, dict(type='click', control='party-edit'), dict(type='click', control='party-save'),
                        sync] + accept*(size-1) + [ready] + gate[-6:]
        guest = start + [dict(type='wait_status', party_count=1), roster,
                         dict(type='click', control='party-details-1'), dict(type='click', control='party-join-1'),
                         sync]
        if wait_guest:
            guest.append(ready)
        return accounts, host, guest

    def test_cancel_at_gate(self):
        """队长走到门边再取消选图，双方必须重新看见对方。"""
        # 队长先确认双人连通再进门。若队员在同一次轮询中收到连通和退队，只能观察到最后的一人名册。
        accounts, host, guest = self.clients_at_gate(wait_guest=False)
        back = [dict(type='wait_status', worldmap=False, town_players=1),
                dict(type='checkpoint', name='back')]
        host += [dict(type='key', key='Escape')] + back
        # 回到街道后才退队。队员以名册变化为界，兼容同一批次收到选图和返回通知。
        host += [dict(type='key', key=']'), dict(type='click', control='party-leave'),
                 dict(type='wait_server'), dict(type='wait_status', town_players=0)]
        guest += [dict(type='wait_status', party_size=1)] + back
        a, b = self.clients(accounts, [host, guest])
        self.assertIsNotNone(a['gate']['worldmap'])
        self.assertEqual(len(a['gate']['game_ui']['data']['details']), 2)
        self.assertNotEqual(a['gate']['town']['entry']['position'], a['back']['town']['entry']['position'])
        for checkpoint in (a['back'], b['back']):
            self.assertIsNone(checkpoint['worldmap'])
            data = checkpoint['game_ui']['data']
            self.assertEqual([row['actor_id'] for row in data['details']], [data['actor_id']])
            self.assertEqual(len(checkpoint['town']['players']), 1)

    def test_party_level_gate(self):
        """二级队长不能携带一级队员进入洛兰深处，拒绝后全队仍可改选同区域的洛兰。"""
        host = self.player('等级甲')
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=2')
        host.send(0)
        self.assertEqual([host.receive()[:2] for _ in range(3)], [(0, 2), (0, 37), (0, 2)])
        guest = self.player('等级乙')
        self.invite(host, guest)
        self.update([host, guest], 0, bytes([0, 4]) + party.seats(0, host, guest))
        self.gate(host)
        self.gate(guest)
        self.command(host, 15)
        for p in (host, guest):
            self.read(p, 26)
            self.read(p, 27)
        self.command(host, 16, struct.pack('<HBB', 2, 0, 0), bytes([0, 0x15]))
        self.command(host, 16, struct.pack('<HBB', 1, 0, 0))
        rooms = [(self.read(p, 28), self.read(p, 29)) for p in (host, guest)]
        self.assertEqual(rooms[0], rooms[1])
        self.assertEqual(rooms[0][0][:2], bytes([1, 0]))

    def test_second_dungeon_party(self):
        """两个二级角色从街道结队进入洛兰深处，检查两端实际加载的首图和开场。"""
        accounts, host, guest = self.clients_at_gate()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=2')
        sync = dict(type='wait_server')
        loading = [dict(type='wait_status', room=True), dict(type='tick', milliseconds=1000),
                   sync, dict(type='tick', milliseconds=2400), dict(type='checkpoint', name='entry')]
        host += [dict(type='click', control='worldmap-dungeon-1'),
                 dict(type='click', control='worldmap-start'), sync] + loading
        guest += loading
        for result in self.clients(accounts, [host, guest]):
            state = result['entry']
            self.assertEqual(state['flow']['page'], 'dungeon')
            self.assertEqual(state['dungeon']['phase'], 'Ready')
            self.assertEqual(state['dungeon']['map_index'], 101)

    def test_member_leaves_room(self):
        """队友返回城镇后，城镇的保留队伍提问不能在副本中拦截 HUD。"""
        accounts, host, guest = self.clients_at_gate()
        sync = dict(type='wait_server')
        loading = [dict(type='wait_status', room=True), dict(type='tick', milliseconds=1000),
                   sync, dict(type='tick', milliseconds=2400)]
        host += [dict(type='click', control='worldmap-start'), sync] + loading
        host += [dict(type='wait_status', party_size=1)] + drag((420, 452), (389, 416))
        host += [dict(type='checkpoint', name='alone')]
        guest += loading + [dict(type='checkpoint', name='guest'), dict(type='key', key='Escape'), dict(type='click', control='system:town'), sync]
        a, b = self.clients(accounts, [host, guest])
        self.assertEqual(a['alone']['dungeon']['others'], [])
        for checkpoint in (a['alone'], b['guest']):
            data = checkpoint['game_ui']['data']
            self.assertEqual([row['actor_id'] for row in data['details']], [data['actor_id']])
        self.assertEqual(bar(a['alone']), {0: 5, 216: 46, 2: 169})
        remote = b['guest']['active_character']['network_identity'][1]
        for group in (1, 16):
            self.assertIn({'Stop': {'Object': [remote, group]}}, a['alone']['audio']['commands'])

    def values(self, name):
        """按角色分别读取临时库，原程序执行槽表查询，不能将同队角色的技能混合。"""
        return DungeonMachine().loading(*loading_data(self.root, name), mask=0x1567)

    def enter(self, users):
        """让队长和队员分别换位，确认每人的加载值来自自己的最后一次成功应答。"""
        for i, p in enumerate(users):
            self.gate(p)
            self.command(p, 30, bytes([1, 221 - i]), bytes([1, 221 - i, 1]))
        self.command(users[0], 15)
        for p in users:
            if len(users) > 1:
                self.read(p, 26)
            self.read(p, 27)
        self.command(users[0], 16, struct.pack('<HBB', 1, 0, 0))
        for p in users:
            self.read(p, 28)
            self.read(p, 29)
            self.command(p, 30, bytes([2, 216]), bytes([0, 0x15]))

    def test_solo_swap(self):
        """单人角色由下排移到最后一格后，原循环结果必须能通过服务端。"""
        p = self.player('移位甲')
        before = self.values('移位甲')
        self.enter([p])
        after = self.values('移位甲')
        self.assertNotEqual(before, after)
        p.send(40, after)
        self.assertEqual(self.read(p, 30), b'')
        self.command(p, 30, bytes([2, 216]), bytes([1, 216, 2]))

    def test_skill_growth_after_move(self):
        """已换位角色成长时，等级变动触发技能表刷新，单独升角色等级不重复发送槽表。"""
        p = self.player('移位甲')
        self.command(p, 30, bytes([1, 216]), bytes([1, 216, 1]))
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            for level in (2, 3):
                with db:
                    db.execute('UPDATE characters SET level=?', (level,))
                    if level == 2:
                        db.execute('UPDATE character_skills SET level=2 WHERE skill_id=46')
                p.send(0)
                self.assertEqual([p.receive()[:2] for _ in range(3)], [(0, 2), (0, 37), (0, 2)])
                if level == 2:
                    kind, code, info = p.receive()
                    self.assertEqual((kind, code), (0, 19))
                    self.assertIn((216, 46, 2), struct.iter_unpack('<BBB', info[3:3+info[2]*3]))
        # 下一次换位的应答应紧接在成长详情后，随后按新等级进图。
        self.command(p, 30, bytes([216, 1]), bytes([1, 1, 216]))
        self.enter([p])
        p.send(40, self.values('移位甲'))
        self.assertEqual(self.read(p, 30), b'')

    def test_party_swap(self):
        """两个不同槽表各自确认后，所有人才能同时进入。"""
        a, b = self.player('移位甲'), self.player('移位乙')
        self.invite(a, b)
        self.update([a, b], 0, bytes([0, 4]) + party.seats(0, a, b))
        self.enter([a, b])
        first, second = self.values('移位甲'), self.values('移位乙')
        self.assertNotEqual(first, second)
        a.send(40, first)
        b.send(40, second)
        for p in (a, b):
            self.assertEqual(self.read(p, 30), b'')

    def test_solo_departure_with_pending_invitation(self):
        """同街道的邀请接收方只应收到一次离场，跨区接收方仍要能清除请求。"""
        a, b, c = [self.player('离场' + suffix) for suffix in '甲乙丙']
        self.gate(a)
        self.gate(b)
        for target in (b, c):
            self.command(a, 10, struct.pack('<HBI', target.actor, 0, 0))
            self.read(target, 7)
        self.command(a, 15)
        self.read(a, 27)
        self.command(a, 16, struct.pack('<HBB', 1, 0, 0))
        self.read(a, 28)
        self.read(a, 29)
        for target in (b, c):
            self.assertEqual(self.read(target, 6), struct.pack('<H', a.actor))
            # 已离场的来源不会接受邀请，后续应答之前也不应再有重复离场帧。
            target.send(11, struct.pack('<HBI', a.actor, 0, 0))
            self.assertEqual(target.receive(), (1, 11, bytes([0, 19, 0])))


class NativeSlots(unittest.TestCase):
    """覆盖槽号与技能编号彼此独立的边界。"""

    def test_table(self):
        """只替换数值存储，原 936560 决定循环范围与排除段。"""
        machine = DungeonMachine()
        for slot in [0, 1, 173, 174, 215, 216, 221]:
            value = machine.loading([0, 0, 0], [(slot, 224, 2)], 0)
            self.assertEqual(struct.unpack('<II', value), (0, 0 if 174 <= slot < 216 else slot * 226))
