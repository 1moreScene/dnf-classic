"""本地原档、独立频道、临时数据库和离屏道具输入联合验证。"""
from contextlib import closing
import csv
import sqlite3
import struct
import subprocess
import unittest
from unittest.mock import patch

import test_dungeon_session as dungeon
from test_characters import ROOT
from test_equipment import right_click
from test_skill_quickslot import key
from reference_dungeon_exe import DungeonMachine, loading_data


class RecoveryPeer(dungeon.characters.Peer):
    """编译与离屏回放并行时，为临时账号注册和登录留出足够时间。"""

    def receive(self):
        """只延长本测试 Python 连接的读取超时，保留频道的全部断言。"""
        self.sock.settimeout(30)
        return super().receive()


class RecoveryChannel(unittest.TestCase):
    """复用首房加载流程，只操作本次创建的测试实例。"""
    for method in ('start', 'stop', 'tearDown', 'peer', 'ui', 'create', 'loading_peer'):
        locals()[method] = getattr(dungeon.DungeonSession, method)

    def setUp(self):
        """只替换本用例的独立协议测试端，结束时恢复原夹具。"""
        self.enterContext(patch.object(dungeon.characters, 'Peer', RecoveryPeer))
        dungeon.DungeonSession.setUp(self)

    def test_server(self):
        """加载期间、等级、复合效果、空间、旧快照与共享冷却拒绝，尾件删除和数据库一致。"""
        rows = [(3, 1000, 2), (41, 1001, 3), (42, 1002, 1), (43, 1013, 2), (44, 1074, 2), (45, 6516, 2)]
        peer, loading = self.loading_peer(materials=rows)
        currency, _ = loading_data(self.root, '加载校验')
        denied = (1, 47, bytes([0, 19, 0]))

        def use(slot, space=0, check=None):
            """用独立的原指令校验计算当前库存值。"""
            if check is None:
                value = DungeonMachine().inventory(currency, [], [(*r, None, 0) for r in rows], 0x5566)
                check = struct.pack('<I', value)
            peer.send(47, struct.pack('<HB', slot, space)+check)
            return peer.receive()

        self.assertEqual(use(3), denied)
        peer.send(40, loading)
        self.assertEqual(peer.receive(), (0, 30, b''))
        for slot, space in [(3, 1), (45, 0), (46, 0), (43, 0), (44, 0)]:
            self.assertEqual(use(slot, space), denied)
        self.assertEqual(use(3), (1, 47, bytes([1, 3, 0, 0])))
        kind, op, body = peer.receive()
        self.assertEqual((kind, op, struct.unpack_from('<HII', body, 3)), (0, 14, (3, 1000, 1)))
        rows[0] = (3, 1000, 1)
        self.assertEqual(use(42, check=loading[:4]), denied)
        self.assertEqual(use(41), denied)
        self.assertEqual(use(42), (1, 47, bytes([1, 42, 0, 0])))
        kind, op, body = peer.receive()
        self.assertEqual((kind, op, struct.unpack_from('<HI', body, 3)), (0, 14, (42, 0xffffffff)))
        rows.pop(2)
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db:
            self.assertEqual(db.execute('SELECT slot,item_id,additional FROM character_items WHERE space=0 AND slot>=3 ORDER BY slot').fetchall(), rows)

    def test_input(self):
        """城镇不扣道具，首房快捷键和右键都等成功回包，连续使用同组只扣一次。"""
        self.create()
        with closing(sqlite3.connect(self.root/'characters.sqlite')) as db, db:
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                           'SELECT character_id,0,?,?,? FROM characters', [(3,1000,2), (4,1002,1), (5,1001,2)])
        first = [key('Digit1', True), key('Digit1', False), dict(type='wait_server')]
        events = dungeon.gate_events()
        events[3:3] = first + [dict(type='checkpoint', name='town')]
        events += [dict(type='click', control='worldmap-dungeon-0'), dict(type='wait_server'),
                   dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                   dict(type='tick', milliseconds=2400), dict(type='tick', milliseconds=16),
                   dict(type='wait_server'), dict(type='tick', milliseconds=16)]
        events += first + right_click(158, 455) + right_click(128, 455)
        events += [dict(type='tick', milliseconds=250), dict(type='checkpoint', name='used')]
        states = self.ui(events, 'recovery')[0]['checkpoints']
        def bag(name):
            """只读取离屏客户端从频道收到的主背包快照。"""
            return states[name]['game_ui']['data']['inventory']['spaces']['0']
        self.assertEqual(bag('town')['3']['additional'], 2)
        self.assertEqual(bag('used')['3']['additional'], 1)
        self.assertNotIn('4', bag('used'))
        self.assertEqual(bag('used')['5']['additional'], 2)
        tags = [v['Play']['tag'] for v in states['used']['audio']['commands'] if 'Play' in v]
        for tag in ('HP_RECOVERED','MP_RECOVERED','ALERT_1'):
            self.assertEqual(tags.count(tag), 1, tags)


