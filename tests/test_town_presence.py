"""城镇视野回归。只连接临时 Rust 服务端，覆盖独立协议和两个正式离屏客户端。"""
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import json
import os
from pathlib import Path
import re
import mysql_database
import struct
import time
import unittest

import test_characters as characters
from viewport import INSET, camera_x


def camera(town):
    """城镇相机先按地图宽度夹紧，再换算到居中界面的逻辑坐标。"""
    x, y = town['camera']
    return camera_x(x, len(town['tiles'])*224) + INSET, y


def position(x, y, direction=5, speed=100):
    """独立写出位置命令，速度保留全部原始位。"""
    return struct.pack('<HHBH', x, y, direction, speed)


def area(actor, number, x, y, direction=5):
    """独立写出通知 23 的完整正文。"""
    return struct.pack('<HBBHHBB', actor, 1, number, x, y, direction, 3)


def users(*rows):
    """从预期的完整位置行构造通知 24，表头仅写一次城镇和区域。"""
    return rows[0][2:4] + struct.pack('<H', len(rows)) + b''.join(row[:2] + row[4:] for row in rows)


def walk(direction, ms):
    """经正式输入、物理积分、松键记录及网络应答走到下一个位置。"""
    key = 'Arrow' + direction
    return [dict(type='key_state', key=key, down=True), dict(type='tick', milliseconds=ms),
            dict(type='key_state', key=key, down=False), dict(type='wait_server')]


# 等到插图和街景标题均已结束，再取整秒，保留悬停三角波的相位。
STREET_WAIT = 6000


def enter_street():
    """首次离开房间，经真实区域确认后推进到正常街景。"""
    return walk('Down', 630) + [dict(type='tick', milliseconds=STREET_WAIT)]


