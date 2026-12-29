"""深渊选图、切换、拒绝和支付使用实际频道与离屏客户端，临时库只负责准备存档。"""
from contextlib import closing
import mysql_database
import unittest

import test_characters as characters
import test_dungeon_session as dungeon
import test_party as party


class HellSelection(unittest.TestCase):
    """洛兰两个普通入口与比尔马克共用一张 WDM，首个气泡没有封印房。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui
    create = dungeon.DungeonSession.create
    clients = party.PartyTests.clients
    player = party.PartyTests.player

    def prepare(self, *, completed=True, ticket=True):
        """开放 428 的比尔马克并区分 2610 接取与完成，3209 与 4158 分开记录。"""
        self.create()
        self.unlock(completed, ticket)

    def unlock(self, completed=True, ticket=True):
        """在临时数据库为各个独立存档设置相同入场条件。"""
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=60')
            db.execute('INSERT INTO character_completed_quests SELECT character_id,428 FROM characters')
            if completed:
                db.execute('INSERT INTO character_completed_quests SELECT character_id,2610 FROM characters')
            else:
                db.execute('INSERT INTO character_quests SELECT character_id,2610,1 FROM characters')
            db.execute('INSERT INTO character_items(character_id,space,slot,item_id) '
                       'SELECT character_id,0,73,3209 FROM characters')
            if ticket:
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id) '
                           'SELECT character_id,0,105,4158 FROM characters')

    def remaining(self):
        """从已提交的临时存档确认资格检查和扣票没有分开提交。"""
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            return db.execute('SELECT item_id,additional FROM character_items '
                              'WHERE item_id IN (3209,4158) ORDER BY item_id').fetchall()

    def test_select_and_enter(self):
        """从普通气泡切换，检查完整 ANI 层、恢复列表、再次选择和加载后的背包。"""
        self.prepare()
        toggle = dict(type='click', control='worldmap-hell')
        folder = characters.ROOT / 'artifacts/hellparty'
        folder.mkdir(exist_ok=True, parents=True)
        events = dungeon.gate_events() + [
            toggle, dict(type='tick', milliseconds=130), dict(type='checkpoint', name='hell',
                  screenshot=str(self.root / 'selection.png')),
            toggle, dict(type='checkpoint', name='ordinary'), toggle,
            dict(type='click', control='worldmap-start'), dict(type='wait_server'),
            dict(type='tick', milliseconds=1000), dict(type='wait_server'),
            dict(type='tick', milliseconds=2400), dict(type='key', key='n'),
            dict(type='checkpoint', name='map', screenshot=str(self.root / 'map.png'))]
        data, _ = self.ui(events)
        for filename in ('selection.png', 'map.png'):
            (folder / filename).write_bytes((self.root / filename).read_bytes())
        states = data['checkpoints']
        before = states['gate']['worldmap']
        self.assertEqual([d['id'] for d in before['dungeons']], [1, 2, 1500])
        active = states['hell']
        self.assertTrue(active['worldmap']['hell'])
        self.assertEqual([d['id'] for d in active['worldmap']['dungeons']], [1500])
        self.assertEqual(active['worldmap']['selected'], 0)
        self.assertEqual([n for n in active['control_names'] if n.startswith('worldmap-hell-fire-')],
                         [f'worldmap-hell-fire-{i}' for i in range(5)])
        controls = dict(zip(active['control_names'], active['ui']['states']))
        flames = [controls[f'worldmap-hell-fire-{i}'] for i in range(5)]
        self.assertEqual([f['position'] for f in flames], [[-29 + 127*i, 413] for i in range(5)])
        frames = [f['animation']['frame'] for f in flames]
        self.assertEqual(frames, [(frames[0] + i) % 9 for i in range(5)])
        self.assertIn('worldmap-hell-heading', active['control_names'])
        self.assertEqual(states['ordinary']['worldmap']['dungeons'], before['dungeons'])
        self.assertNotIn('worldmap-hell-background', states['ordinary']['control_names'])
        self.assertEqual(data['dungeon']['phase'], 'Ready')
        self.assertIn(data['dungeon']['start']['dungeon_flags'], (1, 2))
        self.assertEqual(data['dungeon']['start']['info']['Create']['hell_enabled'], 1)
        self.assertIn('dungeon-map-seal', states['map']['control_names'])
        self.assertEqual(self.remaining(), [])

    def test_two_clients(self):
        """两个正式客户端经组队窗口入场，队员只接收通知，核对双方的门票、地图和封印标记。"""
        accounts = [self.player(name, False) for name in ('深渊队长', '深渊队员')]
        self.unlock()
        gate = dungeon.gate_events()
        start = gate[:-6] + [dict(type='wait_status', town_players=1)]
        sync = dict(type='wait_server')
        ready = dict(type='wait_status', party_size=2, connected=True)
        load = [dict(type='wait_status', room=True), dict(type='tick', milliseconds=1000), sync,
                dict(type='tick', milliseconds=2400), dict(type='key', key='n'),
                dict(type='checkpoint', name='room')]
        leader = start + [dict(type='key', key=']'), dict(type='click', control='party-edit'),
                          dict(type='click', control='party-save'), sync, dict(type='wait_status', invitation=True),
                          dict(type='key', key='Enter'), sync, ready] + gate[-6:] + [
            dict(type='click', control='worldmap-hell'), dict(type='click', control='worldmap-start'), sync] + load
        guest = start + [dict(type='wait_status', party_count=1), dict(type='key', key=']'),
                         dict(type='click', control='party-details-1'), dict(type='click', control='party-join-1'),
                         sync, ready] + load
        a, b = self.clients(accounts, [leader, guest], output='hellparty')
        self.assertEqual(a['gate']['party']['hell_percent'], 1)
        for point in (a['room'], b['room']):
            self.assertEqual(point['dungeon']['phase'], 'Ready')
            self.assertIn(point['dungeon']['start']['dungeon_flags'], (1, 2))
            self.assertIn('dungeon-map-seal', point['control_names'])
        self.assertEqual(a['room']['dungeon']['start'], b['room']['dungeon']['start'])
        self.assertEqual(self.remaining(), [])

    def test_missing_ticket(self):
        """缺 4158 时保留普通票，恢复选图并能切回普通模式。"""
        self.prepare(ticket=False)
        toggle = dict(type='click', control='worldmap-hell')
        data, _ = self.ui(dungeon.gate_events() + [
            toggle, dict(type='click', control='worldmap-start'), dict(type='wait_server'),
            dict(type='checkpoint', name='rejected'), toggle])
        rejected = data['checkpoints']['rejected']['worldmap']
        self.assertTrue(rejected['hell'])
        self.assertFalse(rejected['submitted'])
        self.assertFalse(data['worldmap']['hell'])
        self.assertIsNone(data['dungeon'])
        self.assertEqual(self.remaining(), [(3209, 1)])

    def test_active_is_not_completed(self):
        """接取深渊任务不能启用挑战按钮。"""
        self.prepare(completed=False)
        data, _ = self.ui(dungeon.gate_events() + [
            dict(type='click', control='worldmap-hell')])
        self.assertFalse(data['worldmap']['hell'])
        self.assertEqual(self.remaining(), [(3209, 1), (4158, 1)])


class OriginalSelection(unittest.TestCase):
    """在隔离映像中执行原选图模式和火焰摆放，替换外部资源及绘制调用。"""

    def test_leader_switch(self):
        """非队长点击不切换，队长两次切换都用本次 WDM 重建列表。"""
        from reference_passive_action import PassiveActionMachine
        m = PassiveActionMachine()
        self.assertEqual(m.read(0x438438 + 27 * 4), 0x42991B)
        self.assertEqual(m.read(0x438438 + 221 * 4), 0x4298C4)
        m.write(m.obj + 0x1C0, m.action)
        m.write(m.obj + 0x1D8, 3)
        m.write(0x108C6CC, m.slots)
        m.write(0x108C6BC, m.custom)
        m.write(m.custom + 0x2C, m.last)
        m.stub(0xBC94B0, 0, result=1)
        m.stub(0x570FE0, 0, result=2)
        m.stub(0xB24310, 1, 1)
        for leader, mode in [(m.custom, 0), (m.last, 1), (m.custom, 1), (m.last, 0)]:
            m.write(m.slots + 0x10 + 2 * 4, leader)
            m.log.clear()
            m.call(0xB24400, m.obj)
            self.assertEqual(m.read(m.obj + 0x1BC), mode)
            self.assertEqual([args for pc, _, args in m.log if pc == 0xB24310],
                             [[3]] if leader == m.last else [])

    def test_fire_positions(self):
        """在 B2486C 执行五次更新与绘制，核实每个独立对象和屏幕锚点。"""
        from reference_passive_action import PassiveActionMachine
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_ESP
        m = PassiveActionMachine()
        objects = [m.action + 0x180 * i for i in range(5)]
        m.write(m.obj + 0x1C4, *objects)
        m.write(0x116A524, m.slots)
        m.stub(0xADABE0, 0)
        m.stub(0xAD9230, 4, 4)
        m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
        m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
        m.run(0xB2486C, 0xB248AB)
        self.assertEqual([obj for pc, obj, _ in m.log if pc == 0xADABE0], objects)
        self.assertEqual([(obj, args) for pc, obj, args in m.log if pc == 0xAD9230],
                         [(obj, [m.slots, x & 0xFFFFFFFF, 413, 0])
                          for obj, x in zip(objects, (-29, 98, 225, 352, 479))])

    def test_original_selection_images(self):
        """核对界面底图及循环 ANI 逐帧像素，使用原包正文和运行时解码两条路径。"""
        from hashlib import sha256
        import json
        import subprocess
        from reference_ani import parse
        from reference_npk import decode_pixels, filename_key, parse_img
        from reference_pvf import Archive
        from test_hellparty_resources import DATA, TOOL, entries
        from version_manifest import ROOT, load_sources

        manifest = json.loads((DATA / 'worldmap-hell-resources.json').read_bytes())
        path = 'worldmap/animation/hellfire.ani'
        raw = Archive.open(DATA / 'Script.pvf').read(path)
        self.assertEqual(manifest['scripts'], {path: sha256(raw).hexdigest()})
        ani = parse(raw)
        expected = {'sprite/interface/selectdungeonhell.img': {0}}
        for frame in ani['frames']:
            name = 'sprite/' + ani['image_paths'][frame['image_path_index']]['text'].lower()
            expected.setdefault(name, set()).add(frame['image_frame'])
        self.assertEqual(expected['sprite/interface/selectdungeonhellfire.img'], set(range(9)))
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        source = load_sources()['client']
        for package in manifest['packages']:
            output = DATA / package['output']
            self.assertEqual(sha256(output.read_bytes()).hexdigest(), package['sha256'])
            packed = dict(entries(output, key))
            original = dict(entries(source / package['source'], key, packed))
            self.assertEqual(packed.keys(), original.keys())
            for name, body in original.items():
                self.assertEqual(sha256(body).digest(), sha256(packed[name]).digest(), name)
                img = parse_img(body)
                for number in expected.pop(name):
                    pixels = decode_pixels(body, img, number)[1]
                    result = json.loads(subprocess.check_output([TOOL, 'frame', output, name, str(number)]))
                    self.assertEqual(result['pixel_sha256'], sha256(pixels).hexdigest())
        self.assertFalse(expected)
