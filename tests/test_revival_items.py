"""以本机原程序、PVF 和隔离频道核验补充复活币、倒计时买币及再次使用。"""
from contextlib import closing
from functools import cache
import struct
import unittest

from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESP)
import mysql_database
import test_dimension_dungeon as dimension
import test_dungeon_session as dungeon
import test_fatigue_potion as town
import test_party as party
from reference_dungeon_exe import DungeonMachine, loading_data
from item_script_research import Archive, decode, load_sources, registry
from test_equipment import right_click
from test_skill_quickslot import key


@cache
def countdown_product():
    """A90FA6 从当前目录取最后一条，不预设商城号或价格。"""
    source = Archive.open(load_sources()['client'] / 'Script.pvf')
    rows = decode(source.read('etc/newcashshop.etc'))[1].split('[coin]')[1].split('[/coin]')[0]
    row = rows.strip().splitlines()[-1].split()
    goods, item, count, gold, medal, cera = map(int, row[:6])
    assert (item, count, gold, medal) == (1, 1, 0, 0)
    return goods, cera


@cache
def command(goods):
    """用 8C4D80 初始化商品，复核 A89110 只写一次、默认属性、期限和实际命令。"""
    machine = DungeonMachine()
    machine.parts = []
    machine.cpu.reg_write(UC_X86_REG_ECX, machine.owner + 0x6C7C)
    machine.integer(0x8C4D80)
    machine.write_i(machine.owner + 0x6C84, goods)
    machine.write_i(0x108C6F0, machine.vector)
    # 提供未到上限的状态并截断提交，保留原始购买等待位和未应答时的第二次调用。
    machine.cpu.mem_write(0xA9FEB0, bytes.fromhex('31c0 c3'))
    machine.cpu.mem_write(0xB3DB10, b'\xc3')
    for _ in range(2):
        machine.cpu.reg_write(UC_X86_REG_ECX, machine.owner)
        machine.integer(0xA89110)
        assert machine.read_i(machine.owner + 0x3D4) == 1
        assert len(machine.parts) == 6
    assert machine.parts[0][:3] == b'\x01\x43\x00'
    return b''.join(machine.parts[1:])


class Original(unittest.TestCase):
    """核对同版脚本、原程序写出的字段及单枚原价。"""

    def test_recharge(self):
        """47D902 在城镇和普通副本放行三个编号，489129 发 32 并保留选中的槽号。"""
        m = DungeonMachine()
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.write_i(0x108BDD8, m.owner)
        m.write_i(0x10DC134, m.owner)
        m.write_i(m.owner, m.owner_table)
        # 让一般消耗品的资格判断返回禁止，使 47D902 的例外路径可单独验证。
        m.write_i(m.owner_table + 0x6dc, m.code + 0x400)
        m.cpu.mem_write(m.code + 0x400, bytes.fromhex('b001 c3'))
        m.write_i(m.vector + 0xf4, 0)
        m.write_i(m.vector + 0x19c, 0)
        for item, slot in ((42, 3), (7180, 41), (7181, 47), (1000, None)):
            m.write_i(m.vector + 0x10, item)
            for mode in (1, 3):
                m.write_i(m.owner + 0x18, mode)
                m.cpu.reg_write(UC_X86_REG_ECX, m.vector)
                self.assertEqual(m.integer(0x47D840), int(slot is not None))
            if slot is None:
                continue
            m.parts = []
            m.write_i(m.obj + 0x21C, 0)
            for reg, value in ((UC_X86_REG_EBP, m.bp), (UC_X86_REG_ESP, m.bp - 0x2000),
                               (UC_X86_REG_EBX, item), (UC_X86_REG_EDI, slot)):
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(0x489129, 0x4891B9, count=3000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x4891B9)
            self.assertEqual(m.parts[0][:3], bytes((1, 32, 0)))
            self.assertEqual(m.parts[1:], [struct.pack('<H', slot)])

    def test_original(self):
        """同图标的补充道具按注册号和类型区分，余额不是普通道具。"""
        source = Archive.open(load_sources()['client'] / 'Script.pvf')
        records = {row['id']: row['path'] for row in registry(source, 'stackable/stackable.lst')}
        for item, kind in ((42, 0), (7180, 1), (7181, 1)):
            text = decode(source.read(records[item]))[1]
            self.assertEqual(text.split('[stackable type]')[1].split()[:2], ['\x60[waste]\x60', str(kind)])
        goods, price = countdown_product()
        self.assertEqual((goods, price), (100004, 150))
        self.assertEqual(command(goods), struct.pack('<BBBBI', 0, 1, 255, 0, goods))
        m = DungeonMachine()
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        m.write_i(0x108BDD8, m.owner)
        m.write_i(m.vector + 0x30, price)
        for active in (0, 1):
            m.write_i(m.owner + 0x338, active)
            m.cpu.reg_write(UC_X86_REG_ECX, m.owner)
            self.assertEqual(m.integer(0x410090, 0x1c), active)
            m.cpu.reg_write(UC_X86_REG_ECX, m.vector)
            self.assertEqual(m.integer(0x8B2370, 1), 120 if active else price)


