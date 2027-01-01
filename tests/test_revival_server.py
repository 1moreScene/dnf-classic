"""在独立 MySQL 和正式频道核对命令 43、44，涵盖队友付款、换房、限额和团灭。"""
from contextlib import closing
import re
import struct
import time
import unittest

import mysql_database
import test_apc_tower as towers
import test_cold_boy_channel as cold
import test_dimension_dungeon as dimension
import test_hellparty_selection as selection
import test_hellparty_server as hell
import test_party as party
from item_script_research import Archive, load_sources, registry
from reference_dungeon_exe import DungeonMachine, loading_data
from test_dungeon import PVF


class RevivalScripts(unittest.TestCase):
    """对比用户本地原归档与发行归档，未登记的示例脚本不参与限额统计。"""

    def test_limits(self):
        """随编号读取所有 DGN，以原声明独立核对共享上限、深渊和塔内资格。"""
        expected = {i: 3 for i in (33, 1500, 1501, 1502, 2000, 2001, 2002, 3000, 3001, 3002)}
        expected.update(dict.fromkeys((62, 63, 64), 8))
        for path in (load_sources()['client'] / 'Script.pvf', PVF):
            archive = Archive.open(path)
            rows = registry(archive, 'dungeon/dungeon.lst')
            self.assertEqual(len(rows), 64)
            caps, towers_found, hell_count = {}, set(), 0
            for row in rows:
                script = archive.read(row['path'])
                if b'[death tower map indexes]' in script:
                    towers_found.add(row['id'])
                if re.search(rb'\[hell dungeon\]\s+1\b', script):
                    hell_count += 1
                self.assertNotRegex(script, rb'\[(?:character|hell) coin limit\]')
                if limits := re.findall(rb'\[coin limit\]\s+(-?\d+)', script):
                    caps[row['id']] = int(limits[-1])
            self.assertEqual(caps, expected)
            self.assertEqual(towers_found, {11000, 11001})
            self.assertEqual(hell_count, 40)
            del archive


