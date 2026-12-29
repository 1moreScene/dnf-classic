"""经雪域街道组队进入七个普通迷宫。用原指令决定回放时间，检查 0E、15、13、14 两端的结果。"""
from contextlib import closing
import mysql_database
import unittest

import test_active_status_party as party
from reference_active_status_exe import OriginalActiveStatus
from test_dungeon_session import return_to_selection
from test_town_presence import enter_street, walk


class CharnakParty(unittest.TestCase):
    """两份本机测试客户端、独立账号和隔离频道。只在自己的角色请求异常。"""
    setUp = party.ActiveStatusParty.setUp
    start = party.ActiveStatusParty.start
    stop = party.ActiveStatusParty.stop
    tearDown = party.ActiveStatusParty.tearDown
    player = party.ActiveStatusParty.player
    run_actor = party.ActiveStatusParty.run_actor
    run_room = party.ActiveStatusParty.run_room

    @classmethod
    def setUpClass(cls):
        """在启动临时服务器前取得本次构建的离屏程序。"""
        cls.program = party.build_test_program()

    def peer(self, login=True):
        """调试构建在建角时需要装入配置和档案，预留与离屏进程相同的等待上限。"""
        connection = party.ActiveStatusParty.peer(self, login)
        connection.sock.settimeout(90)
        return connection

    def check_room(self, selection, positions, maps, monsters):
        """两端使用实际城镇和入场流程，到期前一毫秒与到期时各取一次控制席的 HP。"""
        accounts = [self.player(name, False) for name in ('雪域甲', '雪域乙')]
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.execute('INSERT INTO character_area SELECT character_id,5,1,474,234,5 FROM characters')

        original = OriginalActiveStatus(actor_level=60)
        self.assertEqual(original.generate(1, 5)[0], 0)
        freeze_ms, _ = original.generate(1, 60)
        stone_ms, parameters = original.generate(7, 42)
        self.assertEqual((stone_ms, parameters), (1164, [2000]))

        def wait(**fields):
            """以网络更新后的状态放行，不依赖进程调度顺序。"""
            return dict(type='wait_status', **fields)

        def tick(milliseconds):
            """推进本机游戏时钟。"""
            return dict(type='tick', milliseconds=milliseconds)

        def shot(name):
            """取正式场景的可观察状态。"""
            return dict(type='checkpoint', name=name)

        def click(control):
            """点击当前可用的命名控件。"""
            return dict(type='click', control=control)

        sync = dict(type='wait_server')
        roster = dict(type='key', key=']')
        start = [sync, dict(type='key', key='Enter'), sync] + enter_street()
        # 从雪域赛丽亚房间出口沿可走区域经过街道和选图入口前的区域。
        for direction, ms in [('Down', 290), ('Left', 1300), ('Up', 1000), ('Left', 4400), ('Left', 1000)]:
            start += walk(direction, ms)
        start += [wait(town_players=1)]
        pair = wait(party_size=2, connected=True)
        host = start + [roster, click('party-edit'), click('party-save'), sync,
                        wait(invitation=True), click('party-yes'), sync, pair]
        guest = start + [wait(party_count=1), roster, click('party-details-1'), click('party-join-1'), sync, pair]
        load = [wait(room=True), tick(1000), sync, tick(2400), shot('entry')]
        host += walk('Left', 3500) + [wait(worldmap=True), tick(1700)]
        if selection:
            host += [click(f'worldmap-dungeon-{selection}'), tick(1100)]
        host += [click('worldmap-start'), sync] + load
        guest += [wait(worldmap=True)] + load
        # 队员先加速，确认看见队长冰冻后再祝福。石化由队长正常到期，不向观察席注入对象或伤害。
        host += [wait(member_status='[haste]'), dict(type='fixture_status', id=1, level=60),
                 tick(16), wait(member_status='[bless]'), dict(type='fixture_status', id=1, remove=True),
                 dict(type='fixture_status', id=7, level=42), tick(stone_ms - 1), shot('holding'),
                 tick(1), shot('stone'), wait(party_size=1)]
        guest += [dict(type='fixture_status', id=12), wait(member_status='[freeze]'), shot('freeze'),
                  dict(type='fixture_status', id=13), wait(member_status_object=48011, member_damage=True),
                  shot('stone'), *return_to_selection()]
        local, remote = self.run_room(self.program, accounts, host, guest)
        a, b = (state['entry']['dungeon'] for state in (local, remote))
        # 斯卡萨两处起点的 [greed] 都是 C，9300、9301 都有起始矩形。坐标和所选 MAP 分开核对。
        self.assertEqual((a['phase'], b['phase']), ('Ready', 'Ready'))
        self.assertEqual(a['start']['position'], b['start']['position'])
        coordinate = tuple(a['start']['position'])
        self.assertIn(coordinate, positions)
        self.assertEqual(a['map_index'], b['map_index'])
        self.assertIn(a['map_index'], maps)
        self.assertEqual(a['start']['map_random_seed'], b['start']['map_random_seed'])
        for room in (a, b):
            self.assertCountEqual([m['index'] for m in room['battle']['monsters']], monsters)
        self.assertEqual([(m['identity'], m['index'], m['master']) for m in a['battle']['monsters']],
                         [(m['identity'], m['index'], m['master']) for m in b['battle']['monsters']])
        frozen = remote['freeze']['dungeon']['others'][0]['statuses']['[freeze]'][0]
        self.assertEqual((frozen['level'], frozen['duration']), (60, freeze_ms))
        holding = local['holding']['dungeon']
        stone = holding['statuses']['[stone]'][0]
        self.assertEqual((stone['level'], stone['duration'], stone['elapsed'], stone['parameters']),
                         (42, stone_ms, stone_ms - 1, parameters))
        self.assertEqual(holding['hp'], a['hp'])
        expired = local['stone']['dungeon']
        observed = remote['stone']['dungeon']['others'][0]
        self.assertNotIn('[stone]', expired['statuses'])
        self.assertNotIn('[stone]', observed['statuses'])
        self.assertEqual(observed['status_object'], 48011)
        damage = observed['damage_report']
        self.assertEqual(damage['target'], stone['source']['identity'])
        self.assertGreater(damage['applied'], 0)
        self.assertEqual(damage['applied'], holding['hp'] - expired['hp'])
        self.assertEqual(damage['hp'], observed['hp'])
        self.assertEqual(observed['hp'], expired['hp'])


    def test_ridge_stone(self):
        """山脊首房的四只班图战士。"""
        self.check_room(0, {(0, 3)}, {5601}, [1012] * 4)

    def test_cold_boy(self):
        """冰心少年首房的四只冰奈斯。"""
        self.check_room(1, {(1, 0)}, {5801}, [600] * 4)

    def test_ricu(self):
        """利库天井两种布局的入口。"""
        self.check_room(2, {(1, 3)}, {9002}, [1013] * 4 + [1012] * 4)

    def test_white_land(self):
        """白色废墟入口的两组怪物。"""
        self.check_room(3, {(1, 3)}, {9200}, [1016] * 3 + [61453] * 3)

    def test_palace(self):
        """冰雪宫殿首房的班图女战士。"""
        self.check_room(4, {(0, 1)}, {9100}, [1013] * 6)

    def test_scasa(self):
        """斯卡萨之巢的入口。"""
        self.check_room(5, {(1, 3), (0, 3)}, {9300, 9301}, [61700] * 4)

    def test_bwanga(self):
        """布万加的修炼场无任务时的入口。"""
        self.check_room(6, {(0, 0)}, {16010}, [61450] * 4)


if __name__ == '__main__':
    unittest.main()