class Countdown(unittest.TestCase):
    """经命令 67 的单件入口验证余额和原复活请求之间的边界。"""
    for method in ('setUp', 'start', 'stop', 'tearDown', 'peer', 'ui', 'create', 'loading_peer'):
        locals()[method] = getattr(dungeon.DungeonSession, method)
    for method in ('player', 'select', 'read', 'command', 'invite', 'update', 'gate', 'loading'):
        locals()[method] = getattr(party.PartyTests, method)
    notice = dimension.DimensionDungeon.notice

    def denied(self, peer, request, error=1):
        """失败回复之前不能抢先推送点券或物品更新。"""
        peer.send(67, request)
        kind, opcode, body = peer.receive()
        self.assertEqual((kind, opcode, body[:2]), (1, 67, bytes([0, error])))

    def buy(self, peer, goods, left):
        """通知 14、53 同步两个余额，末行无赠品，购买本身不能让角色复活。"""
        peer.send(67, command(goods))
        kind, opcode, body = peer.receive()
        self.assertEqual((kind, opcode, struct.unpack_from('<BHHII', body)), (0, 14, (0, 1, 1, 1, 1)))
        self.assertEqual(peer.receive(), (0, 53, struct.pack('<BI', 1, left)))
        self.assertEqual(peer.receive(), (1, 67, struct.pack('<BBIIIIIHII', 1, 0, 1, goods, 1, 1,
                                                           0xffffffff, 0, 0xffffffff, 0)))

    def test_recharge_in_dungeon(self):
        """首房加载、死者和一般成长道具均拒绝，存活时允许补币且只扣选中堆。"""
        rows = [(3, 42, 2), (41, 42, 1), (42, 7180, 1), (43, 7181, 2), (44, 1031, 1)]
        peer, loading = self.loading_peer(materials=rows)

        def deny(slot):
            """加载期和死亡后对同一份存货重发也不能扣料。"""
            peer.send(32, struct.pack('<H', slot))
            self.assertEqual(peer.receive(), (1, 32, b'\0\x13'))

        deny(3)
        peer.send(40, loading)
        self.assertEqual(peer.receive(), (0, 30, b''))
        deny(44)
        total = 0
        for slot, effect, amount in ((41, 21, 1), (42, 13, 1), (43, 13, 5)):
            peer.send(32, struct.pack('<H', slot))
            self.assertEqual(peer.receive(), (1, 32, struct.pack('<BHBIH', 1, slot, effect, amount, 0)))
            total += amount
            kind, op, body = peer.receive()
            self.assertEqual((kind, op, struct.unpack_from('<HII', body, 3)), (0, 14, (1, 1, total)))
        deny(41)
        peer.send(43, bytes(4))
        self.assertEqual(peer.receive(), (0, 32, struct.pack('<HB', self.dungeon_actor, 0)))
        deny(3)
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            self.assertEqual(db.execute('SELECT revival_coins FROM character_progress').fetchone(), (total,))
            self.assertEqual(db.execute('SELECT slot,item_id,additional FROM character_items '
                                        'WHERE space=0 ORDER BY slot').fetchall(),
                             [(3, 42, 2), (43, 7181, 1), (44, 1031, 1)])

    def test_recharge_input(self):
        """同编号分在两个快捷格，以右键使用第二堆，进图后经物品键和右键补充三种币。"""
        self.create()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.executemany('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                           'SELECT character_id,0,?,?,? FROM characters',
                           [(3, 42, 2), (4, 42, 1), (5, 7181, 1), (6, 7180, 1)])
        events = dungeon.gate_events()
        events[3:3] = right_click(128, 455) + [dict(type='checkpoint', name='town')]
        events += [dict(type='click', control='worldmap-dungeon-0'), dict(type='wait_server'),
                   dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                   dict(type='tick', milliseconds=2400), dict(type='tick', milliseconds=16),
                   dict(type='wait_server'), dict(type='tick', milliseconds=16)]
        for digit in ('Digit1', 'Digit4'):
            events += [key(digit, True), key(digit, False), dict(type='wait_server')]
        events += right_click(158, 455)
        events += [dict(type='checkpoint', name='room')]
        states = self.ui(events, 'recharge')[0]['checkpoints']
        town_bag, room_bag = [states[point]['game_ui']['data']['inventory']['spaces']['0']
                              for point in ('town', 'room')]
        self.assertEqual(town_bag['1']['additional'], 1)
        self.assertEqual(town_bag['3']['additional'], 2)
        self.assertNotIn('4', town_bag)
        self.assertEqual(room_bag['1']['additional'], 8)
        self.assertEqual(room_bag['3']['additional'], 1)
        self.assertTrue({'4', '5', '6'}.isdisjoint(room_bag))
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            self.assertEqual(db.execute('SELECT revival_coins FROM character_progress').fetchone(), (8,))

    def test_once(self):
        """验证加载中、存活、非单件、点券不足和旧币余额回滚，再用购得的一枚实际复活。"""
        peer, loading = self.loading_peer()
        goods, price = countdown_product()
        request = command(goods)
        self.denied(peer, request)
        peer.send(40, loading)
        self.assertEqual(peer.receive(), (0, 30, b''))
        self.denied(peer, request)
        target = struct.pack('<H', self.dungeon_actor)
        peer.send(43, bytes(4))
        self.assertEqual(peer.receive(), (0, 32, target + b'\0'))
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            db.execute('UPDATE account_currency SET cera=?', (price - 1,))
            self.denied(peer, request, 11)
            db.execute('UPDATE account_currency SET cera=?', (price * 2,))
            self.denied(peer, command(100001))
            self.denied(peer, struct.pack('<BBBBBI', 0, 1, 0, 255, 255, goods))
            self.denied(peer, request + b'\1')
            self.denied(peer, b'\0\2' + struct.pack('<BBBIBB', 0, 255, 0, goods, 0, 0) * 2)
            self.assertEqual(peer.receive()[0:2], (1, 67))
            # 在会话检查之后仍须由数据库条件更新防止重复买币，失败撤销点券扣款。
            db.execute('UPDATE character_progress SET revival_coins=1')
            self.denied(peer, request)
            self.assertEqual(db.execute('SELECT cera FROM account_currency').fetchone(), (price * 2,))
            db.execute('UPDATE character_progress SET revival_coins=0')
            self.buy(peer, goods, price)
            self.denied(peer, request)
            self.assertEqual(db.execute('SELECT revival_coins FROM character_progress').fetchone(), (1,))
            peer.send(44, target)
            self.assertEqual(peer.receive(), (0, 32, target + b'\1'))
            self.assertEqual(peer.receive(), (1, 44, b'\1' + target))
            kind, opcode, body = peer.receive()
            self.assertEqual((kind, opcode, struct.unpack_from('<HII', body, 3)), (0, 14, (1, 1, 0)))
            self.denied(peer, request)
            self.assertEqual(db.execute('SELECT cera FROM account_currency').fetchone(), (price,))
            self.assertEqual(db.execute('SELECT revival_coins FROM character_progress').fetchone(), (0,))

    def test_party(self):
        """仅阵亡本人可买。队长换房时按新余额检查加载值，换房后仍能用这一枚。"""
        players, masks = self.loading(2)
        alive, dead = players
        for peer, mask in zip(players, masks, strict=True):
            peer.send(40, mask)
        for peer in players:
            self.assertEqual(self.read(peer, 30), b'')
        goods, price = countdown_product()
        target = struct.pack('<H', dead.actor)
        dead.send(43, bytes(4))
        for peer in players:
            self.assertEqual(self.read(peer, 32), target + b'\0')
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            db.execute('UPDATE account_currency SET cera=?', (price,))
            self.denied(alive, command(goods))
            self.buy(dead, goods, 0)
            self.assertEqual(db.execute('SELECT name,cera,revival_coins FROM characters '
                                        'JOIN account_currency USING(account_id) '
                                        'JOIN character_progress USING(character_id) ORDER BY character_id').fetchall(),
                             [('同图甲', price, 0), ('同图乙', 0, 1)])
        room = self.first_map[1]
        for row in struct.iter_unpack('<HBHHBBBB', room[11:11 + 11 * room[10]]):
            alive.send(42, struct.pack('<HH25x', row[2], alive.actor))
            for peer in players:
                self.assertEqual(struct.unpack_from('<H', self.notice(peer, 38, (37,)))[0], row[2])
        dest, x, y = (0, 48, 233) if room[0] else (1, 1070, 216)
        alive.send(48, struct.pack('<BBII28x', dest, 0, x, y))
        for peer in players:
            self.assertEqual(self.notice(peer, 29, (37,))[:2], bytes([dest, 0]))
        machine = DungeonMachine()
        for peer, name in zip(players, ('同图甲', '同图乙'), strict=True):
            peer.send(40, machine.loading(*loading_data(self.root, name), mask=0x5566))
        for peer in players:
            self.assertEqual(self.read(peer, 30), b'')
        self.denied(dead, command(goods))
        dead.send(44, target)
        for peer in players:
            self.assertEqual(self.read(peer, 32), target + b'\1')
        self.assertEqual(dead.receive(), (1, 44, b'\1' + target))
        self.assertEqual(dead.receive()[:2], (0, 14))