class RevivalChannel(unittest.TestCase):
    """每次重建测试库，复活币在建角时写入，校验值由本地原版 PE 函数计算。"""
    for _method in ('start', 'stop', 'tearDown', 'peer', 'player', 'read', 'command',
                    'invite', 'update', 'gate', 'loading'):
        locals()[_method] = getattr(party.PartyTests, _method)
    login, notice = hell.HellPartyServer.login, dimension.DimensionDungeon.notice
    database = dimension.DimensionDungeon.database

    def setUp(self):
        """给本用例的每位角色十枚币，不修改生产发放规则。"""
        party.PartyTests.setUp(self)
        mysql_database.ddl(self.root / 'characters.json',
                           'CREATE TRIGGER revival_fixture BEFORE INSERT ON character_progress '
                           'FOR EACH ROW SET NEW.revival_coins=10')

    def select(self, peer, index):
        """普通副本用达到虚弱门槛的测试角色，以便核对失败回城。"""
        with closing(self.database()) as db, db:
            db.execute('UPDATE characters SET level=60')
        party.PartyTests.select(self, peer, index)

    def balances(self):
        """用独立连接核实数据库已提交的余额。"""
        with closing(self.database()) as db:
            return [r[0] for r in db.execute(
                'SELECT revival_coins FROM character_progress ORDER BY character_id').fetchall()]

    def ready(self, users, masks):
        """所有席位发 40 并等待 30。"""
        for p, mask in zip(users, masks, strict=True):
            p.send(40, mask)
        for p in users:
            self.assertEqual(self.read(p, 30), b'')

    def death(self, members, target):
        """死亡由本人上报，所有在线席收到相同的角色号和状态 0。"""
        target.send(43, bytes(4))
        for p in members:
            self.assertEqual(self.read(p, 32), struct.pack('<HB', target.actor, 0))

    def revive(self, members, payer, target, remaining):
        """确认仅付款者收到应答及槽 1 更新，队友只看见 32。"""
        actor = struct.pack('<H', target.actor)
        payer.send(44, actor)
        for p in members:
            self.assertEqual(p.receive(), (0, 32, actor + b'\1'))
        self.assertEqual(payer.receive(), (1, 44, b'\1' + actor))
        kind, op, body = payer.receive()
        self.assertEqual((kind, op, struct.unpack_from('<BHHII', body)), (0, 14, (0, 1, 1, 1, remaining)))

    def test_party_payment_and_reload(self):
        """越权、错误正文和重复请求不扣款。换房按付款人新余额加载，死亡者跨房后可被救起。"""
        members, masks = self.loading(2)
        host, guest = members
        target = struct.pack('<H', guest.actor)
        # 加载阶段的 43 没有应答，随后同一连接的 44 必须收到“当前不可用”。
        host.send(43, bytes(4))
        self.command(host, 44, target, bytes([0, 19]))
        self.ready(members, masks)
        guest.send(43, bytes(4) + b'\1')
        self.command(host, 44, target, bytes([0, 19]))
        self.death(members, guest)
        guest.send(43, bytes(4))
        host.send(44, target + b'\1')
        self.command(host, 44, b'\xff\xff', bytes([0, 19]))
        self.revive(members, host, guest, 9)
        self.command(guest, 44, target, bytes([0, 19]))
        self.assertEqual(self.balances(), [9, 10])
        self.death(members, guest)
        room = self.first_map[1]
        for row in struct.iter_unpack('<HBHHBBBB', room[11:11 + 11 * room[10]]):
            host.send(42, struct.pack('<HH25x', row[2], host.actor))
            for p in members:
                self.assertEqual(struct.unpack_from('<H', self.notice(p, 38, (37,)))[0], row[2])
        dest, x, y = (0, 48, 233) if room[0] else (1, 1070, 216)
        host.send(48, struct.pack('<BBII28x', dest, 0, x, y))
        for p in members:
            self.assertEqual(self.notice(p, 29, (37,))[:2], bytes([dest, 0]))
        machine = DungeonMachine()
        self.ready(members, [machine.loading(*loading_data(self.root, name), mask=0x5566)
                             for name in ('同图甲', '同图乙')])
        self.revive(members, host, guest, 8)
        self.assertEqual(self.balances(), [8, 10])
        # 两席独立发出请求，拒绝应答可能早于已排队的通知 32，成功的一席仍须严格按序。
        self.death(members, guest)
        for p in members:
            p.send(44, target)
        paid = []
        for i, p in enumerate(members):
            pair = [p.receive(), p.receive()]
            life = (0, 32, target + b'\1')
            if (1, 44, bytes([0, 19])) in pair:
                self.assertIn(life, pair)
                continue
            self.assertEqual(pair, [life, (1, 44, b'\1' + target)])
            remaining = (7, 9)[i]
            self.assertEqual(struct.unpack_from('<HII', self.notice(p, 14), 3), (1, 1, remaining))
            paid.append(i)
        self.assertEqual(len(paid), 1)
        self.assertEqual(self.balances(), ([7, 10], [8, 9])[paid[0]])

    def test_dimension_limit(self):
        """哥布林王国全队八次，两位各付四次。第九次即使余额充足也返回 22。"""
        names = ['异界队长', '异界队员']
        members = [dimension.DimensionDungeon.join(self, name) for name in names]
        self.invite(*members)
        self.update(members, 0, bytes([0, 4]) + party.seats(0, *members))
        dimension.DimensionDungeon.gate(self, *members)
        dimension.DimensionDungeon.enter(self, 62, *zip(members, names))
        host, guest = members
        for i in range(8):
            self.death(members, guest)
            self.revive(members, members[i % 2], guest, 9 - i // 2)
        self.death(members, guest)
        for payer in members:
            self.command(payer, 44, struct.pack('<H', guest.actor), bytes([0, 22]))
        self.assertEqual(self.balances(), [6, 6])

    def test_ancient_hell_limit(self):
        """比尔马克深渊仍限三次，团灭到期自动回城，远古地下城免虚弱。"""
        name = '深渊复活'
        account = self.player(name, False)
        selection.HellSelection.unlock(self)
        p = self.login(account)
        self.gate(p)
        self.command(p, 15)
        self.read(p, 27)
        self.command(p, 16, struct.pack('<HBB', 1500, 0, 1))
        self.read(p, 14)
        self.read(p, 28)
        self.assertIn(self.read(p, 29)[6], (1, 2))
        self.ready([p], [DungeonMachine().loading(*loading_data(self.root, name), mask=0x5566)])
        for remaining in (9, 8, 7):
            self.death([p], p)
            self.revive([p], p, p, remaining)
        self.death([p], p)
        self.command(p, 44, struct.pack('<H', p.actor), bytes([0, 22]))
        p.sock.settimeout(20)
        self.assertEqual(self.notice(p, 24, (2, 3, 23))[:2], b'\1\2')
        self.notice(p, 36, (3,))
        self.command(p, 44, struct.pack('<H', p.actor), bytes([0, 19]))
        with closing(self.database()) as db:
            self.assertEqual(db.execute('SELECT stamina FROM character_progress').fetchone(), (100,))
        self.assertEqual(self.balances(), [7])

    def test_cold_heart(self):
        """保护中可复活，心脏被玩具破坏后拒绝付款，仍以本人阵亡时刻计算团灭回城。"""
        p, _, rows = cold.ColdBoyChannel.boss_room(self)
        self.death([p], p)
        self.revive([p], p, p, 9)
        heart = next(m[2] for m in rows if m[3] == 1034)
        toy = next(m[2] for m in rows if m[3] == 50080)
        p.send(42, struct.pack('<HH16xBHHIHHH4x', heart, 0xffff, 1, 0x211, toy, 100, 1, 1159, 837))
        self.assertEqual(self.notice(p, 38), struct.pack('<H4B', heart, 0, 0, 255, 0))
        start = time.monotonic()
        self.death([p], p)
        self.command(p, 44, struct.pack('<H', p.actor), bytes([0, 22]))
        p.sock.settimeout(20)
        self.assertEqual(self.notice(p, 24, (2, 3, 23))[:2], bytes([5, 2]))
        self.assertGreaterEqual(time.monotonic() - start, 10)
        self.assertEqual(self.notice(p, 33, (3, 36)), bytes([10]))
        self.assertEqual(self.balances(), [9])

    def assert_town(self, members):
        """不发回城命令，等待原频道在十秒到期后主动发 24、3、36、33。"""
        for p in members:
            p.sock.settimeout(20)
            self.assertEqual(self.notice(p, 24, (2, 3, 6, 23))[:2], b'\1\2')
            self.assertEqual(self.notice(p, 3), struct.pack('<BHB', 1, p.actor, 0))
            self.notice(p, 36, (2, 3, 23))
            self.assertEqual(self.notice(p, 33), bytes([10]))
        with closing(self.database()) as db:
            self.assertEqual(db.execute('SELECT count(*) FROM character_progress WHERE stamina=10')
                             .fetchone()[0], len(members))

    def test_party_timeout(self):
        """团灭时一名死者可为另一名付款，旧倒计时取消。再团灭后同时回城且保留队伍。"""
        members, masks = self.loading(2)
        self.ready(members, masks)
        host, guest = members
        self.death(members, host)
        self.death(members, guest)
        self.revive(members, guest, host, 9)
        time.sleep(1)
        start = time.monotonic()
        self.death(members, host)
        self.assert_town(members)
        self.assertGreaterEqual(time.monotonic() - start, 10)
        self.assertEqual(self.balances(), [10, 9])
        self.command(guest, 15, expect=bytes([0, 8]))
        self.command(host, 15)
        for p in members:
            self.assertEqual(self.read(p, 26), b'\0')

    def test_last_survivor_leaves(self):
        """最后一个活人断线后，幸存连接仍应收到换主、团灭回城和虚弱。"""
        members, masks = self.loading(2)
        self.ready(members, masks)
        host, guest = members
        self.death(members, guest)
        host.close()
        self.update([guest], 2, party.seats(1, None, guest))
        self.assertEqual(self.read(guest, 26), b'\1')
        guest.sock.settimeout(20)
        self.assertEqual(self.notice(guest, 24, (2, 3, 6, 23))[:2], b'\1\2')
        self.assertEqual(self.notice(guest, 33, (3, 36)), bytes([10]))
        self.assertEqual(self.balances(), [10, 10])


class TowerRevivalChannel(unittest.TestCase):
    """两塔模块没有复活币入口，主动请求同样不得扣款。"""
    for _method in ('setUp', 'start', 'stop', 'tearDown', 'peer', 'player', 'read', 'command', 'invite',
                    'update', 'login', 'notice', 'member', 'enter', 'gate', 'select_tower'):
        locals()[_method] = getattr(towers.TowerChannel, _method)

    def test_towers(self):
        """两座塔都从实际门口进入，首层团灭，拒绝用币后等待失败成绩。"""
        mysql_database.ddl(self.root / 'characters.json',
                           'CREATE TRIGGER revival_fixture BEFORE INSERT ON character_progress '
                           'FOR EACH ROW SET NEW.revival_coins=1')
        for dungeon, name in ((11000, '死亡复活'), (11001, '迷妄复活')):
            p = self.member(name, 1)
            self.enter([p], dungeon)
            self.notice(p, 155, (37, 14))
            p.send(40, DungeonMachine().loading(*loading_data(self.root, name), mask=0x5566))
            self.notice(p, 30)
            self.command(p, 169, b'\1')
            start = time.monotonic()
            p.send(43, bytes(4))
            self.assertEqual(self.read(p, 32), struct.pack('<HB', p.actor, 0))
            self.command(p, 44, struct.pack('<H', p.actor), bytes([0, 22]))
            self.assertEqual(struct.unpack_from('<I', self.notice(p, 156), 4)[0], 1)
            self.assertGreaterEqual(time.monotonic() - start, 5)
            with closing(mysql_database.Session(self.root / 'characters.json')) as db:
                self.assertEqual(db.execute('SELECT revival_coins FROM character_progress '
                                            'JOIN characters USING(character_id) WHERE name=?', (name,))
                                 .fetchone(), (1,))
            p.close()


if __name__ == '__main__':
    unittest.main()
