"""只验证审阅中新增的交错顺序，使用隔离频道、离屏客户端和原版 HP 指令。"""
from contextlib import closing, contextmanager
import json
import select
import socket
import mysql_database
import struct
import subprocess
import threading
import unittest

from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ESI, UC_X86_REG_ESP
import test_characters as characters
from reference_hp_exe import OriginalHp
import test_character_session as sessions
from test_session_peer import peer_updates
from test_session_status import frame


def native_receive(original, before, maximum, requested):
    """从查找成功处执行至 +410 调用，读取实际参数后执行原基础写入器。"""
    cpu = original.cpu
    base = 0x200e000
    for register, value in [(UC_X86_REG_EBP, base), (UC_X86_REG_ESP, base - 256),
                            (UC_X86_REG_ESI, original.actor), (UC_X86_REG_EBX, 0)]:
        cpu.reg_write(register, value)
    original.write_i(base + 16, requested)
    cpu.emu_start(0x943C52, 0x943C5D, count=16)
    value, source, reset = struct.unpack('<iii', cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP), 12))
    assert source == 0 and value == requested
    return original.run(dict(state=before, environment=dict(maximum=[maximum]),
                             operations=[dict(value=value, reset_synchronization=reset)]))[0]['state']


@contextmanager
def entry_packets(address, defer):
    """让同一批入场进度及详情分别在选角回应和区域应答时到齐。"""
    stop = threading.Event()
    errors = []
    with closing(socket.socket()) as listener:
        listener.bind(('127.0.0.1', 0))
        listener.listen()
        listener.settimeout(8)

        def relay():
            """选角后等级变为五，先后两份详情刻意使用不同 HP 上限，检查旧快照重放。"""
            try:
                client, server = characters.tls_proxy(listener, address)
                with client, server:
                    incoming = bytearray()
                    batch = None
                    while not stop.is_set():
                        for connection in select.select([server, client], [], [], 0.1)[0]:
                            data = connection.recv(65536)
                            if not data:
                                return
                            if connection is client:
                                server.sendall(data)
                                continue
                            incoming.extend(data)
                            while len(incoming) >= 7:
                                kind, opcode, size = struct.unpack_from('<BHI', incoming)
                                if len(incoming) < size:
                                    break
                                packet = bytes(incoming[:size])
                                del incoming[:size]
                                if kind == 1 and opcode == 4:
                                    batch = bytearray()
                                    if defer:
                                        client.sendall(packet)
                                    else:
                                        batch.extend(packet)
                                    continue
                                if batch is None or kind != 0:
                                    client.sendall(packet)
                                    continue
                                body = bytearray((((b << 6) | (b >> 2)) & 255) ^ 0xb5 for b in packet[7:-4])
                                if opcode == 37:
                                    body[0] = 5
                                    packet = frame(opcode, body)
                                if opcode == 2 and body[0] == 0:
                                    body[11 + struct.unpack_from('<I', body, 5)[0]] = 5
                                    batch.extend(frame(2, body))
                                    continue
                                if opcode == 2 and body[0] == 1:
                                    struct.pack_into('<I', body, 13, 100)
                                    batch.extend(frame(2, body))
                                    struct.pack_into('<I', body, 13, 9000)
                                    batch.extend(frame(2, body))
                                    if not defer:
                                        client.sendall(batch)
                                        batch = None
                                elif opcode in (13, 37):
                                    batch.extend(packet)
                                else:
                                    client.sendall(batch + packet)
                                    batch = None
            except Exception as error:
                if not stop.is_set():
                    errors.append(error)

        worker = threading.Thread(target=relay, daemon=True)
        worker.start()
        try:
            yield listener.getsockname()
        finally:
            stop.set()
            worker.join(timeout=9)
            assert not worker.is_alive() and not errors, errors


