"""用临时数据库和随机 TCP 端口复现第二图无击杀者自爆，核对频道准许进入第三图。"""
import struct
import unittest

from reference_dungeon_exe import DungeonMachine, loading_data
import test_hellparty_server as channel
from test_career_dungeons import script
import test_hellparty_selection as selection
import test_party as party


class VilmarkChannel(unittest.TestCase):
    """沿用独立频道的登录、选图、加载和票据夹具，不连接开发服。"""

    setUp, start = party.PartyTests.setUp, party.PartyTests.start
    stop, tearDown = party.PartyTests.stop, party.PartyTests.tearDown
    peer, player = party.PartyTests.peer, party.PartyTests.player
    command, read = party.PartyTests.command, party.PartyTests.read
    login, notice = channel.HellPartyServer.login, channel.HellPartyServer.notice

    def test_ivan_exit(self):
        """先验证存活时拒绝过门，再用 42 的 FFFF 归属结算上校，确认 38 和 29。"""
        name = '试验场回归'
        account = self.player(name, False)
        selection.HellSelection.unlock(self, ticket=False)
        p = self.login(account)
        party.PartyTests.gate(self, p)
        self.command(p, 15)
        self.read(p, 27)
        self.command(p, 16, struct.pack('<HBB', 1500, 0, 0))
        self.read(p, 14)
        self.read(p, 28)
        room = self.read(p, 29)
        loading = DungeonMachine().loading(*loading_data(self.root, name), mask=0x5566)
        for col, expected in enumerate((5201, 5202, 5203)):
            self.assertEqual(tuple(room[:2]), (col, 0))
            map_id, count = struct.unpack_from('<HB', room, 8)
            self.assertEqual(map_id, expected)
            p.send(40, loading)
            self.notice(p, 30)
            if map_id == 5203:
                break
            x, y = map(int, script('map', map_id)['pathgate pos'][2:4])
            move = struct.pack('<BBII28x', col + 1, 0, x - 60, y)
            rows = list(struct.iter_unpack('<HBHHBBBB', room[11:11 + 11 * count]))
            if map_id == 5202:
                self.assertEqual([m[3] for m in rows], [50070])
                self.command(p, 48, move, bytes([0, 0x14]))
            for row in rows:
                uid = row[2]
                killer = 0xffff if map_id == 5202 else p.actor
                report = struct.pack('<HH25x', uid, killer)
                p.send(42, report)
                self.assertEqual(struct.unpack_from('<H', self.notice(p, 38, (37,)))[0], uid)
                if map_id == 5202:
                    p.send(42, report)
            p.send(48, move)
            room = self.notice(p, 29, (37,))


if __name__ == '__main__':
    unittest.main()
