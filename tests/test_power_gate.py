"""南部溪谷入口的实际移动、原词条与聊天提示。"""
from contextlib import closing
import unittest

import mysql_database
import test_npc
from test_chatting import lines
from test_power import GuildServices
from test_town_presence import enter_street, walk


def to_south_gate():
    """从私人房间经赫顿玛尔到 2/1 的左门，与南部溪谷成功入场回放共用同一条路线。"""
    tick = dict(type='tick', milliseconds=6000)
    route = test_npc.ENTER + enter_street() + walk('Down', 550) + walk('Left', 1300) + walk('Down', 640)
    route += [tick] + walk('Down', 650) + walk('Right', 3100) + walk('Down', 1400)
    route += [tick, dict(type='checkpoint', name='city')] + walk('Down', 550) + walk('Left', 6000)
    return route


class NativeSouthGate(unittest.TestCase):
    """用 60 EXE 的实际换区和本人资格判断核对门槛与失败消息。"""

    def test_entrance(self):
        """仅替换词条解析及聊天投递，执行原区域比较、胜方比较和战点判断。"""
        from reference_game_windows_exe import OriginalGameWindows
        from reference_pvf import Archive
        from test_characters import ROOT
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        raw = pvf.read('etc/power.etc').lower()
        limit = int(raw.split(b'[required user powerwar point 4 dungeon]')[1].split()[0])
        town, area = map(int, raw.split(b'[power war dungeon info]')[1].split()[:2])
        self.assertEqual((limit, town, area), (10, 2, 7))
        vm = OriginalGameWindows()
        war, rules, actor = 0x2020000, 0x2021000, 0x2022000
        vm.write(0x10DCE54, war)
        vm.write(war, rules)
        vm.write(rules + 0x9C, limit, town, area)
        vm.write(0x108C6BC, vm.manager)
        vm.write(vm.manager + 0x2C, actor)
        vm.write(0x108C6F0, vm.manager)
        seen = []

        def observe(cpu, address, size, user):
            """取词条编号和系统频道号，保持调用方原本的参数清理方式。"""
            args = cpu.reg_read(UC_X86_REG_ESP) + 4
            seen.append(vm.read(args if address == 0xB2EB90 else args + 8))

        for fn, code in ((0xB2EB90, 'c3'), (0xA5BD20, 'c21400')):
            vm.cpu.mem_write(fn, bytes.fromhex(code))
            vm.cpu.hook_add(UC_HOOK_CODE, observe, begin=fn, end=fn)
        for t, a, gate in ((2, 1, 0), (1, 7, 0), (2, 7, 1)):
            self.assertEqual(vm.call(0xB1E7D0, 0, t, a) & 255, gate)
        for winner, side, points, msg in ((0, 0, 10, 21509), (1, 2, 10, 21509), (1, 3, 10, 21509),
                                          (1, 1, 9, 21607), (1, 1, 10, None), (2, 2, 11, None)):
            vm.write(0x10DCE58, winner)
            vm.write(actor + 0x20C, side)
            vm.write(actor + 0x21C, points)
            for show in (0, 1):
                seen.clear()
                self.assertEqual(vm.call(0xB1EAB0, 0, show) & 255, int(msg is None))
                self.assertEqual(seen, [msg, 31] if show and msg else [])


class SouthGate(unittest.TestCase):
    """在隔离频道设置上次胜方和个人点数。使用正式客户端验证被拦下时不换图。"""
    setUp, tearDown = GuildServices.setUp, GuildServices.tearDown
    start, stop = GuildServices.start, GuildServices.stop
    peer, seed, ui = GuildServices.peer, GuildServices.seed, GuildServices.ui

    def blocked(self, side, points, expected):
        """核对按键走门前后位置、聊天文字、弹窗和战点是否符合 B1EAB0。"""
        GuildServices.setup_master(self)
        with closing(mysql_database.Session(self.db)) as db, db:
            db.execute("INSERT INTO power_war_ranking VALUES(1,1,0,0,0,X'00')")
            db.execute("INSERT INTO character_power(character_id,points) VALUES(1,?)", (points,))
            db.execute("UPDATE guild_power SET power=?", (side,))
        data = self.ui(to_south_gate(), f'south-{side}-{points}')[0]
        self.check_gate(data, expected)
        with closing(mysql_database.Session(self.db)) as db:
            self.assertEqual(db.execute('SELECT points FROM character_power').fetchone(), (points,))

    def check_gate(self, data, expected):
        """从实际地图读取通往 2/7 的门框。角色进入门框后只应收到一次系统提示。"""
        before = data['checkpoints']['city']
        for state in (before, data):
            here = state['town']['entry']
            self.assertEqual((here['town'], here['area']), (2, 1))
            self.assertIsNone(state['worldmap'])
            self.assertIsNone(state['flow']['modal'])
        town = data['town']
        x, y, width, height, *_ = next(row for row in town['map']['town_movable_area'] if row[-2:] == [2, 7])
        px, py = (axis['position'] for axis in town['player']['axes'])
        self.assertTrue(x <= px < x + width and y <= py < y + height)
        self.assertNotIn(expected, ''.join(lines(before)))
        self.assertEqual(''.join(lines(data)).count(expected), 1)

    def test_losing_side(self):
        """满 10 点但非获胜势力，显示 21509。"""
        self.blocked(2, 10, '只有在公会势力战中胜利的玩家才能入场。')

    def test_low_points(self):
        """已获胜但只积累 9 点，显示 21607。"""
        self.blocked(1, 9, '个人势力战点数不足')


if __name__ == '__main__':
    unittest.main()
