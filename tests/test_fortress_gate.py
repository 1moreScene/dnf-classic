"""在隔离频道以正式宽屏客户端走进陌路者要塞，检查选图前后的任务过滤。"""
from contextlib import closing
import struct
import unittest

import mysql_database
import test_chat_gm as gm
from test_chat_input import ENTER, key, text, wait_echo
from test_hellparty_server import dungeon_gate
from test_item_sets import strings
from test_party import seats
from test_town_presence import STREET_WAIT, walk


class FortressGate(unittest.TestCase):
    """复用本机聊天 GM 的独立账号、临时 MySQL 和频道。"""
    for method in ('setUp', 'tearDown', 'start', 'stop', 'peer', 'create', 'ui',
                   'player', 'select', 'send_gm', 'sync', 'command', 'read', 'invite', 'update'):
        locals()[method] = getattr(gm.ChatGM, method)

    def walk_to_gate(self, command, *, first_room=None):
        """移动到 West2Stranger 街道内部，再从 (300,300) 向右走入 MAP 选图门。"""
        events = ENTER + [key(), text(command), key(), key(), text('//move 3 10'), key(),
                          key(), text('到达'), key(), wait_echo('到达'),
                          dict(type='tick', milliseconds=STREET_WAIT)]
        events += walk('Right', 5500) + [dict(type='tick', milliseconds=1800)]
        if first_room is not None:
            events += [dict(type='checkpoint', name='gate'),
                       dict(type='click', control='worldmap-start'), dict(type='wait_server'),
                       dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                       dict(type='tick', milliseconds=2400)]
        report, _ = self.ui(events, 'fortress-gate')
        if first_room is not None:
            self.assertEqual(report['flow']['page'], 'dungeon')
            self.assertEqual(report['dungeon']['phase'], 'Ready')
            self.assertIn(report['dungeon']['map_index'], first_room)
            report = report['checkpoints']['gate']
        entry = report['town']['entry']
        self.assertEqual((entry['town'], entry['area']), (3, 10))
        return report

    def test_gm_completed(self):
        """同一会话批量完成后立即过门，经命令 15 和通知 27 显示两张地图。"""
        self.create()
        report = self.walk_to_gate('//quest all', first_room=range(11100, 11124))
        self.assertIsNone(report['flow']['modal'])
        selection = report['worldmap']
        self.assertEqual((selection['id'], selection['level'], selection['selected']), (10, 60, 0))
        self.assertEqual([d['id'] for d in selection['dungeons']], [60, 61])

    def test_active(self):
        """只预置第二行任务，客户端和频道都应跳过未满足的第一行。"""
        self.create()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('INSERT INTO character_quests SELECT character_id,3907,1 FROM characters')
        report = self.walk_to_gate('//level 60', first_room=range(11200, 11233))
        self.assertIsNone(report['flow']['modal'])
        self.assertEqual([d['id'] for d in report['worldmap']['dungeons']], [61])

    def test_completed_below_level(self):
        """单独完成 3907 可开选图，但 52 级还不能选择需要 53 级的绿都。"""
        self.create()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('INSERT INTO character_completed_quests SELECT character_id,3907 FROM characters')
        report = self.walk_to_gate('//level 52')
        selection = report['worldmap']
        self.assertEqual([d['id'] for d in selection['dungeons']], [61])
        self.assertEqual(selection['level'], 52)
        self.assertIsNone(selection['selected'])

    def test_missing(self):
        """只有等级没有任务时，保留原版 0x32E5 公告。"""
        self.create()
        report = self.walk_to_gate('//level 60')
        self.assertIsNone(report['worldmap'])
        self.assertEqual(report['flow']['modal']['message'], strings('native/ui-numbered-zh.str')[str(0x32E5)])

    def test_channel_rejects_missing(self):
        """绕开客户端的提示直接在门中心请求选图，频道也必须复核任务。"""
        peer = self.player('要塞守卫')
        self.sync(peer, '//level 60', '//move 3 10')
        peer.send(37, dungeon_gate('map/hendonmyre/west2stranger.map'))
        self.command(peer, 15, expect=b'\0\1')

    def test_party_quest(self):
        """队长两图都已解锁，队员只接了绿都。八番街拒绝后仍可选择绿都。"""
        leader, member = self.player('要塞队长'), self.player('要塞队员')
        for peer in (leader, member):
            self.sync(peer, '//level 60')
        self.invite(leader, member)
        self.update([leader, member], 0, bytes([0, 4]) + seats(0, leader, member))
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.executemany('INSERT INTO character_completed_quests SELECT character_id,? '
                           'FROM characters WHERE name=?', [(3901, '要塞队长'), (3907, '要塞队长')])
            db.execute('INSERT INTO character_quests SELECT character_id,3907,1 FROM characters '
                       'WHERE name=?', ('要塞队员',))
        for peer in (leader, member):
            self.send_gm(peer, '//move 3 10')
            self.read(peer, 24)
            peer.send(37, dungeon_gate('map/hendonmyre/west2stranger.map'))
        self.command(leader, 15)
        for peer in (leader, member):
            self.read(peer, 26)
            self.read(peer, 27)
        self.command(leader, 16, struct.pack('<HBB', 60, 0, 0), b'\0\x15')
        self.command(leader, 16, struct.pack('<HBB', 61, 0, 0))
        for peer in (leader, member):
            self.assertEqual(struct.unpack_from('<H', self.read(peer, 28))[0], 61)
            self.read(peer, 29)


if __name__ == '__main__':
    unittest.main()
