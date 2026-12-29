"""消耗品的实际频道入口，临时角色、原程序库存校验和持久状态。"""
import struct
import unittest

import test_consumable_recovery as recovery
import test_fatigue_potion as town
from reference_dungeon_exe import DungeonMachine, loading_data


class Dungeon(unittest.TestCase):
    """通过加载校验后逐件使用，不复用前一件的库存校验值。"""
    for method in ('setUp', 'start', 'stop', 'tearDown', 'peer', 'ui', 'create', 'loading_peer'):
        locals()[method] = getattr(recovery.RecoveryChannel, method)

    def test_effects(self):
        """霸体、两段恢复、冷却和透明均只扣一件，10 组冷却互斥，城镇药留在原槽。"""
        self.check_use([1142, 2600022, 7175, 7176, 2600021, 2600027, 1174], 1174)

    def test_coins(self):
        """三种硬币的资格、真实槽和冷却组由频道独立检查。"""
        self.check_use([1047, 7575, 2600011, 1142], 1142)

    def test_silence(self):
        """10 组首件可用，城镇药在副本拒绝。"""
        self.check_use([1177, 2600025], 2600025)

    def test_mind(self):
        """精神支配解除药与沉默解除药共用 10 组。"""
        self.check_use([1174, 1177], 1177)

    def check_use(self, ids, denied):
        """逐件复算校验值，最后一件必须拒绝。"""
        rows = [(41 + n, i, 1) for n, i in enumerate(ids)]
        peer, loading = self.loading_peer(materials=rows, level=60)
        currency, _ = loading_data(self.root, '加载校验')
        peer.send(40, loading)
        self.assertEqual(peer.receive(), (0, 30, b''))
        while rows:
            slot, item, _ = rows[0]
            check = DungeonMachine().inventory(currency, [], [(*r, None, 0) for r in rows], 0x5566)
            peer.send(47, struct.pack('<HBI', slot, 0, check))
            if item == denied:
                self.assertEqual(peer.receive(), (1, 47, bytes([0, 19, 0])))
                break
            self.assertEqual(peer.receive(), (1, 47, bytes([1, slot, 0, 0])), item)
            kind, op, body = peer.receive()
            self.assertEqual((kind, op, struct.unpack_from('<HI', body, 3)), (0, 14, (slot, 0xffffffff)))
            rows.pop(0)


