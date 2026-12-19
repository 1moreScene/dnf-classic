"""真实频道与离屏角色窗口的等级、转职同步，测试仅修改自己创建的 SQLite。"""
from contextlib import closing, contextmanager
import json
import os
from pathlib import Path
import select
import socket
import sqlite3
import struct
import subprocess
import threading
import unittest

import test_characters as characters
from reference_attribute_growth_exe import OriginalAttributeGrowth
from test_session_status import frame


@contextmanager
def change_during_session(address, database, entry, change, late_identity=False):
    """按客户端请求时序提交角色等级和转职，正常用例原样转发所有服务器通知。"""
    errors = []
    stop = threading.Event()
    with closing(socket.socket()) as listener:
        listener.bind(('127.0.0.1', 0))
        listener.listen()
        listener.settimeout(8)

        def relay():
            """选角列表之后、首次城镇移动之前各改一次，重进保持最终资料。"""
            try:
                client, server = characters.tls_proxy(listener, address)
                with client, server, closing(sqlite3.connect(database)) as db:
                    upstream, downstream = bytearray(), bytearray()
                    selected = 0
                    changed = False
                    actor = None
                    while not stop.is_set():
                        for connection in select.select([client, server], [], [], .1)[0]:
                            raw = connection.recv(65536)
                            if not raw:
                                return
                            if connection is client:
                                upstream.extend(raw)
                                while len(upstream) >= 13:
                                    _, opcode, size = struct.unpack_from('<BHI', upstream)
                                    if len(upstream) < size:
                                        break
                                    selected += opcode == 4
                                    values = None
                                    if opcode == 4 and selected == 1:
                                        values = entry
                                    if opcode == 37 and not changed and (database.parent/'initial.png').exists():
                                        values = change
                                        changed = True
                                    if values:
                                        with db:
                                            assert db.execute('UPDATE characters SET level=?, grow_type=?',
                                                              values).rowcount == 1
                                    server.sendall(upstream[:size])
                                    del upstream[:size]
                                continue
                            if not late_identity:
                                client.sendall(raw)
                                continue
                            downstream.extend(raw)
                            while len(downstream) >= 7:
                                kind, opcode, size = struct.unpack_from('<BHI', downstream)
                                if len(downstream) < size:
                                    break
                                packet = bytes(downstream[:size])
                                del downstream[:size]
                                client.sendall(packet)
                                if (kind, opcode) != (0, 2):
                                    continue
                                body = bytearray((((b << 6) | (b >> 2)) & 255) ^ 0xb5 for b in packet[7:-4])
                                if body[0] == 0:
                                    actor = body
                                if body[0] == 1:
                                    # 唯一改包用例。详情后再发身份，觉醒位和转职位独立。
                                    pos = 9 + struct.unpack_from('<I', actor, 5)[0]
                                    actor[pos+1:pos+3] = bytes([0x11, 60])
                                    client.sendall(frame(2, actor))
            except Exception as error:
                if not stop.is_set():
                    errors.append(error)

        worker = threading.Thread(target=relay, daemon=True)
        worker.start()
        try:
            yield listener.getsockname()
        finally:
            stop.set()
            worker.join(timeout=10)
            assert not worker.is_alive() and not errors, errors


