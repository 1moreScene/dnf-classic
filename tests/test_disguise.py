"""只读取本机 Citris-60。核对天界地图入口、城镇变身分支、双席通知和触屏输入。"""
from collections import Counter
import json
import os
import time
import re
import struct
import sys
import unittest
from pathlib import Path

from unicorn.x86_const import UC_X86_REG_ECX
from reference_dungeon_exe import DungeonMachine, loading_data
import test_booster
import test_dungeon_session
import test_party
from test_equipment import right_click
from test_item_hover import OPEN as DESKTOP, click
from test_skill_info import press
import test_town_presence as presence
from test_mobile_touch import WAIT, play, save, tick, stick
from test_touch_inventory import FIRST, SECOND, OPEN, tap

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from audit_death_actions import placements, registry
from disguise_resources import Archive, load_sources, prepare


class NativeDisguise(unittest.TestCase):
    """区分归档中存在的文件和有注册编号、地图入口的对象。"""

    def test_gent(self):
        """不依赖曾生成的场景清单，分别扫描原归档与宽屏版。"""
        for client in (load_sources()['client'], ROOT / 'dnf-client'):
            pvf = Archive.open(client / 'Script.pvf')
            world = pvf.read('worldmap/antberr.wdm')
            self.assertEqual(re.search(rb'\[dungeon\](.*?)\[/dungeon\]', world, re.S)[1].split()[::2],
                             [b'80', b'81', b'82'])
            rooms = [path for path in registry(pvf, 'map').values()
                     if re.match(r'map/(outergent|genteastgate|gentsouthgate)/', path)]
            self.assertEqual(len(rooms), 75)
            objects = Counter(i for path in rooms for kind, i in placements(pvf.read(path).decode('cp949'))
                              if kind == 'passiveobject')
            self.assertEqual(sum(objects.values()), 803)
            self.assertEqual(set(objects), {8032, 8033, *range(8180, 8191), 8333, *range(8818, 8823),
                                            *range(8824, 8832), 30519, 30528})
            riding = {path for path in pvf.by_path if '/riding/' in path}
            self.assertEqual(Counter(Path(path).suffix for path in riding),
                             {'.ani': 87, '.act': 26, '.obj': 25, '.atk': 11, '.ptl': 10})
            table = registry(pvf, 'passiveobject')
            self.assertFalse(riding.intersection(table.values()))
            self.assertTrue(all(pvf.read(table[i]) for i in objects))
            for f in pvf.by_path:
                if f not in riding and f.endswith(('.lst', '.map', '.dgn', '.mob', '.stk', '.chr', '.skl',
                                                  '.act', '.ai', '.obj', '.equ', '.etc')):
                    self.assertNotIn(b'riding/', pvf.read(f).lower().replace(b'\\', b'/'), f)

    def test_resources(self):
        """按登记声明和原包字节核查全部目标、待机和移动动画。"""
        prepare(True)

    def test_native_gate(self):
        """执行 58A170 的原许可检查。仅替换客户端全局模式和本地用户对象的取值。"""
        m = DungeonMachine()
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.write_i(0x108bdd8, m.owner)
        m.write_i(0x108c6bc, m.table)
        m.write_i(m.table + 0x2c, m.vector)
        m.cpu.mem_write(0x404470, b'\xb8' + struct.pack('<I', m.vector) + b'\xc3')
        for mode in (1, 2, 3):
            for current in (0, 1, 2):
                m.write_i(m.owner + 0x18, mode)
                m.write_i(m.vector + 0x23c, current)
                self.assertEqual(m.integer(0x58a170), int(mode == 1 and current == 0))

    def test_native_request(self):
        """执行原物品虚表入口，替代公共用药、时钟设置和发包结束，不代写参数或报文。"""
        rows = json.loads((ROOT / 'docs/pvf-script/evidence/disguise.json').read_bytes())
        self.assertEqual(Counter(row['kind'] for row in rows), {'npc': 5, 'monster': 13})
        for row in rows:
            name, number = row['kind'], row['target']
            code = {'npc': 1, 'monster': 2}[name]
            m = DungeonMachine()
            self.assertEqual(m.read_i(0xd37a44 + 0xc4), 0x58a170)
            self.assertEqual(m.read_i(0xd37a44 + 0xc0), 0x58a210)
            m.write_i(m.owner, 0xd37a44)
            m.cpu.mem_write(0x47f700, bytes.fromhex('c20c00'))
            m.cpu.mem_write(0x4b1b50, bytes.fromhex('8b442404 a3') + struct.pack('<I', m.code) + bytes.fromhex('c20400'))
            m.cpu.mem_write(0xb3db10, b'\xc3')
            m.write_i(m.owner + 8 + 0x74, m.vector)
            m.write_i(m.owner + 8 + 0x78, m.vector + 8)
            m.write_i(m.owner + 8 + 0x84, m.vector + 32)
            m.write_i(m.owner + 8 + 0x88, m.vector + 36)
            # 提供原始 UTF-16 字符串，保留 40E870 和 C5BBED 的实际比较。
            m.cpu.mem_write(0xb30c10, bytes.fromhex('8b01 c3'))
            m.write_i(m.vector + 32, m.vector + 64)
            m.write_i(m.vector + 4, row['seconds'])
            m.parts = []
            m.write_i(m.vector, number)
            m.cpu.mem_write(m.vector + 64, (name + '\0').encode('utf-16le'))
            m.cpu.reg_write(UC_X86_REG_ECX, m.owner)
            m.integer(0x58a210, 0, 1, 0)
            self.assertEqual(m.read_i(m.code), 300000)
            self.assertEqual(struct.unpack_from('<H', m.parts[0], 1)[0], 224)
            self.assertEqual(b''.join(m.parts[1:]), struct.pack('<BH', code, number))

    def test_native_movement(self):
        """执行两轴选择与本人判断，核对 NPC 移动取消和怪物动作入口。"""
        for kind, idle, moving in [(1, 0x4b3199, 0x4b32a1), (2, 0x4b31d2, 0x4b32ce)]:
            for x, y in [(4, 4), (3, 4), (4, 2)]:
                m = DungeonMachine()
                m.write_i(0x10dc138, m.owner)
                m.write_i(m.owner + 0x1d0, m.vector)
                m.cpu.mem_write(0x4467f0, bytes.fromhex('31c0 c3'))
                m.cpu.mem_write(0xbc3b60, bytes.fromhex('31c0 c3'))
                m.parts = []
                m.write_i(m.vector + 0x23c, kind)
                m.write_i(m.owner + 0x25c, x)
                m.write_i(m.owner + 0x260, y)
                m.run(0x4b2f2c, idle if x == y == 4 else moving)
                if kind == 1 and (x != 4 or y != 4):
                    self.assertEqual(struct.unpack_from('<H', m.parts[0], 1)[0], 225)
                    self.assertEqual(m.read_i(m.vector + 0x23c), 0)
                else:
                    self.assertFalse(m.parts)


