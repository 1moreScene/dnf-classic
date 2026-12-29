"""按原程序的工厂、物品使用分派和库存校验验证疲劳药。只写临时角色库。"""
from contextlib import closing
import mysql_database
import struct
import unittest

import test_booster
import test_dungeon_session
from reference_dungeon_exe import DungeonMachine, loading_data
from test_equipment import right_click
from test_item_hover import OPEN, click
from test_skill_info import press
import test_town_presence


class NativePotion(unittest.TestCase):
    """隔离执行原程序的类型分派，区分命令 32 和 47。"""

    def test_factory(self):
        """核对三项工厂分支、模式和同一派生虚表。"""
        from unicorn.x86_const import UC_X86_REG_ECX
        m = DungeonMachine()
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.write_i(0x108bdd8, m.owner)
        index = m.cpu.mem_read(0x596f2c + 7456 - 0x1c69, 1)[0]
        self.assertEqual(m.read_i(0x596f14 + 4 * index), 0x596bc7)
        self.assertEqual(m.read_i(0x596aa2), 7518)
        self.assertEqual(m.read_i(0x596fe4 + 4 * (2600026 - 0x27ac54)), 0x596bc7)
        self.assertEqual(m.read_i(0xd360f4 + 0xc0), 0x5aacd0)
        for item, kind in [(7456, 11), (7518, 11), (2600026, 23)]:
            m.write_i(m.vector + 0x10, item)
            m.write_i(m.vector + 0xf4, kind)
            for mode, end in [(1, 0x5aad98), (3, 0x5aad32)]:
                m.write_i(m.owner + 0x18, mode)
                m.cpu.reg_write(UC_X86_REG_ECX, m.vector)
                self.assertEqual(m.integer(0x47d840), 2 if kind == 11 else int(mode == 1))
                m.run(0x5aad1f, end, esi=m.vector)


