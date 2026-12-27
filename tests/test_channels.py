"""独立核对 Citris 入口表、跨频道隔离和游戏客户端选线。"""
import struct
import sys
import unittest
import zlib

from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

import test_characters as characters
import test_town_presence as town
from reference_pvf import Archive
from test_account import ENTER, WAIT, TAB, click, mark, text
from test_peer_services import exact, packet, relay_endpoint
from viewport import INSET, WIDTH


def directory(p):
    """直接收发入口帧。独立解压、解密，不沿用 Rust 的字段读取或填充。"""
    def request(number, reply):
        """入口帧不消耗游戏序号。"""
        p.sock.sendall(struct.pack('<BBII', 0, number, 10, 0))
        kind, op, length, reserved, ok = struct.unpack('<BBIIB', p.exact(11))
        assert (kind, op, reserved, ok) == (0, reply, 0, 1)
        return p.exact(length - 11)

    init = request(11, 12)
    assert init == bytes(4) + b'20090629 00002'.ljust(32, b'\0')
    cipher = Cipher(algorithms.AES(init[4:20]), modes.ECB())

    def decrypt(data):
        """每个响应使用独立的 AES-ECB 上下文。"""
        decryptor = cipher.decryptor()
        return decryptor.update(data) + decryptor.finalize()

    assert decrypt(request(5, 6)) == bytes(4) + b'KRDNF60-LOCAL123' + bytes(12)
    raw = decrypt(zlib.decompress(request(9, 10))).rstrip(b'\0')
    status = decrypt(zlib.decompress(request(9, 10)))
    groups = decrypt(zlib.decompress(request(1, 3)))
    assert len(groups) % 80 == 0
    assert struct.unpack_from('<I', groups)[0] == 12
    at = 4
    result = {}
    for index in range(12):
        name, count = struct.unpack_from('<20sI', groups, at)
        if index == 0:
            assert (name.rstrip(b'\0'), count) == (b'cain', 2)
        else:
            assert count == 0
        at += 24
        for _ in range(count):
            number, capacity, online, host, port = struct.unpack_from('<20sII16sI', groups, at)
            assert (host.rstrip(b'\0').decode(), port) == p.sock.getpeername()
            result[int(number.rstrip(b'\0'))] = (capacity, online)
            at += 48
    assert not any(groups[at:])
    assert struct.unpack_from('<BBIIB', status) == (0, 9, 11 + len(result)*20, 0, 1)
    for i, (number, (capacity, online)) in enumerate(result.items()):
        assert struct.unpack_from('<HHIIII', status, 11 + 20*i) == (number, 0, online, capacity, 0, 0)
    return raw, result