class TownPresence(unittest.TestCase):
    """复用账号注册、临时 TLS 证书、服务端启动和回收夹具。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui

    def select(self, peer, index, *, welcome_frame=characters.WELCOME_FRAME):
        """完整消费选角和私人房间响应，保存服务器的 USERINFO0 供跨连接逐字节比较。"""
        peer.send(4, bytes([index]))
        kind, opcode, selection = peer.receive()
        self.assertEqual((kind, opcode, selection[0]), (1, 4, 1))
        peer.actor = struct.unpack_from('<H', selection, 9)[0]
        packets = peer.read_player_sync()
        peer.identity = packets[4][1]
        peer.details = packets[6][1]
        peer.activity = struct.pack('<BHB', 1, peer.actor, 0)
        peer.send(37, position(474, 234, speed=0))
        room = area(peer.actor, 1, 474, 234)
        self.assertEqual(peer.receive(), (0, 3, peer.activity))
        welcome = peer.receive()
        peer.mail_count = 0
        if welcome[:2] == (0, 99):
            peer.mail_count, = struct.unpack('<h', welcome[2])
            self.assertGreater(peer.mail_count, 0)
            welcome = peer.receive()
        self.assertEqual(welcome, welcome_frame)
        self.assertEqual(peer.receive(), (0, 23, room))
        self.assertEqual(peer.receive(), (0, 24, users(room)))

    def cross(self, peer, gate, number, x, y, others=()):
        """验证过门确认及同区身份、状态顺序，表中取同伴最后一次上报的位置。"""
        peer.send(37, gate)
        target = area(peer.actor, number, x, y)
        peer.send(38, target[2:-1])
        self.assertEqual(peer.receive(), (1, 38, bytes(2)))
        for other, _ in others:
            self.assertEqual(peer.receive(), (0, 2, other.identity))
            self.assertEqual(peer.receive(), (0, 3, other.activity))
        self.assertEqual(peer.receive(), (0, 23, target))
        self.assertEqual(peer.receive(), (0, 24, users(target, *(row for _, row in others))))
        for other, _ in others:
            self.assertEqual(other.receive(), (0, 2, peer.identity))
            self.assertEqual(other.receive(), (0, 3, peer.activity))
            self.assertEqual(other.receive(), (0, 23, target))
        return target

    def test_welcome_from_file(self):
        """在独立工作目录替换提示，核对启动时读取的正文与首个私人房间通知顺序。"""
        self.stop()
        notice = self.root / 'config/welcome.str'
        notice.parent.mkdir()
        text = '入场测试 & BUG 反馈: https://example.com/'
        notice.write_bytes((text + '\r\n').encode('utf-8-sig'))
        self.start('--pvf', str(characters.ROOT/'dnf-client/Script.pvf'), cwd=self.root)
        notice.unlink()
        peer = self.peer()
        peer.roster()
        self.assertEqual(peer.create('提示甲')[0], b'\1')
        self.select(peer, 0, welcome_frame=(0, 12, bytes(3) + characters.wire_string(text)))

    def test_public_area_lifecycle(self):
        """三名角色分两区，验证私人隔离、双向通知、半包、跨区、断线以及同一连接重新选角。"""
        a = self.peer()
        a.roster()
        for job, name in enumerate(['出门甲', '出门乙', '出门丙', '换角丁']):
            self.assertEqual(a.create(name, job)[0], b'\1')
        b, c = self.peer(), self.peer()
        b.roster()
        c.roster()
        for index, peer in enumerate([a, b, c]):
            self.select(peer, index)
        street = position(474, 326, 2)
        self.cross(a, street, 0, 785, 158)
        a.send(37, position(903, 247, 4))
        # 不在传送门上，拒绝后视野和站位必须保持原状，同时作为位置处理屏障。
        a.send(38, area(a.actor, 1, 474, 336)[2:-1])
        self.assertEqual(a.receive(), (1, 38, b'\0\1'))
        aa = area(a.actor, 0, 903, 247, 4)
        bb = self.cross(b, street, 0, 785, 158, [(a, aa)])
        self.cross(c, street, 0, 785, 158, [(a, aa), (b, bb)])
        # 甲只发半个命令头，不补包也应收到乙的移动，随后补齐保活并继续使用原序号。
        header = struct.pack('<BHIIH', 1, 0, 13, 0, a.sequence)
        a.sock.sendall(header[:5])
        a.sequence += 1
        gate = position(1554, 261, 6, 65535)
        b.send(37, gate)
        for peer in [a, c]:
            self.assertEqual(peer.receive(), (0, 22, struct.pack('<H', b.actor) + gate))
        a.sock.sendall(header[5:])
        b.send(38, area(b.actor, 2, 8, 247)[2:-1])
        self.assertEqual(b.receive(), (1, 38, bytes(2)))
        other_area = area(b.actor, 2, 8, 247)
        self.assertEqual(b.receive(), (0, 23, other_area))
        self.assertEqual(b.receive(), (0, 24, users(other_area)))
        for peer in [a, c]:
            self.assertEqual(peer.receive(), (0, 23, other_area))
        b.send(37, position(300, 247))
        b.send(7)
        self.assertEqual(b.receive(), (1, 7, b'\1\0'))
        # 丙回私人房间，甲收到离开目的地，此后丙在房间移动不得再转发。
        back = position(785, 158)
        room = self.cross(c, back, 1, 474, 336)
        self.assertEqual(a.receive(), (0, 22, struct.pack('<H', c.actor) + back))
        self.assertEqual(a.receive(), (0, 23, room))
        c.send(37, position(500, 240))
        self.cross(c, street, 0, 785, 158, [(a, aa)])
        c.close()
        self.assertEqual(a.receive(), (0, 6, struct.pack('<H', c.actor)))
        b.roster()
        self.select(b, 1)
        self.cross(b, street, 0, 785, 158, [(a, aa)])
        b.send(7)
        self.assertEqual(b.receive(), (1, 7, b'\1\0'))
        self.assertEqual(a.receive(), (0, 6, struct.pack('<H', b.actor)))
        old_actor, old_identity = b.actor, b.identity
        b.roster()
        self.select(b, 3)
        self.assertEqual(b.actor, old_actor)
        self.assertNotEqual(b.identity, old_identity)
        self.cross(b, street, 0, 785, 158, [(a, aa)])
        # MySQL 离线改库不推送，使用频道的真实升级提交同步街道观察者。
        from test_chat_gm import ChatGM
        ChatGM().send_gm(b, '//level 19')
        frames = [b.receive() for _ in range(3)]
        updated, = [f for f in frames if f[:2] == (0, 2) and f[2][0] == 0]
        self.assertNotEqual(updated[2], old_identity)
        self.assertEqual(a.receive(), updated)
        self.assertEqual(a.receive(), (0, 3, b.activity))
        self.assertEqual([op for k, op, _ in frames if op in (2, 37)], [37, 2, 2])
        b.close()
        self.assertEqual(a.receive(), (0, 6, struct.pack('<H', old_actor)))

    def test_six_jobs_share_the_normal_layer(self):
        """六个职业在同一条街按脚底 Y 遮挡，多个远端的外观、动画和朝向互相独立。"""
        creator = self.peer()
        creator.roster()
        names = ['街道甲', '街道乙', '街道丙', '街道丁', '街道戊', '街道己']
        for job, name in enumerate(names):
            self.assertEqual(creator.create(name, job)[0], b'\1')
        others = []
        positions = [(480, 277), (585, 215), (682, 267), (898, 218), (998, 271)]
        for job, (x, y) in enumerate(positions, 1):
            player = creator if job == 1 else self.peer()
            player.roster()
            self.select(player, job)
            self.cross(player, position(474, 326, 2), 0, 785, 158, others)
            direction = 6 if x < 785 else 4
            update = position(x, y, direction)
            player.send(37, update)
            player.send(15)
            self.assertEqual(player.receive(), (1, 15, b'\0\1'))
            for other, _ in others:
                self.assertEqual(other.receive(), (0, 22, struct.pack('<H', player.actor) + update))
            others.append((player, area(player.actor, 0, x, y, direction)))
        events = [dict(type='wait_server'), dict(type='key', key='Enter'), dict(type='wait_server'),
                  dict(type='checkpoint', name='private')] + enter_street() + walk('Down', 600)
        events += [dict(type='checkpoint', name='street')] + walk('Up', 630)
        events += [dict(type='checkpoint', name='returned')] + walk('Up', 520) + walk('Down', 490) + walk('Down', 600)
        report, screenshot = self.ui(events, 'six-jobs')
        for stage in ['private', 'returned']:
            room = report['checkpoints'][stage]
            self.assertEqual(room['town']['entry']['area'], 1)
            self.assertFalse(room['town']['players'])
            self.assertFalse(any(name in control for name in names[1:] for control in room['control_names']))
        self.assertEqual(len(report['town']['players']), 5)
        self.assertEqual(report['checkpoints']['street']['town']['players'], report['town']['players'])
        layers = []
        for job, name in enumerate(names):
            if job:
                player = report['town']['players'][str(others[job-1][0].actor)]
                self.assertEqual(player['character']['job'], job)
                self.assertEqual(player['motion']['facing'], 'Right' if positions[job-1][0] < 785 else 'Left')
            indices = [i for i, control in enumerate(report['control_names'])
                       if control.startswith('appearance-') and f'-{name}-' in control]
            self.assertGreater(len(indices), 1)
            layers.append((min(indices), positions[job-1][1] if job else 247))
        self.assertEqual([y for _, y in sorted(layers)], sorted(y for _, y in layers))
        if folder := os.environ.get('DNF_TOWN_CAPTURE'):
            output = Path(folder)
            output.mkdir(parents=True, exist_ok=True)
            (output/'six-jobs.png').write_bytes(screenshot.read_bytes())

    def test_two_clients(self):
        """两个正式客户端从房间走上街，先到者看增量，后到者看快照，各自移动、停下和退出。"""
        creator = self.peer()
        creator.roster()
        self.assertEqual(creator.create('街道甲', 0)[0], b'\1')
        self.assertEqual(creator.create('街道乙', 1)[0], b'\1')
        creator.close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=19 WHERE name=?', ('街道乙',))
        ready = self.root/'ready.png'
        together = self.root/'together.png'
        start = [dict(type='wait_server')]
        enter = [dict(type='key', key='Enter'), dict(type='wait_server'), dict(type='checkpoint', name='room')]
        first = start + enter + enter_street() + walk('Down', 600) + walk('Left', 600) + [
            dict(type='checkpoint', name='alone', screenshot=str(ready)),
            dict(type='wait_status', town_players=1, town_player='街道乙', target=[785, 247]),
            dict(type='tick', milliseconds=300), dict(type='checkpoint', name='moving'),
            dict(type='tick', milliseconds=400), dict(type='tick', milliseconds=16),
            dict(type='checkpoint', name='both', screenshot=str(together)),
        ] + walk('Right', 600) + [dict(type='wait_status', town_players=0), dict(type='checkpoint', name='left')]
        second = start + [dict(type='key', key='ArrowRight')] + enter + enter_street() + [
            dict(type='checkpoint', name='snapshot'),
        ] + walk('Down', 600) + [
            dict(type='wait_status', town_players=1, town_player='街道甲', target=[785, 247]),
            dict(type='tick', milliseconds=200), dict(type='checkpoint', name='moving'),
            dict(type='key', key='Escape'), dict(type='click', control='system:character'), dict(type='wait_server'),
        ]
        with ThreadPoolExecutor(max_workers=2) as pool:
            waiter = pool.submit(self.ui, first, 'first')
            deadline = time.monotonic() + 15
            while not ready.exists() and not waiter.done() and time.monotonic() < deadline:
                time.sleep(.01)
            if waiter.done():
                waiter.result()
            self.assertTrue(ready.exists())
            later = pool.submit(self.ui, second, 'second')
            a, _ = waiter.result()
            b, _ = later.result()
        self.assertEqual(b['flow']['page'], 'select')
        sa, sb = a['checkpoints'], b['checkpoints']
        for state in [sa['room'], sb['room'], sa['alone'], sa['left']]:
            self.assertFalse(state['town']['players'])
            # 远端控件在前缀后带角色编号，本人的 town-player-rank-glow 也有三个连字符。
            self.assertFalse([n for n in state['control_names'] if re.match(r'town-player-[0-9]+-', n)])
        for state, name, job, level in [(sa['both'], '街道乙', 1, 19), (sb['snapshot'], '街道甲', 0, 1)]:
            [(actor, remote)] = state['town']['players'].items()
            self.assertNotEqual(int(actor), state['town']['entry']['actor_id'])
            self.assertEqual(remote['character']['job'], job)
            controls = dict(zip(state['control_names'], state['ui']['states']))
            self.assertEqual(controls[f'town-player-{actor}-name']['text'], name)
            self.assertEqual(remote['character']['level'], level)
            # 94F2F0 定时轮换等级和段位，两名玩家在同一客户端应始终使用相同的显示模式。
            if 'town-player-level' in controls:
                self.assertEqual(controls[f'town-player-{actor}-level']['text'], f'Lv.{level}')
                self.assertNotIn(f'town-player-{actor}-rank', controls)
            else:
                self.assertIn('town-player-rank', controls)
                self.assertTrue(controls[f'town-player-{actor}-rank']['visible'])
                self.assertTrue(controls[f'town-player-{actor}-rank-glow']['visible'])
                self.assertNotIn(f'town-player-{actor}-level', controls)
            self.assertEqual([n for n in controls if n.startswith('town-player-') and n.endswith('circle')], ['town-player-circle'])
            layers = [s for n, s in controls.items() if n.startswith(f'appearance-{actor}-{name}-')]
            self.assertGreater(len(layers), 1)
            cx, cy = camera(state['town'])
            x, y = remote['player']['previous_position']
            self.assertTrue(all(s['position'] == [x-cx, y+120-cy] for s in layers))
        self.assertEqual(sa['alone']['town']['camera'], sa['both']['town']['camera'])
        self.assertEqual(sa['alone']['town']['player'], sa['both']['town']['player'])
        self.assertEqual(next(iter(sb['snapshot']['town']['players'].values()))['player']['target'], [651, 247])
        for state in (sa['moving'], sb['moving']):
            actor, remote = next(iter(state['town']['players'].items()))
            self.assertTrue(remote['motion']['moving'])
            group = {'Object': [int(actor), 0]}
            self.assertEqual([c['Play']['tag'] for c in state['audio']['commands']
                              if c.get('Play',{}).get('group') == group], ['WALK_STONE_LOOP'])
            self.assertNotEqual(remote['player']['previous_position'], remote['player']['target'])
        stopped = next(iter(sa['both']['town']['players'].values()))
        self.assertFalse(stopped['motion']['moving'])
        remote_id = int(next(iter(sa['both']['town']['players'])))
        self.assertIn({'Stop': {'Object': [remote_id, 0]}}, sa['both']['audio']['commands'])
        self.assertEqual(stopped['player']['previous_position'], [785, 247])
        if folder := os.environ.get('DNF_TOWN_CAPTURE'):
            output = Path(folder)
            output.mkdir(parents=True, exist_ok=True)
            (output/'together.png').write_bytes(together.read_bytes())
            (output/'checkpoints.json').write_text(json.dumps([sa, sb], ensure_ascii=False), encoding='utf-8')