class Town(unittest.TestCase):
    """城镇物品必须使用各自的原命令。"""
    for method in ('setUp', 'start', 'stop', 'tearDown', 'peer', 'ui', 'seed', 'prepare', 'cooldown', 'status'):
        locals()[method] = getattr(town.Potions, method)

    def test_revival(self):
        """核对面额、效果编号、余额通知和末件，重复请求不得再加。"""
        peer = self.prepare([(41, 42, 1), (42, 7180, 1), (43, 7181, 1)], 20)
        town.test_town_presence.TownPresence.select(self, peer, 0)
        sql = 'SELECT revival_coins FROM character_progress'
        total = self.db.execute(sql).fetchone()[0]
        for slot, effect, amount in [(41, 21, 1), (42, 13, 1), (43, 13, 5)]:
            peer.send(32, struct.pack('<H', slot))
            self.assertEqual(peer.receive(), (1, 32, struct.pack('<BHBIH', 1, slot, effect, amount, 0)))
            total += amount
            kind, op, body = peer.receive()
            self.assertEqual((kind, op, struct.unpack_from('<HII', body, 3)), (0, 14, (1, 1, total)))
            self.status(peer, slot)
            self.assertEqual(self.db.execute(sql).fetchone()[0], total)

    def test_town_shortcut(self):
        """从快捷栏使用末件硬币册与两次强化药，核对客户端余额和冷却期间的库存。"""
        from test_booster import OPEN, press
        self.prepare([(3, 7181, 1), (4, 2600025, 2)], 20).close()
        balance = self.db.execute('SELECT revival_coins FROM character_progress').fetchone()[0]
        events = list(OPEN)
        for button in ('Digit1', 'Digit2', 'Digit2'):
            events += press(button) + [dict(type='wait_server')]
        report, _ = self.ui(events, 'town_shortcut')
        bag = report['game_ui']['data']['inventory']['spaces']['0']
        self.assertNotIn('3', bag)
        self.assertEqual(bag['4']['additional'], 1)
        self.assertEqual(bag['1']['additional'], balance + 5)
        self.assertEqual(self.db.execute('SELECT revival_coins FROM character_progress').fetchone(), (balance + 5,))
        self.assertEqual(self.db.execute('SELECT additional FROM character_items WHERE item_id=2600025').fetchone(), (1,))

    def test_upgrade_potion(self):
        """强化药只有一次命令 47，重复用药必须回滚，重登仍发送两项计时。"""
        peer = self.prepare([(3, 2600025, 2)], 20)
        town.test_town_presence.TownPresence.select(self, peer, 0)
        currency, _ = loading_data(self.root, '装扮甲')
        self.status(peer, 3)

        def timed():
            """剩余秒数和原物品编号同时成立。"""
            self.cooldown(peer, 2600025, 1800)
            kind, op, body = peer.receive()
            n, item, left = struct.unpack('<BII', body)
            self.assertEqual((kind, op, n, item), (0, 188, 1, 2600025))
            self.assertIn(left, range(1798, 1801))

        for count in [2, 1]:
            check = DungeonMachine().inventory(currency, [], [(3, 2600025, count, None, 0)], 0x5566)
            peer.send(47, struct.pack('<HBI', 3, 0, check))
            if count == 1:
                self.assertEqual(peer.receive(), (1, 47, bytes([0, 19, 0])))
                break
            self.assertEqual(peer.receive(), (1, 47, bytes([1, 3, 0, 0])))
            kind, op, body = peer.receive()
            self.assertEqual((kind, op, struct.unpack_from('<HII', body, 3)), (0, 14, (3, 2600025, 1)))
            timed()
        self.assertEqual(self.db.execute('SELECT additional FROM character_items WHERE item_id=2600025').fetchone(), (1,))
        peer.send(7)
        self.assertEqual(peer.receive(), (1, 7, bytes([1, 0])))
        peer.roster()
        peer.send(4, bytes([0]))
        self.assertEqual(peer.receive()[:2], (1, 4))
        peer.read_player_sync()
        timed()

    def test_lottery(self):
        """原命令 29 处理两种罐，失败时保留原物品，强化等级落到真实装备。"""
        rows = [(41, 7000, 1), (42, 7110, 2), (43, 7038, 1), (44, 7070, 1),
                (45, 7106, 1), (46, 100000000, 1)]
        peer = self.prepare(rows, 20)
        town.test_town_presence.TownPresence.select(self, peer, 0)

        def next_frame():
            """允许在本角色的回复前后收到已提交的频道公告。"""
            frame = peer.receive()
            while frame[:2] == (0, 86):
                self.assertEqual(frame[2][:2], bytes([2, 1]))
                frame = peer.receive()
            return frame

        for slot in (43, 44, 45, 46):
            peer.send(29, struct.pack('<H', slot))
            self.assertEqual(next_frame(), (1, 29, bytes([0, 17])))
        peer.send(170, struct.pack('<H', 42))
        self.assertEqual(next_frame(), (1, 170, bytes([0, 17])))
        for slot in (41, 42, 42):
            peer.send(29, struct.pack('<H', slot))
            kind, op, body = next_frame()
            self.assertEqual((kind, op, body[0]), (1, 29, 1), (slot, body))
            ok, src, dst, item, count, durability, attr, typ, val = struct.unpack('<BHHIIHBBH', body)
            self.assertEqual(src, slot)
            self.assertGreater(item, 0)
            self.assertLessEqual(attr, 10 if slot == 42 else 0)
            while True:
                kind, op, body = next_frame()
                self.assertEqual((kind, op), (0, 14))
                if body[0] == 0:
                    break
            record = self.db.execute('SELECT additional,durability,attribute,enhance_type,enhance_value '
                                     'FROM character_items WHERE item_id=? AND slot=?', (item, dst)).fetchone()
            self.assertEqual(record, (count, durability, attr, typ, val))
        self.assertEqual(self.db.execute('SELECT slot,item_id,additional FROM character_items WHERE '
                         'space=0 AND slot BETWEEN 43 AND 46 ORDER BY slot').fetchall(), rows[2:])

    def test_skill_reset(self):
        """首次使用返还已花 SP，随后重置不重复增加，SP 书的永久值不丢失。"""
        peer = self.prepare([(41, 1031, 1), (42, 3, 1), (43, 28, 1), (44, 109, 1), (45, 1038, 1)], 20)
        with self.db:
            self.db.execute('DELETE FROM character_skills WHERE character_id=1')
        town.test_town_presence.TownPresence.select(self, peer, 0)
        for slot, amount in [(41, 5), (45, 20)]:
            peer.send(32, struct.pack('<H', slot))
            self.assertEqual(peer.receive(), (1, 32, struct.pack('<BHBIH', 1, slot, 0, amount, 0)))
        peer.send(31, bytes([5]))
        self.assertEqual(peer.receive(), (1, 31, bytes([1, 0, 0, 0, 5, 1])))
        self.assertEqual(self.db.execute('SELECT skill_points FROM character_progress').fetchone(), (0,))
        for slot in [42, 43, 44]:
            peer.send(32, struct.pack('<H', slot))
            self.assertEqual(peer.receive(), (1, 32, struct.pack('<BHBIH', 1, slot, 10, 0, 0)))
            kind, op, body = peer.receive()
            self.assertEqual((kind, op, struct.unpack_from('<H', body)[0]), (0, 19, 25))
            self.assertGreater(body[2], 0)
            self.status(peer, slot)
            self.assertEqual(self.db.execute('SELECT skill_points FROM character_progress').fetchone(), (25,))

    def test_jar_window(self):
        """真实右键开启，可取消计时，只有到期才提交，确认后不能重复抽取。"""
        from test_booster import OPEN, checkpoint, click, right_click
        self.seed([(0, 41, 7110, 2, 0, b'', 0)]).close()
        events = OPEN + [click('inventory:page:1')] + right_click(348, 220)
        events += [checkpoint('first'), click('dialog-cancel'), dict(type='tick', milliseconds=5100)]
        events += right_click(348, 220)
        events += [dict(type='tick', milliseconds=4900), checkpoint('wait'),
                   dict(type='tick', milliseconds=120), dict(type='wait_server'),
                   checkpoint('prize'), click('dialog-ok'), checkpoint('done')]
        points = self.ui(events, 'jar')[0]['checkpoints']
        for key in ['first', 'wait', 'prize', 'done']:
            count = points[key]['game_ui']['data']['inventory']['spaces']['0']['41']['additional']
            self.assertEqual(count, 2 if key in ('first', 'wait') else 1)
        self.assertIn('lottery:icon', points['prize']['control_names'])
        self.assertNotIn('lottery:icon', points['done']['control_names'])

    def test_megaphone(self):
        """三个角色分两个频道，服务器喇叭跨频道，频道喇叭只到同线，类型必须匹配库存。"""
        peer = self.prepare([(41, 36, 1), (42, 37, 1), (43, 1120, 1)], 20)
        for name in ('同线听众', '跨线听众'):
            self.assertEqual(peer.create(name)[0], bytes([1]))
        nearby, other = self.peer(), self.peer()
        nearby.roster()
        other.roster()
        town.test_town_presence.TownPresence.select(self, other, 2)
        for member, index in ((peer, 0), (nearby, 1)):
            member.change_channel(10)
            member.roster()
            town.test_town_presence.TownPresence.select(self, member, index)
        text = '测试'.encode('gbk')
        for kind, slot in [(15, 43), (14, 41), (13, 41), (14, 42)]:
            peer.send(17, struct.pack('<BHII', kind, 0, slot, len(text)) + text)
            if kind == 15 or (kind == 14 and slot == 41):
                self.assertEqual(peer.receive(), (1, 17, bytes([0, 8])))
                continue
            frames = [peer.receive(), peer.receive()]
            self.assertCountEqual([f[:2] for f in frames], [(0, 130), (0, 14)])
            notice = next(f[2] for f in frames if f[1] == 130)
            self.assertEqual(notice[:2], bytes([kind, 10]))
            self.assertTrue(notice.endswith(struct.pack('<I', len(text)) + text))
            self.assertEqual(nearby.receive(), (0, 130, notice))
            if kind == 13:
                self.assertEqual(other.receive(), (0, 130, notice))
        # 退回选角的应答作为读屏障。另一频道此前不应收到类型 14。
        other.send(7)
        self.assertEqual(other.receive(), (1, 7, bytes([1, 0])))
        self.assertEqual(self.db.execute('SELECT item_id FROM character_items WHERE slot>=41').fetchall(), [(1120,)])

    def test_reset_window(self):
        """洗点确认可以取消，再次右键和确认只消耗一个。"""
        from test_booster import OPEN, checkpoint, click, right_click
        self.seed([(0, 41, 3, 2, 0, b'', 0)]).close()
        use = right_click(348, 220)
        events = OPEN + [click('inventory:page:1')] + use
        events += [checkpoint('first'), click('dialog-cancel'), checkpoint('cancel')] + use
        events += [click('dialog-ok'), dict(type='wait_server'), checkpoint('done')]
        points = self.ui(events, 'reset')[0]['checkpoints']
        self.assertIn('dialog-ok', points['first']['control_names'])
        self.assertNotIn('dialog-ok', points['cancel']['control_names'])
        for key in ('cancel', 'done'):
            amount = points[key]['game_ui']['data']['inventory']['spaces']['0']['41']['additional']
            self.assertEqual(amount, 2 if key == 'cancel' else 1)

    def test_megaphone_window(self):
        """两个喇叭均能打开原输入框，退出编辑不扣物品。"""
        from test_booster import OPEN, checkpoint, click, right_click
        self.seed([(0, 41, 36, 2, 0, b'', 0), (0, 42, 37, 2, 0, b'', 0)]).close()
        wait = dict(type='wait_server')
        events = [wait, click('choose-channel'), wait, click('channel-slot-10'), click('channel-connect')]
        events += OPEN + [click('inventory:page:1')]
        for slot, x in [('41', 348), ('42', 378)]:
            events += right_click(x, 220) + [checkpoint(slot)] + [dict(type='key', key='Escape')] + [checkpoint('cancel' + slot)]
        events += right_click(348, 220) + [dict(type='commit', text='喇叭实测'), dict(type='key', key='Enter'),
            dict(type='wait_status', chat_last='装扮甲 : 喇叭实测'), dict(type='tick', milliseconds=200),
            checkpoint('broadcast')]
        points = self.ui(events, 'megaphones')[0]['checkpoints']
        self.assertEqual(points['broadcast']['game_ui']['data']['inventory']['spaces']['0']['41']['additional'], 1)
        for slot in ('41', '42'):
            self.assertIn('chat:input:edit', points[slot]['control_names'])
            cancel = points['cancel' + slot]
            self.assertNotIn('chat:input:edit', cancel['control_names'])
            self.assertEqual(cancel['game_ui']['data']['inventory']['spaces']['0'][slot]['additional'], 2)

    def test_lottery_full(self):
        """装备栏满时不扣罐和覆盖装备。"""
        import mysql_database
        peer = self.seed([(0, 41, 7110, 1, 0, b'', 0)] +
                         [(0, slot, 20001, 1, 1, b'', 0) for slot in range(9, 41)])
        town.test_town_presence.TownPresence.select(self, peer, 0)
        peer.send(29, struct.pack('<H', 41))
        self.assertEqual(peer.receive(), (1, 29, bytes([0, 4])))
        self.db = mysql_database.Session(self.root / 'characters.json')
        self.assertEqual(self.db.execute('SELECT item_id,count(*) FROM character_items WHERE slot>=9 '
                                        'GROUP BY item_id ORDER BY item_id').fetchall(), [(7110, 1), (20001, 32)])