class TownCostume(unittest.TestCase):
    """只在临时数据库创建角色，验证真实频道库存事务与城镇身份。"""
    for method in ('setUp', 'start', 'stop', 'tearDown', 'peer', 'ui', 'seed'):
        locals()[method] = getattr(test_booster.BoosterSession, method)

    for method in ('player', 'invite', 'read', 'command', 'select', 'gate', 'update'):
        locals()[method] = getattr(test_party.PartyTests, method)

    def test_all_items(self):
        """按表真实使用 18 件，逐项核对扣物、冷却、类型、目标和取消后的完整身份。"""
        rows = json.loads((ROOT / 'docs/pvf-script/evidence/disguise.json').read_bytes())
        items = [(slot, row['item'], 1, None, 0) for slot, row in enumerate(rows, 41)]
        user = self.seed([(0, slot, item, 1, 0, b'', 0) for slot, item, *_ in items])
        self.select(user, 0)
        currency, _ = loading_data(self.root, '装扮甲')
        native = DungeonMachine()
        for row in rows:
            with self.subTest(item=row['item']):
                check = native.inventory(currency, [], items, 0x5566)
                slot, item, *_ = items.pop(0)
                self.command(user, 47, struct.pack('<HBI', slot, 0, check), bytes([1, slot, 0, 0]))
                self.assertEqual(struct.unpack_from('<HI', self.read(user, 14), 3), (slot, 0xffffffff))
                timers = self.read(user, 185)
                self.assertIn(dict(struct.iter_unpack('<II', timers[1:]))[item], range(8, 11))
                target = struct.pack('<BH', 1 if row['kind'] == 'npc' else 2, row['target'])
                user.send(224, target)
                self.assertEqual(self.read(user, 2), user.identity[:-15] + target + user.identity[-12:])
                user.send(225)
                self.assertEqual(self.read(user, 2), user.identity)

    def test_party(self):
        """非队长变身后由队长选图。取消选图保留身份，首房发图前清理，双方按真实库存通过加载。"""
        guest = self.seed([(0, 3, 7579, 1, 0, b'', 0)])
        self.select(guest, 0)
        host = self.player('队长')
        users = (host, guest)
        self.invite(host, guest)
        self.update(users, 0, bytes([0, 4]) + test_party.seats(0, *users))
        currency, _ = loading_data(self.root, '装扮甲')
        check = DungeonMachine().inventory(currency, [], [(3, 7579, 1, None, 0)], 0x5566)
        self.command(guest, 47, struct.pack('<HBI', 3, 0, check), bytes([1, 3, 0, 0]))
        self.read(guest, 14)
        self.read(guest, 185)
        monster = struct.pack('<BH', 2, 61732)
        guest.send(224, monster)
        for peer in users:
            self.assertEqual(self.read(peer, 2), guest.identity[:-15]+monster+guest.identity[-12:])
        for peer in users:
            self.gate(peer)
        for cancel in (True, False):
            self.command(host, 15)
            for peer in users:
                self.assertEqual(self.read(peer, 26), bytes(1))
                self.read(peer, 27)
            if cancel:
                host.send(142)
                for peer in users:
                    self.read(peer, 24)
        self.command(host, 16, struct.pack('<HBB', 1, 0, 0))
        self.assertEqual(self.read(guest, 2), guest.identity)
        self.assertEqual(self.read(host, 28), self.read(guest, 28))
        self.assertEqual(self.read(host, 29), self.read(guest, 29))
        for peer, name in zip(users, ['队长', '装扮甲']):
            peer.send(40, DungeonMachine().loading(*loading_data(self.root, name), mask=0x5566))
        for peer in users:
            self.assertEqual(self.read(peer, 30), b'')

    def test_identity(self):
        """错误目标、重复报文、同伴、移动、手动还原、末件及婚纱道具缺省冷却。"""
        owner = self.seed([(0, 3, 7432, 2, 0, b'', 0), (0, 4, 7579, 1, 0, b'', 0)])
        owner.create('观察者', 1)
        other = self.peer()
        other.roster()
        for index, user in enumerate([owner, other]):
            presence.TownPresence.select(self, user, index)
        currency, _ = loading_data(self.root, '装扮甲')
        items = {3: [7432, 2], 4: [7579, 1]}
        npc, monster = struct.pack('<BH', 1, 17), struct.pack('<BH', 2, 61732)

        def use(slot, accepted, extra=0):
            """用当前真实余额计算校验，拒绝时不应发布扣料或外观。"""
            check = DungeonMachine().inventory(currency, [], [(s, i, n, None, 0) for s, (i, n) in items.items() if n], 0x5566)
            owner.send(47, struct.pack('<HBI', slot, 0, check ^ extra))
            if not accepted:
                self.assertEqual(owner.receive(), (1, 47, bytes([0, 19, 0])))
                return
            self.assertEqual(owner.receive(), (1, 47, bytes([1, slot, 0, 0])))
            items[slot][1] -= 1
            item, left = items[slot]
            kind, op, body = owner.receive()
            self.assertEqual((kind, op, struct.unpack_from('<HI', body, 3)), (0, 14, (slot, item if left else 0xffffffff)))
            kind, op, body = owner.receive()
            self.assertEqual((kind, op), (0, 185))
            self.assertIn(dict(struct.iter_unpack('<II', body[1:]))[item], range(8, 11))

        def appearance(value):
            """角色姓名、装备、职业及体力应逐字节保留，只有 USERINFO0 的外观三字节变化。"""
            expected = owner.identity[:-15] + value + owner.identity[-12:]
            self.assertEqual(owner.receive(), (0, 2, expected))
            self.assertEqual(other.receive(), (0, 2, expected))
            self.assertEqual(other.receive(), (0, 3, owner.activity))

        owner.send(224, npc)
        use(3, False, 1 << 31)
        use(3, True)
        owner.send(224, monster)
        owner.send(224, npc)
        appearance(npc)
        owner.send(224, npc)
        use(4, False)
        owner.send(37, presence.position(475, 234, 6))
        appearance(bytes(3))
        owner.send(225)
        use(3, False)
        use(4, True)
        owner.send(224, monster)
        appearance(monster)
        owner.send(37, presence.position(476, 234, 6))
        if os.environ.get('DNF_COS_REALTIME') == '1':
            # 保持旁观者和本人空闲，验证服务器到期独立于本地 E1。
            start = time.monotonic()
            # 原频道 120 秒无通信即断开。只发原心跳，不再提交任何物品、位置或解除请求。
            for offset in range(0, 300, 75):
                time.sleep(max(0, start + offset - time.monotonic()))
                for user in (owner, other):
                    user.send(120)
                    self.assertEqual(user.receive()[:2], (1, 120))
            owner.sock.settimeout(95)
            other.sock.settimeout(95)
            appearance(bytes(3))
            self.assertAlmostEqual(time.monotonic() - start, 300, delta=5)
        else:
            owner.send(225)
            appearance(bytes(3))

    def test_dungeon(self):
        """加载和战斗都不能使用，直接提交 E0 也不能变身。"""
        peer, loading = test_dungeon_session.DungeonSession.loading_peer(self, materials=[(3, 7457, 1)])
        for ready in (False, True):
            if ready:
                peer.send(40, loading)
                self.assertEqual(peer.receive(), (0, 30, b''))
            peer.send(224, struct.pack('<BH', 1, 17))
            peer.send(47, struct.pack('<HB', 3, 0) + loading[:4])
            self.assertEqual(peer.receive(), (1, 47, bytes([0, 19, 0])))

    def test_desktop(self):
        """右键使用 NPC、移动解除、快捷栏使用怪物。"""
        self.seed([(0, 41, 7432, 1, 0, b'', 0), (0, 3, 7579, 1, 0, b'', 0)]).close()
        events = DESKTOP + [click('inventory:page:1')] + right_click(348, 220)
        events += [WAIT, dict(type='wait_status', town_disguise={'Npc': 17}), dict(type='key', key='I')]
        events += [dict(type='key_state', key='ArrowRight', down=True), tick(100), dict(type='key_state', key='ArrowRight', down=False),
                   WAIT, dict(type='wait_status', town_disguise='None')]
        events += press('Digit1') + [WAIT, dict(type='wait_status', town_disguise={'Monster': 61732})]
        report, _ = self.ui(events, 'desktop-disguise')
        self.assertEqual(report['town_disguise'], {'Monster': 61732})
        self.assertFalse({'41', '3'}.intersection(report['game_ui']['data']['inventory']['spaces']['0']))

    def test_entry(self):
        """跨街道保留怪物装扮，进入首房时正常加载角色，不能用第二件。"""
        self.seed([(0, 3, 7579, 2, 0, b'', 0)]).close()
        events = test_dungeon_session.gate_events()
        events[3:3] = press('Digit1') + [WAIT, dict(type='wait_status', town_disguise={'Monster': 61732})]
        events += [dict(type='wait_status', town_disguise={'Monster': 61732}),
                   click('worldmap-dungeon-0'), WAIT, tick(1000), WAIT, tick(2400), tick(16), WAIT, tick(16)]
        events += press('Digit1') + [WAIT]
        report, _ = self.ui(events, 'disguise-entry')
        self.assertEqual(report['flow']['page'], 'dungeon')
        self.assertIn(report['town_disguise'], (None, 'None'))
        self.assertEqual(report['game_ui']['data']['inventory']['spaces']['0']['3']['additional'], 1)

    def check_detail_icon(self, name, index):
        """详情图标按实际宽屏像素坐标核对。五个 NPC 都声明了同一张问号图。"""
        from reference_npk import decode_pixels, filename_key, parse_img, read_index
        from test_ui_runtime import png
        root = ROOT / 'dnf-client'
        manifest = json.loads((root / 'item-info-resources.json').read_bytes())
        key = 'sprite/item/stackable/consumption.img'
        pack, = [p for p in manifest['packages'] if any(e['path'] == key for e in p['entries'])]
        path = root / pack['output']
        with path.open('rb') as stream:
            entries = read_index(stream, path.stat().st_size, filename_key(ROOT / 'raw-exe/DNF.exe'))
            entry, = [e for e in entries if e['path'] == key]
            stream.seek(entry['offset'])
            data = stream.read(entry['bytes'])
        img = parse_img(data)
        frame = img['frames'][index]
        self.assertEqual((frame['color'], frame['width'], frame['height']), (14, 28, 28))
        pixels = decode_pixels(data, img, index)[1]
        rows = png(self.root / ('cos-' + name + '.png'))[2]
        for i, (word,) in enumerate(struct.iter_unpack('<H', pixels)):
            if word & 0x8000:
                expected = bytes(((word >> s & 31) << 3) | ((word >> s & 31) >> 2) for s in (10, 5, 0))
                left = (505 + i % 28) * 3
                self.assertEqual(rows[77 + i // 28][left:left + 3], expected, (name, index, i))

    def test_touch(self):
        """触屏消耗品页原按钮、摇杆和身份回包共用同一人物，不改变快捷技能。"""
        self.seed([(0, 41, 7432, 1, 0, b'', 0), (0, 42, 7579, 1, 0, b'', 0)]).close()
        events = OPEN + tap((17, 125)) + tap(FIRST) + [save('before', self.root)]
        events += tap((610, 365)) + [WAIT, dict(type='wait_status', town_disguise={'Npc': 17})]
        events += tap(SECOND) + [save('blocked', self.root), dict(type='key', key='I'),
                                 tick(560), save('npc', self.root)]
        events += [stick('start'), stick('move', 0, 65), tick(90), stick('end'), WAIT, dict(type='wait_status', town_disguise='None'), tick(600), save('normal', self.root)]
        events += [dict(type='key', key='I')] + tap((17, 125)) + tap(SECOND) + tap((610, 365))
        events += [WAIT, dict(type='wait_status', town_disguise={'Monster': 61732}), dict(type='key', key='I'), tick(560), save('monster', self.root)]
        events += [stick('start'), stick('move', 16, 65), tick(100), save('walk', self.root), stick('end'), WAIT]
        for event in events:
            if 'screenshot' in event:
                event['screenshot'] = str(self.root / ('cos-' + event['name'] + '.png'))
        frames = play(self.root, events, self.address)
        self.assertIn('inventory:touch-use', frames['before']['control_names'])
        self.assertNotIn('inventory:touch-use', frames['blocked']['control_names'])
        self.assertIn('42', frames['blocked']['game_ui']['data']['inventory']['spaces']['0'])
        self.check_detail_icon('before', 336)
        self.check_detail_icon('blocked', 447)
        self.assertNotIn('41', frames['npc']['game_ui']['data']['inventory']['spaces']['0'])
        self.assertNotIn('42', frames['monster']['game_ui']['data']['inventory']['spaces']['0'])
        for key, expected in [('npc', {'Npc': 17}), ('normal', 'None'),
                              ('monster', {'Monster': 61732}), ('walk', {'Monster': 61732})]:
            self.assertEqual(frames[key]['town_disguise'], expected)
            self.assertEqual(frames[key]['game_ui']['hud']['skill_slots'], frames['before']['game_ui']['hud']['skill_slots'])
            self.assertEqual(frames[key]['game_ui']['data']['details'], frames['before']['game_ui']['data']['details'])


if __name__ == '__main__':
    unittest.main()