class Channels(unittest.TestCase):
    """两个真实连接使用同一个临时角色库，测试退出再切换的生命周期。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui
    select = town.TownPresence.select
    cross = town.TownPresence.cross

    def test_directory_and_town(self):
        """未开放频道无法加入。频道隔离街道和邀请，但角色独占租约全服共享。"""
        a, b = self.peer(), self.peer()
        raw, entries = directory(a)
        self.assertEqual(raw, Archive.open(characters.ROOT / 'dnf-client/Script.pvf').read('etc/channel_info.etc').rstrip(b'\0'))
        self.assertEqual(entries, {1: (100, 2), 10: (100, 0)})
        a.roster()
        for name in ('频道甲', '频道乙'):
            self.assertEqual(a.create(name)[0], b'\1')
        b.send(65534, bytes([2]))
        self.assertEqual(b.receive(), (1, 65534, bytes([0, 19])))
        self.assertEqual(b.change_channel(10), '格兰之森 A')
        self.assertEqual(directory(b)[1], {1: (100, 1), 10: (100, 1)})
        self.assertEqual([c['name'] for c in b.roster()], ['频道甲', '频道乙'])
        self.select(a, 0)
        b.send(4, bytes(1))
        self.assertEqual(b.receive(), (1, 4, b'\0\x13'))
        self.select(b, 1)
        street = town.position(474, 326, 2)
        aa = self.cross(a, street, 0, 785, 158)
        self.cross(b, street, 0, 785, 158)
        a.send(10, struct.pack('<HBI', b.actor, 0, 7))
        self.assertEqual(a.receive(), (1, 10, bytes([0, 3, 0])))
        b.send(65534, bytes([1]))
        self.assertEqual(b.receive(), (1, 65534, bytes([0, 19])))
        b.send(7)
        self.assertEqual(b.receive(), (1, 7, b'\1\0'))
        self.assertEqual(b.change_channel(1), '洛兰')
        self.assertEqual(directory(b)[1], entries)
        b.roster()
        self.select(b, 1)
        self.cross(b, street, 0, 785, 158, [(a, aa)])

    def test_relay_switch(self):
        """同一个账号换线后旧连接关闭，旧入场凭据不能登记到任一中继。"""
        p = self.peer()
        user, previous = relay_endpoint(p.login_info)
        ticket = p.ticket
        register = packet(0, user, user)
        data = packet(1, user, user, b'ok')
        expected = packet(3, user, user, b'ok')
        with p.relay(previous) as old:
            old.sendall(register + data)
            self.assertEqual(exact(old, len(expected)), expected)
            p.change_channel(10)
            self.assertEqual(old.recv(1), b'')
        account, current = relay_endpoint(p.login_info)
        self.assertEqual(user, account)
        self.assertNotEqual(previous, current)
        for target in (previous, current):
            with p.relay(target, ticket) as denied:
                denied.sendall(register + data)
                self.assertEqual(denied.recv(1), b'')
        with p.relay(current) as valid:
            valid.sendall(register + data)
            self.assertEqual(exact(valid, len(expected)), expected)

    def test_restore(self):
        """注销后用同账号重新登录，恢复上次选中。切换页取消则保留原频道。"""
        escape = dict(type='key', key='Escape')
        data, _ = self.ui([WAIT, click('choose-channel'), WAIT, dict(type='key', key='ArrowRight'),
                           ENTER, WAIT, escape, text('test'), TAB, text(characters.FIXTURE_PASSWORD),
                           ENTER, WAIT, mark('restored'), ENTER, WAIT,
                           click('choose-channel'), WAIT, click('channel-slot-1'), escape], 'restore')
        self.assertEqual(data['checkpoints']['restored']['flow']['selected_channel'], 10)
        self.assertEqual(data['flow']['page'], 'select')
        self.assertEqual(data['flow']['channel']['number'], 10)

    def test_entry_cursor_and_help(self):
        """从选角到创建、登录、注册和频道，检查普通帧、按下帧和每个频道的提示坐标。"""
        events = [WAIT]

        def check(label):
            """停在空白处超过城镇的空闲时间，按下再松开。"""
            events.extend([dict(type='pointer', x=310, y=75), dict(type='tick', milliseconds=2100),
                           mark(label), dict(type='mouse', down=True), mark(label+'-down'),
                           dict(type='mouse', down=False)])

        check('select')
        events.append(click('create-character'))
        check('create')
        events.extend([click('back'), dict(type='key', key='Escape')])
        check('login')
        events.append(click('open-register'))
        check('register')
        events.extend([click('back-login'), text('test'), TAB, text(characters.FIXTURE_PASSWORD), ENTER, WAIT])
        check('channel')
        for point in (37, 222, 227, 412):
            events.extend([dict(type='pointer', x=point, y=130), mark(str(point))])
        data, _ = self.ui(events, 'cursor')
        points = data['checkpoints']
        for name in ('select', 'create', 'login', 'register', 'channel'):
            self.assertEqual(points[name]['flow']['page'], name)
            for suffix, frame in [('', 62), ('-down', 63)]:
                cursor = points[name+suffix]['ui']['cursor']
                self.assertEqual((cursor['frame'],cursor['visible'],cursor['owns_pointer']), (frame,True,True), name)
        for point, center, dungeon in [(37,130,'艾尔文防线'),(222,130,'艾尔文防线'),(227,320,'格兰之森'),(412,320,'格兰之森')]:
            help_box = points[str(point)]['ui']['help']
            self.assertIn(dungeon, help_box['text'])
            x,y,w,h = help_box['rect']
            self.assertEqual((x+w//2,y+h), (center,121))
            self.assertTrue(-INSET <= x and x+w <= WIDTH-INSET)

    @unittest.skipUnless(sys.platform == 'win32', 'Win32')
    def test_window_banner(self):
        """在同一帧的两侧和中间逐行检查上下边线、透明底色及横幅下边界。"""
        plain, banner = self.root / 'plain.png', self.root / 'banner.png'
        self.ui([WAIT, dict(type='pointer', x=360, y=23),
                 dict(type='checkpoint', name='plain', screenshot=str(plain)),
                 dict(type='pointer', x=360, y=22),
                 dict(type='checkpoint', name='banner', screenshot=str(banner))], 'window')
        before, after = characters.png(plain)[2], characters.png(banner)[2]
        for y in range(24):
            color, alpha = ((229, 204, 154), 191) if y in (0, 22) else ((0, 0, 0), 201 if y < 22 else 0)
            for x in (0, WIDTH//2, WIDTH-1):
                for offset, value in enumerate(color, x * 3):
                    expected = (value * alpha + before[y][offset] * (255 - alpha) + 127) // 255
                    self.assertEqual(after[y][offset], expected, (x, y))

    @unittest.skipUnless(sys.platform == 'win32', 'Win32')
    def test_dungeon_disables_window_banner(self):
        """同一会话中对比副本和重新入城时顶部像素，排除指针绘制区域。"""
        from test_dungeon_session import gate_events, return_to_selection
        peer = self.peer()
        peer.roster()
        peer.create('窗口场景')
        peer.close()
        events = gate_events() + [click('worldmap-start'), WAIT, dict(type='tick', milliseconds=1000),
                                  WAIT, dict(type='tick', milliseconds=2400)]
        for page in ('dungeon', 'town'):
            if page == 'town':
                events += return_to_selection() + [ENTER, WAIT]
            for y in (23, 7):
                name = f'{page}{y}'
                events.extend([dict(type='pointer', x=374, y=y),
                               dict(type='checkpoint', name=name, screenshot=str(self.root / f'{name}.png'))])
        points = self.ui(events, 'window-scene')[0]['checkpoints']
        for page in ('dungeon', 'town'):
            rows = []
            for y in (23, 7):
                name = f'{page}{y}'
                self.assertEqual(points[name]['flow']['page'], page)
                rows.append([row[:WIDTH//2 * 3] for row in characters.png(self.root / f'{name}.png')[2][:24]])
            changed = [y for y in range(24) if rows[0][y] != rows[1][y]]
            self.assertEqual(changed, [] if page == 'dungeon' else list(range(23)), page)

    def test_selection(self):
        """从选角打开、刷新、双击，再从系统菜单换回。"""
        p = self.peer()
        p.roster()
        self.assertEqual(p.create('频道切换')[0], b'\1')
        p.close()
        data, _ = self.ui([WAIT, click('choose-channel'), WAIT, click('channel-refresh'), WAIT,
                           mark('list'), click('channel-slot-10'), click('channel-slot-10'), WAIT,
                           mark('changed'), ENTER, WAIT, mark('town'), dict(type='key', key='Escape'),
                           click('system:channel'), WAIT, mark('again'), click('channel-slot-1'),
                           click('channel-connect'), WAIT, ENTER, WAIT], 'switch')
        points = data['checkpoints']
        self.assertEqual(points['list']['flow']['page'], 'channel')
        self.assertFalse(any(n.startswith('channel-tab-') for n in points['list']['control_names']))
        for hit in points['list']['ui']['hits']:
            x, y, w, h = hit['rect']
            for cx in (65, 135):
                self.assertFalse(x <= cx < x+w and y <= 98 < y+h)
        self.assertEqual([c['number'] for c in points['list']['flow']['channels']], [1, 10])
        self.assertEqual(points['changed']['flow']['channel']['name'], '格兰之森 A')
        self.assertIn('channel-text', points['changed']['control_names'])
        self.assertEqual(points['town']['flow']['channel']['number'], 10)
        self.assertEqual(points['again']['flow']['selected_channel'], 10)
        self.assertEqual(data['flow']['channel']['name'], '洛兰')
        self.assertEqual(data['flow']['page'], 'town')
        self.assertIn('current-channel', data['control_names'])