class Town(unittest.TestCase):
    """固定槽按原服务端有符号上界处理，多种来源均应整笔回滚。"""
    for method in ('setUp', 'start', 'stop', 'tearDown', 'peer', 'ui', 'seed', 'prepare', 'status'):
        locals()[method] = getattr(town.Potions, method)

    def test_balance_limit(self):
        """42 充值至上界，硬币册、贺年币、礼包和商城均不能生成超额或负余额。"""
        peer = self.prepare([(3, 42, 1), (41, 7181, 1), (42, 7180, 1), (43, 761, 1)], 1)
        maximum = 2147483647
        with self.db:
            self.db.execute('REPLACE INTO account_currency(account_id,cera) SELECT account_id,1500 FROM characters')
            self.db.execute('UPDATE character_progress SET revival_coins=?', (maximum - 1,))
        town.test_town_presence.TownPresence.select(self, peer, 0)
        peer.send(32, struct.pack('<H', 3))
        self.assertEqual(peer.receive(), (1, 32, struct.pack('<BHBIH', 1, 3, 21, 1, 0)))
        self.assertEqual(struct.unpack_from('<HII', peer.receive()[2], 3), (1, 1, maximum))
        for slot in (41, 42):
            self.status(peer, slot)
        peer.send(170, struct.pack('<H', 43))
        self.assertEqual(peer.receive(), (1, 170, b'\0\x11'))
        for goods, period in [(100001, 255), (100004, 255), (100004, 0)]:
            peer.send(67, struct.pack('<BBBBBIBB', 0, 1, 0, 255, period, goods, 0, 0))
            kind, opcode, body = peer.receive()
            self.assertEqual((kind, opcode, body[0]), (1, 67, 0))
        self.assertEqual(self.db.execute('SELECT cera FROM account_currency').fetchone(), (1500,))
        self.assertEqual(self.db.execute('SELECT revival_coins FROM character_progress').fetchone(), (maximum,))
        self.assertEqual(self.db.execute('SELECT item_id,additional FROM character_items WHERE space=0 '
                                         'ORDER BY slot').fetchall(), [(7181, 1), (7180, 1), (761, 1)])


if __name__ == '__main__':
    unittest.main()