class EntryReview(unittest.TestCase):
    """使用正式选角、入场和个人信息窗口检查两个 TCP 时序。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui

    def test_drag_during_peer_update(self):
        """同一窗口保持焦点时，正式中继更新属性引起重建，标题拖动仍然有效。"""
        sessions.CharacterSession.prepare(self)
        address = self.address
        with peer_updates(address) as (proxy, observed):
            self.address = proxy
            try:
                report, _ = self.ui([
                    dict(type='wait_server'), dict(type='key', key='Enter'), dict(type='wait_server'),
                    dict(type='key', key='I'), dict(type='pointer', x=440, y=30), dict(type='mouse', down=True),
                    dict(type='wait_status', hp=70, mp=20), dict(type='pointer', x=240, y=100),
                    dict(type='mouse', down=False), dict(type='checkpoint', name='after')], 'peer-drag')
            finally:
                self.address = address
        point = report['checkpoints']['after']
        windows = [w for w in point['game_ui']['manager']['instances'] if w['visible']]
        self.assertEqual([w['position'] for w in windows], [[134, 110]])
        self.assertEqual(point['game_ui']['status'], point['active_character']['status'])
        self.assertTrue(observed and set(observed) == {0}, observed)

    def test_window_focus_capture(self):
        """按住物品栏标题时打开个人信息，失焦的窗口不应在后续重建时恢复拖动。"""
        peer = self.peer()
        peer.roster()
        peer.create('窗口甲')
        peer.close()
        report, _ = self.ui([
            dict(type='wait_server'), dict(type='key', key='Enter'), dict(type='wait_server'),
            dict(type='key', key='I'), dict(type='pointer', x=440, y=30), dict(type='mouse', down=True),
            dict(type='pointer', x=430, y=40), dict(type='checkpoint', name='held'),
            dict(type='key', key='M'), dict(type='pointer', x=240, y=100), dict(type='mouse', down=False),
            dict(type='checkpoint', name='after')], 'focus-capture')
        points = report['checkpoints']
        for checkpoint in ['held', 'after']:
            windows = [w for w in points[checkpoint]['game_ui']['manager']['instances'] if w['visible']]
            self.assertEqual(len(windows), 1 if checkpoint == 'held' else 2)
            bag = next(w for w in windows if w['kind'] == {'Resident': 0})
            self.assertEqual(bag['position'], [324, 50])

    def test_entry_snapshot(self):
        """两种到包时间都只初始化最终快照，个人信息、HUD 和执行器一致。"""
        peer = self.peer()
        peer.roster()
        peer.create('入场甲')
        peer.close()
        address = self.address
        for defer in [False, True]:
            with self.subTest(defer=defer), entry_packets(address, defer) as proxy:
                self.address = proxy
                report, _ = self.ui([dict(type='wait_server'), dict(type='key', key='Enter'),
                                     dict(type='wait_server'), dict(type='key', key='M'),
                                     dict(type='checkpoint', name='after')], f'entry-{defer}')
                point = report['checkpoints']['after']
                status = point['active_character']['status']
                self.assertEqual((status['attributes']['level'], status['hp']['value']), (5, 900))
                states = dict(zip(point['control_names'], point['ui']['states']))
                self.assertEqual(states['hud:level']['text'], 'Lv.5')
                self.assertEqual(states['personal:name']['text'], 'Lv. 5 入场甲')

    def test_relay_final_frame(self):
        """中继已经收齐正文时，即使同轮读到发送端的 FIN，也要交付最后一帧。"""
        peer = self.peer()
        login = peer.login_info
        account, size = struct.unpack_from('<II', login, 6)
        address = login[14:14 + size].decode(), struct.unpack_from('<I', login, 14 + size)[0]
        with peer.relay(address) as receiver:
            register = struct.pack('<HHII', 0, 12, account, account)
            receiver.sendall(register)
            # 使用第二个真实账号，避免中继单账号注册覆盖。
            with closing(mysql_database.Session(self.root / 'characters.json')) as db:
                with db:
                    db.execute("INSERT INTO accounts(account_name,password) SELECT 'review',password FROM accounts WHERE account_name='test'")
            source = self.peer(login=False)
            source.send(0)
            source.send(1, b'\0\0' + characters.wire_string('review') + characters.wire_string(characters.FIXTURE_PASSWORD))
            sender = struct.unpack_from('<I', source.receive()[2], 6)[0]
            with source.relay(address) as writer:
                writer.sendall(struct.pack('<HHII', 0, 12, sender, sender))
                block = struct.pack('<BBIBB', 0, 1, 1, 0, 0)
                message = struct.pack('<HHII', 1, 12 + len(block), sender, account) + block
                # 先通过一包验证两端都已注册，再观察最后一包。
                writer.sendall(message)
                expected = b'\3' + message[1:]
                for last in (False, True):
                    if last:
                        writer.sendall(message)
                        writer.shutdown(socket.SHUT_WR)
                    result = bytearray()
                    while len(result) < len(expected):
                        data = receiver.recv(len(expected) - len(result))
                        self.assertTrue(data)
                        result.extend(data)
                    self.assertEqual(result, expected)


class ActorReview(unittest.TestCase):
    """实际对象接收、延迟同步、技能和命中身份。"""
    @classmethod
    def setUpClass(cls):
        """使用与被验客户端同目录的新增探针。"""
        path = characters.CLIENT.parent / 'examples' / ('session_review_probe' + characters.CLIENT.suffix)
        cls.trace = json.loads(subprocess.check_output([str(path)], cwd=characters.ROOT))

    def test_level_up(self):
        """进度先于详情，重复发包不再恢复，只有存活的副本控制端立即同步。"""
        for event in self.trace['upgrades']:
            with self.subTest(event=event):
                first, repeated = event['steps']
                old = [0 if event['dead'] else 80, 40]
                restore = event['controlling'] and not event['dead']
                self.assertEqual(first['before'], old)
                self.assertEqual(first['after'], event['max'] if restore else old)
                self.assertEqual(repeated, dict(before=old, after=old, sent=[]))
                packets = first['sent']
                self.assertEqual([(p['kind'], p['opcode']) for p in packets],
                                 [(1, 12), (1, 13)] if event['dungeon'] and restore else [])
                if packets:
                    hp, mp = event['max']
                    self.assertEqual(bytes(packets[0]['body']), struct.pack('<HHii', 0x111, 9, hp, old[0]-hp))
                    self.assertEqual(bytes(packets[1]['body']), struct.pack('<HHi', 0x111, 9, mp))

    def test_maximum_change(self):
        """单项上限按最终倍率独立生效，副本非升级、死亡、远端对象不自动补给。"""
        for event in self.trace['upgrades']:
            with self.subTest(event=event):
                old = [0 if event['dead'] else 80, 40]
                if event['controlling'] and not event['dead'] and not event['dungeon']:
                    hp, mp = event['max']
                    self.assertEqual(event['limits'], [[2*hp, old[1]], [2*hp, 2*mp]])
                else:
                    self.assertEqual(event['limits'], [old, old])
                self.assertEqual(event['extra'], [])

    def test_pending_hp(self):
        """正确身份清除待发标记，错误身份保留本机合并通知。"""
        original = OriginalHp()
        for event in self.trace['hp']:
            packet = event['packet']
            valid = packet['identity'] == [0x111, 9]
            with self.subTest(packet=packet):
                self.assertEqual(event['accepted'], valid)
                expected = native_receive(original, event['before'], event['max'], packet['requested']) if valid else event['before']
                self.assertEqual(event['after'], expected)
                self.assertEqual([p['opcode'] for p in event['sent']], [] if valid else [12])

    def test_skill_collection(self):
        """详情增删技能要同时影响输入集合，重复重装不得重复注册。"""
        self.assertEqual(self.trace['duplicate_skill'], [True, True, True])
        for trace in self.trace['skills']:
            with self.subTest(trace=trace):
                self.assertEqual([entry['listed'] for entry in trace], [False, True, True, False, True])
                self.assertFalse(trace[0]['enabled'] or trace[3]['enabled'])
                self.assertTrue(trace[1]['bindings'])
                self.assertTrue(trace[1]['enabled'])
                self.assertEqual(trace[1], trace[4])
                self.assertEqual(trace[1]['total'], trace[2]['total'])

    def test_invalid_pair(self):
        """双方角色颠倒或同对象不能进入双本体回调。"""
        for result in self.trace['hits']:
            self.assertEqual(result, dict(accepted=False, error=None, outputs=0, paused=False))

    def test_peer_replacement(self):
        """同资料不重置，换角色不继承旧确认序号和未交付消息。"""
        state = self.trace['network']
        self.assertTrue(state['repeated']['peers'][0]['ready'])
        self.assertEqual(state['repeated']['pending'], 1)
        self.assertEqual(state['replaced']['pending'], 0)
        self.assertFalse(state['replaced']['peers'][0]['ready'])
        self.assertEqual(state['stale'], 0)
        self.assertTrue(state['duplicate'] and state['empty'])

    def test_nat_cross_reply(self):
        """旧主端口回包不能代替副端口应答，超时轮询优先消费已到的跨端口回复。"""
        self.assertEqual(self.trace['nat'], 2)


if __name__ == '__main__':
    unittest.main()
