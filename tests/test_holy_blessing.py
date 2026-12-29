"""神圣祝福药水的原程序分支和真实频道单次复活。"""
import mysql_database
import struct
import unittest
from contextlib import closing

from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI, UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows
from reference_dungeon_exe import DungeonMachine, loading_data
import test_consumable_recovery as recovery
import test_party as party


class Original(unittest.TestCase):
    """只用原 PE32 的指令和跳转表，替换窗口、世界对象和最大属性读取。"""

    def test_icon(self):
        """原 5AAC50 的本机判断和 241 的移除使用同一个帧号。"""
        m = OriginalGameWindows()
        self.assertEqual(m.read(0x596FE4), 0x596CAB)
        self.assertEqual(m.read(0xD37F24 + 0xC0), 0x5AAC50)
        self.assertEqual(m.read(0x438438 + 241 * 4), 0x437F7D)
        actor, hud, out = m.manager + 0x200, m.manager + 0x500, m.manager + 0x800
        m.write(0x10DC134, actor)
        m.write(0x108C6F0, m.manager)
        m.write(m.manager + 0x44, hud)
        # 只截断基类道具使用及窗口增删，记录原分支传入的帧号。
        m.cpu.mem_write(0x47F700, b'\xc2\x0c\x00')
        for entry in (0xA562F0, 0xA56740):
            m.cpu.mem_write(entry, b'\x8b\x44\x24\x04\xa3' + struct.pack('<I', out) + b'\xc2\x04\x00')
        for target, frame in ((0, 0), (actor + 4, 0), (actor, 0x60)):
            m.call(0x5AAC50, m.manager, target, 0, 0)
            self.assertEqual(m.read(out), frame)
        m.write(out, 0)
        m.cpu.reg_write(UC_X86_REG_EBX, 0)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.cpu.emu_start(0x437F7D, 0x43841E, count=50)
        self.assertEqual(m.read(out), 0x60)

    def test_life(self):
        """执行通知 32 的两种恢复分支，最大值分别取不能被三整除的数。"""
        m = OriginalGameWindows()
        self.assertEqual(m.read(0x438438 + 32 * 4), 0x42B42E)
        actor, table, out = m.manager, m.manager + 0x100, m.manager + 0x600
        m.write(actor, table)
        for slot, maximum, setter, offset in ((0x244, 1001, 0x410, 0), (0x420, 502, 0x418, 4)):
            m.write(table + slot, m.cursor)
            m.cpu.mem_write(m.cursor, b'\xb8' + struct.pack('<I', maximum) + b'\xc3')
            m.cursor += 16
            m.write(table + setter, m.cursor)
            pop = 12 if slot == 0x244 else 8
            m.cpu.mem_write(m.cursor, b'\x8b\x44\x24\x04\xa3' + struct.pack('<I', out + offset)
                            + bytes([0xc2, pop, 0]))
            m.cursor += 16
        for state, expected in ((1, (1001, 502)), (2, (333, 167))):
            m.write(m.stack - 0x44, state)
            m.cpu.reg_write(UC_X86_REG_EBX, 0)
            m.cpu.reg_write(UC_X86_REG_EDI, actor)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
            m.cpu.emu_start(0x42B5E8, 0x42B657, count=100)
            self.assertEqual((m.read(out), m.read(out + 4)), expected)


class Channel(unittest.TestCase):
    """临时角色走频道的 47、43、44，不修改服务器时钟。"""
    for method in ('setUp', 'start', 'stop', 'tearDown', 'peer', 'ui', 'create', 'loading_peer'):
        locals()[method] = getattr(recovery.RecoveryChannel, method)
    for method in ('player', 'read', 'command', 'invite', 'update', 'gate', 'loading'):
        locals()[method] = getattr(party.PartyTests, method)

    def select(self, peer, index):
        """仅给组队测试中的第二名角色配置一件药水，然后走正式选角和库存加载。"""
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                       'SELECT character_id,0,41,2600020,1 FROM characters WHERE name=?', ('同图乙',))
        party.PartyTests.select(self, peer, index)

    def test_party(self):
        """队长先死不消耗队员药效，两端收到同次复活，队友不能替已复活的人花币。"""
        players, masks = self.loading(2)
        host, guest = players
        currency, _ = loading_data(self.root, '同图乙')
        check = DungeonMachine().inventory(currency, [], [(41, 2600020, 1, None, 0)], 0x5566)
        masks[1] = struct.pack('<I', check) + masks[1][4:]
        for p, mask in zip(players, masks, strict=True):
            p.send(40, mask)
        for p in players:
            self.assertEqual(self.read(p, 30), b'')
        self.command(guest, 47, struct.pack('<HBI', 41, 0, check), bytes([1, 41, 0, 0]))
        self.assertEqual(struct.unpack_from('<HI', self.read(guest, 14), 3), (41, 0xffffffff))
        for sender in players:
            sender.send(43, bytes(4))
            for p in players:
                self.assertEqual(self.read(p, 32), struct.pack('<HB', sender.actor, 0))
        for p in players:
            self.assertEqual(self.read(p, 32), struct.pack('<HB', guest.actor, 2))
        self.command(host, 44, struct.pack('<H', guest.actor), bytes([0, 19]))

    def test_once(self):
        """库存只扣一件，自动复活不扣币，第二次死亡不能复用资格或绕过冷却。"""
        item = 2600020
        peer, loading = self.loading_peer(materials=[(41, item, 2)], level=60)
        currency, _ = loading_data(self.root, '加载校验')
        peer.send(40, loading)
        self.assertEqual(peer.receive(), (0, 30, b''))
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            sql = 'SELECT revival_coins FROM character_progress'
            before = db.execute(sql).fetchall()
            for count in (2, 1):
                check = DungeonMachine().inventory(currency, [], [(41, item, count, None, 0)], 0x5566)
                peer.send(47, struct.pack('<HBI', 41, 0, check))
                if count == 1:
                    self.assertEqual(peer.receive(), (1, 47, bytes([0, 19, 0])))
                    break
                self.assertEqual(peer.receive(), (1, 47, bytes([1, 41, 0, 0])))
                kind, op, body = peer.receive()
                self.assertEqual((kind, op, struct.unpack_from('<HII', body, 3)), (0, 14, (41, item, 1)))
                peer.send(43, bytes(4))
                kind, op, body = peer.receive()
                actor = body[:2]
                self.assertEqual((kind, op, body[2:]), (0, 32, bytes([0])))
                self.assertEqual(peer.receive(), (0, 32, actor + bytes([2])))
                peer.send(44, actor)
                self.assertEqual(peer.receive(), (1, 44, bytes([0, 19])))
            self.assertEqual(db.execute(sql).fetchall(), before)
            self.assertEqual(db.execute('SELECT additional FROM character_items WHERE item_id=?', (item,)).fetchall(), [(1,)])
            peer.send(43, bytes(4))
            self.assertEqual(peer.receive(), (0, 32, actor + bytes([0])))
            # 以重复使用的拒绝回包作为屏障，期间不得插入第二个 32/2。
            peer.send(47, struct.pack('<HBI', 41, 0, check))
            self.assertEqual(peer.receive(), (1, 47, bytes([0, 19, 0])))