class RecoveryRules(unittest.TestCase):
    """从独立 PVF 清单对比 Rust 实际开放集合。"""

    def test_resources(self):
        """只读重建并核对两份资源包，独立解码每个 IMG 的全部帧。"""
        from recovery_resources import prepare
        from reference_npk import decode_pixels, filename_key, parse_img, read_index
        prepare(check=True)
        package = ROOT / 'dnf-client/ImagePacks2/recovery_sprite_common_commoneffect.npk'
        count = 0
        with package.open('rb') as stream:
            entries = read_index(stream, package.stat().st_size, filename_key(ROOT/'raw-exe/DNF.exe'))
            self.assertEqual(len(entries), 4)
            for entry in entries:
                stream.seek(entry['offset'])
                data = stream.read(entry['bytes'])
                img = parse_img(data)
                for index in range(len(img['frames'])):
                    decode_pixels(data, img, index)
                    count += 1
        self.assertEqual(count, 26)

    def test_all_status_visual(self):
        """按原 47F25A 的槽位分派实跑边界，all 跳过指定异常的粒子对象。"""
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EIP, UC_X86_REG_ESI
        m = DungeonMachine()
        for index, target in [(17, 0x47f266), (18, 0x47f51b), (19, 0x47f51b)]:
            m.cpu.reg_write(UC_X86_REG_EBP, m.bp)
            m.cpu.reg_write(UC_X86_REG_ESI, index)
            m.cpu.emu_start(0x47f25a, target, count=3)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), target)

    def test_percentage(self):
        """从原程序 HP、MP 两条换算指令开始，保留 C5C294 朝零取整的边界。"""
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EIP, UC_X86_REG_ESP, UC_X86_REG_FPCW
        for start, end in [(0x47e1cd, 0x47e1e0), (0x47e2cd, 0x47e2e0)]:
            m = DungeonMachine()
            for maximum, expected in [(100,19), (101,20), (1000,199), (827,165), (315,62)]:
                m.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
                m.write_i(m.bp+8, maximum)
                m.write_i(m.bp+12, 20)
                m.cpu.reg_write(UC_X86_REG_EBP, m.bp)
                m.cpu.reg_write(UC_X86_REG_ESP, m.bp-0x1000)
                m.cpu.emu_start(start, end, count=300)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), end)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX), expected)

    def test_runtime(self):
        """覆盖真实角色、异常等级、累计恢复、同队消费和重复消息。"""
        with (ROOT/'docs/pvf-script/items/consumables.tsv').open(encoding='utf-8') as f:
            rows = list(csv.DictReader(f, delimiter='\t'))
        self.assertEqual(len(rows), 377)
        self.assertEqual(sum(row['范围']=='恢复' for row in rows), 109)
        result = subprocess.run(['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
                                 '--config', 'profile.dev.package.dnf-client.opt-level=0',
                                 'test', '--offline', '-p', 'dnf-client', '--lib',
                                 'consumable_recovery', '--', '--ignored', '--nocapture'],
                                cwd=ROOT, stdout=subprocess.PIPE, text=True, encoding='utf-8')
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertIn('dungeon::recovery_test::consumable_recovery ... ok', result.stdout)
