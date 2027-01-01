"""频道上届公会勋章的结算、同分、重登和换届。"""
import struct
import unittest

from mysql_fixture import connect, isolated
from test_channel_mysql import b
from test_pvp import until

GUILD_RANKS = 65530


class GuildMedals(unittest.TestCase):
    """只在夹具库预置已取得的击杀，停战、发奖和重发均走频道实际入口。"""

    def test_last_completed_round(self):
        """同会两人合计，敌方第一名也有第一档，零击杀无勋章。"""
        with isolated(console=True) as t, connect(t.config, autocommit=True) as db, db.cursor() as cur:
            b.t = t

            def console(text):
                """控制台处理完停战命令后才读取事务提交结果。"""
                t.process.stdin.write("power " + text + "\n")
                t.process.stdin.flush()
                result = t.process.stdout.readline().strip()
                self.assertTrue(result.startswith(('channel=', 'stopped=')), result)

            def viewer(index):
                """选入同一频道的私人房间，首次进图后由 196 及随后的扩展包恢复勋章。"""
                b.register(index)
                peer = b.authenticate(index)
                peer.roster()
                self.assertEqual(peer.create('观察' + '甲乙丙'[index])[0], b'\1')
                t.select(peer, 0)
                return peer

            def read(peer):
                """独立核对包长度和每个公会的单一名次。"""
                packet = until(peer, 0, GUILD_RANKS)
                count, = struct.unpack_from('<I', packet)
                self.assertEqual(len(packet), 4 + 5 * count)
                rows = dict(struct.iter_unpack('<IB', packet[4:]))
                self.assertEqual(len(rows), count)
                return rows

            def stored():
                """读取上次结算快照，禁止预约或开启下一场提前清空。"""
                cur.execute('SELECT guild_id, place FROM power_war_guild_ranks WHERE channel=1')
                return dict(cur.fetchall())

            p = b.authenticate(0)
            p.roster()
            for suffix in '甲乙丙丁戊己庚':
                self.assertEqual(p.create('勋章' + suffix)[0], b'\1')
            p.close()
            a = viewer(1)
            console('start 1 30')
            for i, (guild, side, kills) in enumerate([
                (1, 1, 3), (2, 1, 3), (3, 1, 3), (4, 1, 0),
                (5, 2, 2), (6, 2, 1), (1, 1, 1),
            ], 1):
                if i == guild:
                    cur.execute('INSERT INTO guilds(guild_id,name) VALUES(%s,%s)', (guild, '公会'+str(guild)))
                    cur.execute('INSERT INTO guild_state(guild_id,master) VALUES(%s,%s)', (guild,i))
                    cur.execute('INSERT INTO guild_power(guild_id,power) VALUES(%s,%s)', (guild,side))
                cur.execute('INSERT INTO guild_members(character_id,guild_id,grade) VALUES(%s,%s,%s)',
                            (i, guild, 1 if i == guild else 3))
                cur.execute('INSERT INTO character_power(character_id) VALUES(%s)', (i,))
                cur.execute('INSERT INTO power_war_members(channel,character_id,guild_id,side,kills) '
                            'VALUES(1,%s,%s,%s,%s)', (i,guild,side,kills))
            console('stop 1')
            expected = {1:1, 2:2, 3:2, 5:1, 6:2}
            self.assertEqual(stored(), expected)
            self.assertEqual(read(a), expected)
            cur.execute('SELECT points FROM guild_power ORDER BY guild_id')
            self.assertEqual([r[0] for r in cur.fetchall()], [604,598,598,0,502,496])
            console('start 1 30')
            self.assertEqual(stored(), expected)
            c = viewer(2)
            self.assertEqual(read(c), expected)
            console('stop 1')
            self.assertEqual(stored(), {})
            self.assertEqual(read(a), {})
            self.assertEqual(read(c), {})