class NativeCoin(unittest.TestCase):
    """在原映像隔离执行余数与浮点比较。"""

    def test_boundary(self):
        """脚本阈值本身成功，下一毫秒失败，使用有符号 32 位时间。"""
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI
        x = DungeonMachine()
        x.cpu.reg_write(UC_X86_REG_EBP, x.bp)
        x.cpu.reg_write(UC_X86_REG_EBX, x.obj)
        for limit in (50, 70):
            x.cpu.mem_write(x.obj + 0x214, struct.pack('<f', limit))
            for time, good in [(limit, 1), (limit + 1, 0), (100, 1), (0xffffffff, 1)]:
                x.cpu.reg_write(UC_X86_REG_EDI, time)
                x.cpu.emu_start(0x593681, 0x5936bf, count=40)
                self.assertEqual(x.cpu.mem_read(x.bp + 0x13, 1)[0], good)


class Catalog(unittest.TestCase):
    """用项目 PVF 校验清单归属和原包重封结果。"""

    def test_deferred(self):
        """每个受限编号必须存在于 STK 注册表并匹配正文，含单列宠物和部分奖池。"""
        import csv
        import hashlib
        from consumable_research import Archive, ROOT, REGISTRIES, declarations, registry
        archive = Archive((ROOT / 'dnf-client/Script.pvf').read_bytes())
        entries = {e['id']: e['path'] for e in registry(archive, REGISTRIES['stk'])}
        seen = set()
        partial = set()
        with (ROOT / 'docs/pvf-script/items/consumable-dependencies.tsv').open(encoding='utf-8') as stream:
            for row in csv.DictReader(stream, delimiter='\t'):
                item = int(row['编号'])
                self.assertNotIn(item, seen)
                seen.add(item)
                self.assertEqual(row['注册路径'], entries[item])
                raw = archive.read(entries[item])
                self.assertEqual(hashlib.sha256(raw).hexdigest(), row['正文 SHA-256'])
                self.assertEqual(declarations(raw)['[stackable type]'][0], row['STK 类型'])
                self.assertTrue(row['待补功能或限制原因'])
                if row['状态'] == '部分奖项受限':
                    partial.add(item)
        self.assertEqual(partial, {7150, 7235, 7254})
        self.assertTrue({24, 25, 26, 1171, 1172, 1173, 7038, 7070}.issubset(seen))
        self.assertFalse({1047, 2600011, 2600021, 2600022, 2600025, 2600027}.intersection(seen))

    def test_fortune_assets(self):
        """用独立目录读取器逐帧解码硬币，核对开罐与硬币六段原音。"""
        from test_pvf import ROOT
        from reference_npk import decode_pixels, filename_key, parse_img, read_index
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        for name, count in [('ImagePacks2/fortune_sprite_common_etc.npk', 1),
                            ('SoundPacks/fortune_sounds_ui.npk', 2), ('SoundPacks/lottery_sounds_ui.npk', 4)]:
            pack = ROOT / 'dnf-client' / name
            with pack.open('rb') as stream:
                entries = read_index(stream, pack.stat().st_size, key)
                self.assertEqual(len(entries), count)
                for entry in entries:
                    stream.seek(entry['offset'])
                    body = stream.read(entry['bytes'])
                    if name.startswith('SoundPacks'):
                        self.assertEqual((body[:4], body[8:12]), (b'RIFF', b'WAVE'))
                    else:
                        self.assertEqual(entry['path'], 'sprite/common/etc/fortunecoin.img')
                        img = parse_img(body)
                        self.assertEqual(len(img['frames']), 10)
                        for index in range(len(img['frames'])):
                            decode_pixels(body, img, index)