class GrowthSession(unittest.TestCase):
    """比较实际 USERINFO 数据、角色所有者、HUD、城镇头顶和 M 窗口。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui

    @classmethod
    def setUpClass(cls):
        """从实际 PVF 和原指令计算预期，职业名称独立查本客户端字符串表。"""
        tool = Path(os.environ.get('PVF_TOOL', characters.ROOT / 'target/debug/pvf-tool.exe'))
        cls.doc = json.loads(subprocess.check_output([str(tool), 'chr', 'dnf-client/Script.pvf',
                                                      'character/swordman/swordman.chr'], cwd=characters.ROOT))
        cls.original = OriginalAttributeGrowth()
        lines = (characters.ROOT/'dnf-client/Strings/character.txt').read_text(encoding='gbk').splitlines()
        cls.names = dict(line.split('>', 1) for line in lines if line.startswith('growtype_name_'))

    def check_panel(self, point, level, grow_type, awakened=False):
        """比较原机器码的全部基础属性和真实窗口六个成长数值，检查职业与等级文字。"""
        expected = self.original.growth(self.doc, level, grow_type)
        status = point['active_character']['status']
        self.assertEqual(point['game_ui']['status'], status)
        attributes = status['attributes']
        self.assertEqual((attributes['level'], attributes['grow_type']), (level, grow_type))
        self.assertEqual({k: v['base'] for k, v in attributes['values'].items()}, expected)
        states = dict(zip(point['control_names'], point['ui']['states']))
        for control in ['hud:level', 'town-player-level']:
            self.assertEqual(states[control]['text'], f'Lv.{level}')
        self.assertEqual(states['personal:name']['text'], f'Lv.{level:2} 成长甲')
        title = (self.doc['growtypes'][str(grow_type+1)]['awakening_names'][0] if awakened
                 else self.doc['growtype_names'][grow_type])
        self.assertEqual(states['personal:job']['text'], f"[{self.names[title['key']]}]")
        # 同一张地图只变成长，城镇动作和开着的 M 窗口都必须立即重建对应转职层。
        paths = dict(zip(point['control_names'], point['ui']['parameters']))
        layers = {0: [], 1: ['weaponmaster'], 2: [], 3: ['berserker_eye', 'berserker'], 4: ['asura']}
        for prefix in ('appearance-', 'personal:appearance:'):
            actual = [p['parameters']['path'].split('/growtype/')[1].split('/')[0]
                      for name, p in paths.items() if name.startswith(prefix)
                      and '/growtype/' in p['parameters'].get('path', '')]
            self.assertEqual(actual, layers[grow_type], prefix)
        for index, tag in enumerate(['hp max', 'mp max', 'physical attack', 'magical attack',
                                     'physical defense', 'magical defense']):
            text = str(expected[f'[{tag}]'])
            if index < 2:
                self.assertEqual(status[tag[:2]]['value'], expected[f'[{tag}]'])
                text = f'{text}/{text}'
            self.assertEqual(states[f'personal:attribute-value:{index}']['text'], text)
        return status['hp']['value'], status['mp']['value']

    def run_growth(self, entry, change):
        """真实服务器从持久化资料生成更新，开窗期间更新，重进按最终上限初始化。"""
        peer = self.peer()
        peer.roster()
        peer.create('成长甲')
        peer.close()
        original = self.address
        events = [dict(type='wait_server'), dict(type='key', key='Enter'), dict(type='wait_server'),
                  dict(type='key', key='M'), dict(type='checkpoint', name='initial', screenshot=str(self.root/'initial.png'))]
        if change:
            events += [dict(type='key_state', key='ArrowRight', down=True), dict(type='tick', milliseconds=100),
                       dict(type='key_state', key='ArrowRight', down=False),
                       dict(type='wait_status', level=change[0], grow_type=change[1], stats_outdated=False),
                       dict(type='checkpoint', name='updated'), dict(type='key', key='Escape'),
                       dict(type='key', key='Escape'), dict(type='click', control='system:character'), dict(type='wait_server'), dict(type='key', key='Enter'),
                       dict(type='wait_server'), dict(type='key', key='M'), dict(type='checkpoint', name='again')]
        with change_during_session(original, self.root/'characters.sqlite', entry, change, change is None) as proxy:
            self.address = proxy
            try:
                report, _ = self.ui(events, 'growth')
            finally:
                self.address = original
        return report['checkpoints']

    def test_default_weapon_level_up(self):
        """在真实详情重算、重进后检查空武器栏的两项攻击和攻速。"""
        points = self.run_growth((1, 0), (30, 0))
        for name in ['initial', 'updated', 'again']:
            point = points[name]
            level = 1 if name == 'initial' else 30
            self.check_panel(point, level, 0)
            states = dict(zip(point['control_names'], point['ui']['states']))
            self.assertEqual(states['personal:attribute-value:12']['text'], '-3.0%')
            numbers = [int(states[f'personal:attribute-value:{i}']['text']) for i in (6, 7)]
            self.assertEqual(numbers, [13, 12] if level == 1 else [18, 15])

    def test_same_level_transfer(self):
        """六十级鬼泣转为狂战士，城镇当前值跟随升高的 HP 上限和降低的 MP 上限。"""
        points = self.run_growth((60, 2), (60, 3))
        initial = self.check_panel(points['initial'], 60, 2)
        current = self.check_panel(points['updated'], 60, 3)
        again = self.check_panel(points['again'], 60, 3)
        self.assertEqual(current, again)
        self.assertGreater(current[0], initial[0])
        self.assertLess(current[1], initial[1])

    def test_level_boundary(self):
        """从十八级到十九级首次应用转职成长，重进不重复叠加。"""
        points = self.run_growth((18, 1), (19, 1))
        initial = self.check_panel(points['initial'], 18, 1)
        current = self.check_panel(points['updated'], 19, 1)
        self.assertGreater(current[0], initial[0])
        self.assertEqual(current, self.check_panel(points['again'], 19, 1))

    def test_level_and_transfer_together(self):
        """同时降级和转职时，新职业上限仍更高，不能按旧转职与新等级的临时组合扣血。"""
        points = self.run_growth((60, 2), (55, 3))
        initial = self.check_panel(points['initial'], 60, 2)
        current = self.check_panel(points['updated'], 55, 3)
        self.assertGreater(current[0], initial[0])
        self.assertEqual(current, self.check_panel(points['again'], 55, 3))

    def test_identity_after_entry_details(self):
        """入场合并时旧详情不能覆盖更新后的等级、低位转职及高位觉醒名称。"""
        point = self.run_growth((18, 2), None)['initial']
        expected = self.original.growth(self.doc, 60, 1)
        self.assertEqual(self.check_panel(point, 60, 1, True), (expected['[hp max]'], expected['[mp max]']))

    def test_progress_identity_and_details_after_heartbeat(self):
        """独立读取所有原始字段，城镇保活只在已提交等级或转职变化时下发一次。"""
        peer = self.peer()
        peer.roster()
        peer.create('成长甲')
        peer.send(4, b'\0')
        actor = struct.unpack_from('<H', peer.receive()[2], 9)[0]
        peer.read_player_sync()
        peer.send(37, struct.pack('<HHBH', 474, 234, 5, 0))
        self.assertEqual([peer.receive()[1] for _ in range(4)], [3, 12, 23, 24])
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            favor_loaded = False
            for level, growth in [(18, 0), (19, 2), (60, 4), (60, 3), (1, 0)]:
                with db:
                    db.execute('UPDATE characters SET level=?,grow_type=?', (level, growth))
                peer.send(0)
                name = '成长甲'.encode('gbk')
                identity = struct.pack('<BHHI', 0, 1, actor, len(name)) + name
                identity += bytes([0, growth, level]) + bytes(48) + bytes([1]) + bytes(4) + bytes([100]) + bytes(6)
                self.assertEqual(peer.receive(), (0, 2, identity))
                kind, opcode, progress = peer.receive()
                self.assertEqual((kind, opcode, progress[0]), (0, 37, level))
                kind, opcode, details = peer.receive()
                self.assertEqual((kind, opcode, details[0], struct.unpack_from('<H', details, 3)[0]), (0, 2, 1, actor))
                self.assertEqual(self.original.initial({}, raw=details[13:96]+bytes(4)),
                                 self.original.growth(self.doc, level, growth))
                # 首次跨越赠礼等级时会在详情后下发两张表，后续同级转职不能重复初始化。
                if level >= 20 and not favor_loaded:
                    for code, fmt in ((208, '<HH'), (209, '<HB')):
                        kind, opcode, body = peer.receive()
                        self.assertEqual((kind, opcode, struct.unpack_from('<H', body)[0]), (0, code, 38))
                        self.assertEqual(len(dict(struct.iter_unpack(fmt, body[2:]))), 38)
                    favor_loaded = True
                peer.send(0)
        peer.send(7)
        self.assertEqual(peer.receive(), (1, 7, b'\1\0'))


if __name__ == '__main__':
    unittest.main()