class Potions(unittest.TestCase):
    """临时频道、MySQL、原指令构造的校验值及离屏输入。"""
    for method in ('setUp', 'start', 'stop', 'peer', 'ui', 'seed'):
        locals()[method] = getattr(test_booster.BoosterSession, method)

    def tearDown(self):
        """Windows 要求先关闭测试连接，再由频道夹具回收临时数据库。"""
        if hasattr(self, 'db'):
            self.db.close()
        test_booster.BoosterSession.tearDown(self)

    def prepare(self, rows, used):
        """设置同一游戏日的已用量，累计消耗和增益使用可区分的值。"""
        peer = self.seed([(0, slot, item, count, 0, b'', 0) for slot, item, count in rows])
        self.db = mysql_database.Session(self.root / 'characters.json')
        with self.db:
            self.db.execute('UPDATE characters SET fatigue_day=(UNIX_TIMESTAMP()+7200) DIV 86400,'
                            'used_fatigue=?,cumulative_fatigue=97,fatigue_buff=2', (used,))
        return peer

    def status(self, peer, slot, gained=None):
        """按成功回复的实际值核对，不允许把效果 11 当作经验。"""
        peer.send(32, struct.pack('<H', slot))
        body = b'\0\x13' if gained is None else struct.pack('<BHBIH', 1, slot, 11, gained, 0)
        self.assertEqual(peer.receive(), (1, 32, body))

    def fatigue(self, peer, used):
        """原通知中仅已用值改变。"""
        self.assertEqual(peer.receive(), (0, 36, struct.pack('<4H', used, 156, 97, 2)))

    def cooldown(self, peer, item, seconds):
        """检查原通知 185 按秒发送，容许发包跨过时间边界。"""
        kind, opcode, body = peer.receive()
        self.assertEqual((kind, opcode), (0, 185))
        count, index, left = struct.unpack('<BII', body)
        self.assertEqual((count, index), (1, item))
        self.assertIn(left, range(seconds - 2, seconds + 1))

    def test_direct(self):
        """首堆、7518 的十点和冷却、部分恢复及满值拒绝。"""
        peer = self.prepare([(3, 7518, 1), (41, 7518, 1), (42, 7456, 1),
                             (43, 7456, 1), (44, 7456, 1)], 25)
        test_town_presence.TownPresence.select(self, peer, 0)
        self.status(peer, 41)
        self.status(peer, 3, 10)
        self.fatigue(peer, 15)
        self.cooldown(peer, 7518, 10)
        self.status(peer, 41)
        self.status(peer, 42, 12)
        self.fatigue(peer, 3)
        self.status(peer, 43, 3)
        self.fatigue(peer, 0)
        self.status(peer, 44)
        self.assertEqual(self.db.execute('SELECT slot FROM character_items ORDER BY slot').fetchall(),
                         [(41,), (44,)])

    def test_derived(self):
        """灵药拒绝伪造的首包和直接 32，第二段只补发真实库存，重登后仍有冷却。"""
        peer = self.prepare([(3, 2600026, 2)], 90)
        test_town_presence.TownPresence.select(self, peer, 0)
        currency, _ = loading_data(self.root, '装扮甲')

        def use(count, extra=0):
            """原版库存校验覆盖主背包的剩余数量。"""
            check = DungeonMachine().inventory(currency, [], [(3, 2600026, count, None, 0)], 0x5566)
            peer.send(47, struct.pack('<HBI', 3, 0, check ^ extra))
            return peer.receive()

        self.status(peer, 3)
        denied = (1, 47, b'\0\x13\0')
        self.assertEqual(use(2, 1 << 31), denied)
        self.assertEqual(use(2), (1, 47, b'\1\3\0\0'))
        self.fatigue(peer, 60)
        self.cooldown(peer, 2600026, 86400)
        self.status(peer, 3, 30)
        kind, op, body = peer.receive()
        self.assertEqual((kind, op, struct.unpack_from('<HII', body, 3)), (0, 14, (3, 2600026, 1)))
        self.status(peer, 3)
        self.assertEqual(use(1), denied)
        peer.send(7)
        self.assertEqual(peer.receive(), (1, 7, b'\1\0'))
        peer.roster()
        peer.send(4, b'\0')
        self.assertEqual(struct.unpack_from('<HH', peer.receive()[2], 11), (60, 156))
        peer.read_player_sync()
        self.cooldown(peer, 2600026, 86400)
        self.assertEqual(self.db.execute('SELECT additional FROM character_items').fetchone(), (1,))

    def test_rollback(self):
        """满值、上锁、过期与旧数量拒绝时药剂和冷却均回滚。"""
        peer = self.prepare([(3, 7518, 1)], 0)
        test_town_presence.TownPresence.select(self, peer, 0)
        self.status(peer, 3)
        with self.db:
            self.db.execute('UPDATE characters SET used_fatigue=50')
            self.db.execute('INSERT INTO character_item_locks SELECT character_id,0,3,0 FROM characters')
        self.status(peer, 3)
        with self.db:
            self.db.execute('DELETE FROM character_item_locks')
            self.db.execute('UPDATE character_items SET acquired_at=UNIX_TIMESTAMP()-3*86400')
        self.status(peer, 3)
        with self.db:
            self.db.execute('UPDATE character_items SET acquired_at=UNIX_TIMESTAMP(), additional=2')
        self.status(peer, 3)
        self.assertEqual(self.db.execute('SELECT used_fatigue,additional FROM characters '
                                         'JOIN character_items USING(character_id)').fetchone(), (50, 2))
        self.assertEqual(self.db.execute('SELECT count(*) FROM character_timed_items').fetchone(), (0,))

    def test_dungeon(self):
        """加载期间和首房就绪后都不允许通过命令 32 或 47 绕过城镇限制。"""
        peer, loading = test_dungeon_session.DungeonSession.loading_peer(
            self, materials=[(3, 7456, 1), (4, 2600026, 1)])
        for ready in (False, True):
            if ready:
                peer.send(40, loading)
                self.assertEqual(peer.receive(), (0, 30, b''))
            self.status(peer, 3)
            peer.send(47, struct.pack('<HB', 4, 0) + loading[:4])
            self.assertEqual(peer.receive(), (1, 47, b'\0\x13\0'))
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            self.assertEqual(db.execute('SELECT count(*) FROM character_items').fetchone(), (2,))
            self.assertEqual(db.execute('SELECT used_fatigue FROM characters').fetchone(), (1,))

    def test_long_cooldown(self):
        """灵药使用后同编号第二格同步显示 86400 秒，完整数字局限在本格内。"""
        from reference_characters import region
        from test_mobile_touch import save
        from test_skill_quickslot import ENTER
        from test_town import TownReference, resolve
        from test_ui_runtime import png
        self.prepare([(3, 2600026, 2), (4, 2600026, 2)], 60).close()
        events = ENTER + [save('before', self.root)] + press('Digit1') + [dict(type='wait_server')]
        report, output = self.ui(events, 'fatigue-clock')
        self.assertEqual(report['game_ui']['data']['fatigue']['used'], 30)
        ref = TownReference()
        ref.canvas = bytearray(b''.join(png(self.root/'before.png')[2]))
        ref.sprite('interface/base.img', 84, (114, 441), alpha=128)
        path = 'interface/skillbuywindow.img'
        frames = [61 + int(c) for c in '86400']
        dimensions = [resolve(ref.images['sprite/'+path][1], i)[1] for i in frames]
        widths = [d['canvas_width']-1 for d in dimensions]
        x = 128 - sum(widths)//2
        for frame, width in zip(frames, widths):
            ref.sprite(path, frame, (x, 455 - dimensions[0]['canvas_height']//2))
            x += width
        ref.sprite('interface/option/shortcut.img', 47, (114, 441))
        actual = b''.join(png(output)[2])
        rect = (113, 441, 30, 28)
        self.assertEqual(region(actual, rect), region(ref.canvas, rect))

    def test_entry_after_recovery(self):
        """耗尽后喝灵药再进首房，校验背包余量、进图扣点和累计值。"""
        self.prepare([(3, 2600026, 2)], 156).close()
        events = test_dungeon_session.gate_events()
        events[3:3] = press('Digit1') + [dict(type='wait_server')]
        events += [click('worldmap-dungeon-0'), dict(type='wait_server'),
                   dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                   dict(type='tick', milliseconds=2400), dict(type='tick', milliseconds=16),
                   dict(type='wait_server'), dict(type='tick', milliseconds=16)]
        report, _ = self.ui(events, 'entry')
        self.assertEqual(report['flow']['page'], 'dungeon')
        data = report['game_ui']['data']
        self.assertEqual(data['inventory']['spaces']['0']['3']['additional'], 1)
        self.assertEqual(data['fatigue']['used'], 127)
        self.assertEqual(self.db.execute('SELECT used_fatigue,cumulative_fatigue FROM characters')
                         .fetchone(), (127, 98))

    def test_inputs(self):
        """离屏背包右键和两次快捷键应用真实回包，灵药末件及经验值保持一致。"""
        self.prepare([(3, 7518, 1), (4, 2600026, 1), (41, 7456, 1)], 60).close()
        events = OPEN + [click('inventory:page:1')] + right_click(348, 220)
        for button in ('Digit1', 'Digit2'):
            events += press(button) + [dict(type='wait_server')]
        report, _ = self.ui(events, 'fatigue')
        data = report['game_ui']['data']
        self.assertEqual(data['fatigue']['used'], 8)
        self.assertEqual(data['progress']['experience'], 0)
        self.assertFalse({'3', '4', '41'}.intersection(data['inventory']['spaces']['0']))
        self.assertEqual(self.db.execute('SELECT used_fatigue FROM characters').fetchone(), (8,))
        tags = [c['Play']['tag'] for c in report['audio']['commands'] if 'Play' in c]
        self.assertEqual(tags.count('GET_ITEM'), 3)
