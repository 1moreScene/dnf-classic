"""独立解读 Citris PVF 并在隔离 CPU 对照门、落点和通行判定，另测真实 TCP 会话。"""
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import re
import mysql_database
import struct
import subprocess
import tempfile
import unittest

from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_EIP
from reference_pvf import Archive, fixture
from reference_world_exe import OriginalWorld
from test_characters import ROOT, CLIENT
import test_characters as characters
from test_town_presence import enter_street
from viewport import UI_WIDTH, check_frame


def entries(source, tag, size):
    """以原闭合标签和记录宽度分组，不调用项目解析器。"""
    values = [int(x) for section in re.findall(r"\[" + tag + r"\](.*?)\[/" + tag + r"\]", source, re.S)
              for x in section.split()]
    assert not len(values) % size
    return [values[i:i + size] for i in range(0, len(values), size)]


class GateMachine(OriginalWorld):
    """仅替换角色的坐标 getter，原命中、反向查询和搜索都执行固定映像的机器码。"""
    def install(self, source):
        """将来源矩形装入原 CNRDMap 容器，虚表 B8 仍调用 4B3B20。"""
        self.next_address = 0x2080000
        self.write_i(self.actor, self.actor_table)
        self.write_i(self.actor_table + 0xb8, 0x4b3b20)
        self.write_i(self.actor + 0xd4, self.owner)
        self.write_i(self.owner + 0x114, self.obj)
        self.write_i(self.obj + 0x40, self.map)
        for tag, address, size in [('town movable area', 0x150, 6), ('virtual movable area', 0x160, 4),
                                   ('guild agit entrance info', 0x170, 6)]:
            data = b''.join(struct.pack(f'<{size}i', *group) for group in entries(source, tag, size))
            self.write_vector(self.map + address, data)

    def run_code(self, address, owner, *args):
        """只运行目标函数，未正常返回即失败。"""
        stack = 0x200f000
        self.cpu.mem_write(stack, struct.pack('<I' + 'i' * len(args), self.stop, *args))
        self.cpu.reg_write(UC_X86_REG_ESP, stack)
        self.cpu.reg_write(UC_X86_REG_ECX, owner)
        self.cpu.emu_start(address, self.stop, count=2000000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        return self.cpu.reg_read(UC_X86_REG_EAX)

    def hit(self, x, y):
        """返回首条命中的门编号，保留重叠矩形顺序。"""
        self.write_i(self.actor + 4, x)
        self.write_i(self.actor + 8, y)
        ptr = self.run_code(0x48fda0, self.map, self.actor)
        return (ptr - self.read_i(self.map + 0x154)) // 24 if ptr else None

    def landing(self, origin):
        """先读网络中心，再按 AREA_USERS 的半径和步长对实际位置做通行修正。"""
        x, y = self.vector + 200, self.vector + 204
        self.run_code(0x4902d0, self.map, x, y, self.actor, *origin)
        wire = [self.read_i(x), self.read_i(y)]
        self.run_code(0x4a61a0, self.actor, x, y, *wire, 100, -1, 3)
        return wire, [self.read_i(x), self.read_i(y)]


class TownAreas(unittest.TestCase):
    """生产入口实际加载、绘制全部登记区域和所有地下城图集。"""
    def test_difficulty_selection(self):
        """对登记的全部选图入口和区间边界执行 B230FD 所调用的 B07940。"""
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        listing = archive.read('worldmap/worldmap.lst').decode('cp949')
        dungeons = {dungeon for path in re.findall(r'\d+\s+\x60([^\x60]+)\x60', listing)
                    for dungeon, _ in entries(archive.read('worldmap/' + path).decode('cp949'), 'dungeon', 2)}
        machine = GateMachine()
        self.assertEqual(len(dungeons), 57)
        disabled = {dungeon for dungeon in dungeons | {10999, 11000, 11999, 12000}
                    if machine.run_code(0xB07940, 0, dungeon) & 0xff}
        self.assertEqual(disabled & dungeons, {11000, 11001})
        self.assertEqual(disabled, {11000, 11001, 11999})

    def test_resources(self):
        """独立检查源目录、重打包正文、字符串表及 Rust 工具实际解析出的名称和位置。"""
        from reference_npk import filename_key, read_index, sha256
        from version_manifest import load_sources

        source = load_sources()['client']
        output = ROOT / 'dnf-client'
        manifest = json.loads((output / 'town-area-resources.json').read_bytes())
        for name in ('town-guide-resources.json', 'tutorial-arrow-resources.json'):
            guide = json.loads((output / name).read_bytes())
            manifest['scripts'].update(guide['scripts'])
            manifest['packages'].extend(guide['packages'])
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        tool = CLIENT.with_name('npk-tool' + CLIENT.suffix)
        archive = Archive.open(output / 'Script.pvf')
        for name, digest in manifest['scripts'].items():
            self.assertEqual(hashlib.sha256(archive.read(name)).hexdigest(), digest, name)
        for item in manifest['files']:
            self.assertEqual(sha256(output / item['path']), item['sha256'])

        def index(path):
            """独立读取 NPK 目录，完整正文摘要仅对选中条目计算。"""
            with path.open('rb') as stream:
                return read_index(stream, path.stat().st_size, key)

        def digest(stream, item):
            """直接按目录指向的字节区间核对每个 IMG。"""
            stream.seek(item['offset'])
            return hashlib.sha256(stream.read(item['bytes'])).hexdigest()

        for pack in manifest['packages']:
            original, packed = source / pack['source'], output / pack['output']
            self.assertEqual(sha256(original), pack['source_sha256'])
            self.assertEqual(sha256(packed), pack['sha256'])
            old = {row['path']: row for row in index(original)}
            rust = json.loads(subprocess.check_output([tool, 'list', packed]))
            with original.open('rb') as before, packed.open('rb') as after:
                for item, entry, decoded in zip(pack['entries'], index(packed), rust, strict=True):
                    self.assertEqual([decoded['path'], decoded['offset'], decoded['length']],
                                     [entry['path'], entry['offset'], entry['bytes']])
                    self.assertEqual(item['path'], entry['path'])
                    self.assertEqual(item['sha256'], digest(after, entry))
                    self.assertEqual(item['sha256'], digest(before, old[entry['path']]))

    def test_wdm_sections(self):
        """不完整的条件、错误闭合标签和未知段必须失败，合法样本仍能解出各字段。"""
        tool = CLIENT.with_name('pvf-tool' + CLIENT.suffix)
        source = (b'[name] \x60title\x60 [map image] \x60map.img\x60 0 '
                  b'[dungeon] 1 -1 [/dungeon] [hell dungeon] 1 '
                  b'[hell quest] 12 [/hell quest] [item condition] 23 1 [/item condition]')
        with tempfile.TemporaryDirectory() as temp:
            archive = Path(temp) / 'worldmap.pvf'
            for raw in [source, source.replace(b'1 -1', b'1'), source.replace(b'23 1', b'23'),
                        source.replace(b'[/hell quest]', b'[/dungeon]'), source + b' [invalid] 1']:
                archive.write_bytes(fixture([('test.wdm', raw)]))
                result = subprocess.run([tool, 'wdm', archive, 'test.wdm'], capture_output=True, timeout=10)
                if raw == source:
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertEqual(json.loads(result.stdout)['item_condition'], [[23, 1]])
                else:
                    self.assertNotEqual(result.returncode, 0)

    def test_maps(self):
        """直接读取登记表，不因缺失城镇、区域或选图而自动缩小检查范围。"""
        probe = CLIENT.parent / 'examples' / ('town_area_probe.exe' if os.name == 'nt' else 'town_area_probe')
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')

        def read(path):
            """当前登记表与地图脚本用 CP949 解码。"""
            return archive.read(path).decode('cp949')

        def listing(folder):
            """只跟随登记表中的实际编号。"""
            return {int(i): read(folder + '/' + p)
                    for i, p in re.findall(r'(\d+)\s+\x60([^\x60]+)\x60', read(f'{folder}/{folder}.lst'))}

        maps = {(t, int(i)): ('map/' + p.lower(), read('map/' + p))
                for t, town in listing('town').items()
                for i, p in re.findall(r'\[area\]\s+(\d+)\s+\x60([^\x60]+)\x60', town)}
        selection = listing('worldmap')
        with tempfile.TemporaryDirectory(dir=ROOT / 'artifacts') as output:
            result = subprocess.run([probe, output], cwd=ROOT, capture_output=True, timeout=180)
            self.assertEqual(result.returncode, 0, result.stderr.decode('utf8', 'replace'))
            data = json.loads(result.stdout)
            for frame in Path(output).rglob('*.png'):
                check_frame(frame)
            self.assertEqual(len(list(Path(output).glob('*.png'))), len(maps) + len(selection))
            self.assertEqual({int(p.stem) for p in (Path(output) / 'info').glob('*.png')},
                             {n for source in selection.values() for n, _ in entries(source, 'dungeon', 2)})
        self.assertEqual(len(maps), 50)
        self.assertEqual({(m['town'], m['area']) for m in data['areas']}, set(maps))
        self.assertEqual({w['id'] for w in data['worldmaps']}, set(selection))
        for w in data['worldmaps']:
            pairs = entries(selection[w['id']], 'dungeon', 2)
            self.assertEqual(w['map']['dungeons'], pairs)
            source = selection[w['id']]
            self.assertEqual(w['map']['hell_quest'], [n for n, in entries(source, 'hell quest', 1)])
            self.assertEqual(w['map']['item_condition'], entries(source, 'item condition', 2))
            flag = re.search(r'\[hell dungeon\]\s+(-?\d+)', source)
            self.assertEqual(w['map']['hell_dungeon'], int(flag[1]) if flag else None)
            image = re.search(r'\[map image\]\s+\x60([^\x60]+)\x60\s+(\d+)', source)
            self.assertEqual(w['map']['map_image'], [image[1], int(image[2])])
            self.assertEqual([d['id'] for d in w['dungeons']], list(dict.fromkeys(n for n, _ in pairs)))
        original = GateMachine()
        for m in data['areas']:
            key = m['town'], m['area']
            path, source = maps[key]
            self.assertEqual(m['path'], path)
            tiles, extra = [len(re.findall(r'\x60[^\x60]+\x60', block[1])) if block else 0 for block in
                            [re.search(r'\[' + tag + r'\](.*?)\[/' + tag + r'\]', source, re.S)
                             for tag in ('tile', 'extended tile')]]
            # 跟随相机保留原始逻辑范围，截图使用夹紧后的宽屏投影。
            self.assertEqual(m['end_camera'], [max(0, tiles * 224 - UI_WIDTH), extra // tiles * 120])
            for row, gate in zip(entries(source, 'town movable area', 6), m['gates'], strict=True):
                x, y, w, h, town, area = row
                original.install(source)
                self.assertEqual(gate['hits'], [original.hit(a, b) for a, b in
                                                [(x,y), (x+w-1,y+h-1), (x+w,y), (x,y+h)]])
                target = gate['target']
                if town == -2:
                    self.assertTrue(target['guild'])
                elif town == -1:
                    self.assertIn(target['worldmap'], selection)
                elif target.get('missing_return'):
                    self.assertEqual((key, town, area), ((8, 4), 2, 2))
                    self.assertFalse(any(row[4:] == list(key) for row in
                                         entries(maps[town, area][1], 'town movable area', 6)))
                else:
                    original.install(maps[town, area][1])
                    center, adjusted = original.landing(key)
                    self.assertEqual(target['entry']['position'], center, key)
                    self.assertEqual(target['adjusted'], adjusted, (key, town, area))


class Travel(unittest.TestCase):
    """沿用临时账号、随机端口与独立 MySQL 夹具。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui

    def select_gate(self, peer, slot, saved, town, area, permissions=False):
        """分别核对选角应答的存档城镇、首次位置确认和区域成员表。"""
        peer.send(4, bytes([slot]))
        kind, opcode, body = peer.receive()
        self.assertEqual((kind, opcode, body[0]), (1, 4, 1))
        actor = struct.unpack_from('<H', body, 9)[0]
        # 临时角色没有会员与任务分组，尾部只有教学模块 30。
        self.assertEqual(body[-9:], bytes([0, saved, 0, 1, 30, 0, 0, 0, 0]))
        peer.read_player_sync()
        if permissions:
            self.assertEqual(peer.receive()[:2], (0, 5))
        peer.send(37, struct.pack('<HHBH', 474, 234, 5, 0))
        self.assertEqual(peer.receive()[:2], (0, 3))
        self.assertEqual(peer.receive(), characters.WELCOME_FRAME)
        row = struct.pack('<HBBHHBB', actor, town, area, 474, 234, 5, 3)
        self.assertEqual(peer.receive(), (0, 23, row))
        self.assertEqual(peer.receive(), (0, 24, bytes([town, area, 1, 0]) + row[:2] + row[4:]))

    def test_reselect_after_crossing_town(self):
        """实际出门跨城，换角色后重选，再重启服务检查正式客户端进入的地图。"""
        peer = self.peer()
        peer.roster()
        for name in ('跨城测试', '留在防线'):
            self.assertEqual(peer.create(name)[0], b'\1')
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            with db:
                db.execute('INSERT INTO dungeon_permissions SELECT character_id,2,1 FROM characters WHERE slot_index=0')
            self.select_gate(peer, 0, 1, 1, 1, True)
            for x, y, direction, town, area, target_x, target_y in (
                    (474, 326, 2, 1, 0, 785, 158), (13, 252, 4, 2, 1, 3787, 277)):
                peer.send(37, struct.pack('<HHBH', x, y, direction, 100))
                peer.send(38, struct.pack('<BBHHB', town, area, target_x, target_y, 5))
                self.assertEqual(peer.receive(), (1, 38, bytes(2)))
                self.assertEqual([peer.receive()[1] for _ in range(2)], [23, 24])
            peer.send(7)
            self.assertEqual(peer.receive(), (1, 7, b'\1\0'))
            query = ('SELECT town,area,x,y FROM character_area JOIN characters USING(character_id) '
                     'ORDER BY slot_index')
            self.assertEqual(db.execute(query).fetchall(), [(2, 1, 3787, 277)])
            # 尚未发送首个位置包就返回选角，不能提前覆盖街道存档。
            peer.send(4, bytes([0]))
            self.assertEqual(peer.receive()[2][-8], 2)
            peer.read_player_sync()
            self.assertEqual(peer.receive()[:2], (0, 5))
            peer.send(7)
            self.assertEqual(peer.receive(), (1, 7, b'\1\0'))
            self.assertEqual(db.execute(query).fetchall(), [(2, 1, 3787, 277)])
            for slot, town, area in [(1, 1, 1), (0, 2, 5)]:
                self.select_gate(peer, slot, town, town, area, True)
                peer.send(7)
                self.assertEqual(peer.receive(), (1, 7, b'\1\0'))
            self.assertEqual(db.execute(query).fetchall(), [(2, 5, 474, 234), (1, 1, 474, 234)])
        peer.close()
        self.stop()
        self.start()
        data, _ = self.ui([dict(type='wait_server'), dict(type='key', key='Enter'), dict(type='wait_server')])
        self.assertEqual(data['ui']['path'], 'map/hendonmyre/gate_hendon.map')
        self.assertEqual(data['town']['entry']['area'], 5)

    def test_saved_town_gates(self):
        """从各城镇的旧记录重选，势力战与公会基地保留应答原值并进入赫顿玛尔。"""
        peer = self.peer()
        peer.roster()
        self.assertEqual(peer.create('城镇入口')[0], b'\1')
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            for saved, town, area in [(3, 3, 2), (4, 4, 1), (5, 5, 1), (6, 6, 4), (7, 2, 5), (8, 2, 5)]:
                with self.subTest(saved=saved):
                    with db:
                        db.execute('REPLACE INTO character_area '
                                   'SELECT character_id,?,0,100,200,4 FROM characters', (saved,))
                    self.select_gate(peer, 0, saved, town, area)
                    peer.send(7)
                    self.assertEqual(peer.receive(), (1, 7, b'\1\0'))
                    self.assertEqual(db.execute('SELECT town,area,x,y,direction FROM character_area').fetchone(),
                                     (town, area, 474, 234, 5))
            with db:
                db.execute('UPDATE character_area SET town=7,area=0')
        peer.close()
        data, _ = self.ui([dict(type='wait_server'), dict(type='key', key='Enter'), dict(type='wait_server')])
        self.assertEqual(data['ui']['path'], 'map/hendonmyre/gate_hendon.map')
        self.assertEqual(data['town']['entry']['town'], 2)

    def test_held_direction_across_areas(self):
        """每个方向只按一次，持续经过插图、同城双向门，核对新区域首帧和相反方向的优先级。"""
        peer = self.peer()
        peer.roster()
        peer.create('连续过门')
        peer.close()

        def key(direction, down):
            """沿用窗口的物理按键入口，不靠系统重复按键恢复行走。"""
            return dict(type='physical_key_state', key='Arrow' + direction, down=down)

        def tick(ms):
            """推进地图时钟，跨区并不补算旧区域经过的时间。"""
            return dict(type='tick', milliseconds=ms)

        def mark(name):
            """保留同一个角色在一次连续行走中的位置和朝向。"""
            return dict(type='checkpoint', name=name)

        wait = dict(type='wait_server')
        events = [wait, dict(type='key', key='Enter'), wait, key('Down', True), tick(630), wait,
                  mark('picture'), tick(600), mark('held_down'), key('Down', False),
                  key('Right', True), tick(1499), mark('turn'), tick(1), mark('street'),
                  tick(1920), wait, mark('arrival'), tick(80), mark('first'),
                  tick(100), mark('held'), key('Left', True), tick(180), wait, mark('back'),
                  tick(80), mark('further'), key('Left', False), mark('older'),
                  key('Right', False), tick(100), mark('stop')]
        states = {k: v['town'] for k, v in self.ui(events)[0]['checkpoints'].items()}

        def axis(label, index=0):
            """读取本地实际的浮点位置和轴速度，避免只验证入场通知。"""
            return states[label]['player']['axes'][index]

        self.assertGreater(axis('picture', 1)['velocity'], 0)
        self.assertGreater(axis('held_down', 1)['position'], axis('picture', 1)['position'])
        self.assertEqual(states['turn']['cutscene']['elapsed_ms'], 2099)
        self.assertEqual(axis('turn', 1)['position'], axis('held_down', 1)['position'])
        self.assertGreater(axis('turn')['position'], axis('held_down')['position'])
        self.assertGreater(axis('street')['position'], axis('turn')['position'])
        self.assertEqual(axis('street')['velocity'], axis('turn')['velocity'])
        for name, area, direction in [('arrival', 2, 'Right'), ('back', 0, 'Left')]:
            self.assertEqual(states[name]['entry']['area'], area)
            self.assertEqual(states[name]['motion'], dict(moving=True, facing=direction))
        self.assertGreater(axis('arrival')['velocity'], 0)
        self.assertGreater(axis('first')['position'], axis('arrival')['position'])
        self.assertGreater(axis('held')['position'], axis('first')['position'])
        self.assertLess(axis('back')['velocity'], 0)
        self.assertLess(axis('further')['position'], axis('back')['position'])
        self.assertGreater(axis('older')['velocity'], 0)
        self.assertEqual(axis('stop')['velocity'], 0)
        self.assertEqual(axis('stop')['position'], axis('older')['position'])

    def test_release_during_entry(self):
        """过门前按住的方向在插图期间松开或失焦，新区域不得恢复该方向。"""
        peer = self.peer()
        peer.roster()
        peer.create('过门松键')
        peer.close()
        wait = dict(type='wait_server')
        down = dict(type='physical_key_state', key='ArrowDown', down=True)
        for label, release in [('release', [dict(down, down=False)]),
                               ('focus', [dict(type='window_focus', value=False),
                                          dict(type='window_focus', value=True)])]:
            events = [wait, dict(type='key', key='Enter'), wait, down, dict(type='tick', milliseconds=630),
                      wait, dict(type='checkpoint', name='picture')] + release
            events += [dict(type='tick', milliseconds=2100), dict(type='tick', milliseconds=160)]
            data, _ = self.ui(events, label)
            picture = data['checkpoints']['picture']['town']
            self.assertIn('cutscene', picture)
            for before, after in zip(picture['player']['axes'], data['town']['player']['axes']):
                self.assertEqual(after['position'], before['position'], label)
                self.assertEqual(after['velocity'], 0, label)
            self.assertFalse(data['town']['motion']['moving'], label)

    def test_round_trip(self):
        """经按键积分走出房间、选择第二张图、返回并再次走进房间，不改游戏坐标。"""
        peer = self.peer()
        peer.roster()
        peer.create('往返测试')
        peer.close()
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            db.execute('UPDATE characters SET level=2')
            db.commit()
        events = [dict(type='wait_server'), dict(type='key', key='Enter'), dict(type='wait_server')]

        def walk(direction, ms, name):
            """先按键后积分，松键再等真实响应。"""
            key = 'Arrow' + direction
            events.extend([dict(type='key_state', key=key, down=True), dict(type='tick', milliseconds=ms),
                           dict(type='key_state', key=key, down=False), dict(type='wait_server'),
                           dict(type='checkpoint', name=name)])

        events += enter_street() + [dict(type='checkpoint', name='street')]
        walk('Down', 600, 'center')
        walk('Right', 3420, 'gate')
        walk('Right', 2860, 'world')
        events.extend([dict(type='tick', milliseconds=1700), dict(type='click', control='worldmap-dungeon-1'),
                       dict(type='checkpoint', name='second'), dict(type='click', control='worldmap-back'),
                       dict(type='checkpoint', name='closed')])
        walk('Left', 2850, 'back')
        walk('Left', 3390, 'tree')
        walk('Up', 630, 'room')
        walk('Up', 520, 'inside')
        walk('Down', 490, 'out')
        walk('Down', 600, 'again')
        walk('Left', 3460, 'restricted')
        # dialog_Linus_20 的通关条件位于换行后的第二段，通道提示不登记技能引导。
        events.extend([dict(type='tick', milliseconds=2000), dict(type='key', key='Enter'),
                       dict(type='checkpoint', name='condition'), dict(type='key', key='Escape'),
                       dict(type='checkpoint', name='dismissed')])
        data, _ = self.ui(events)
        states = data['checkpoints']
        self.assertEqual(states['street']['town']['entry']['position'], [785,158])
        self.assertEqual(states['gate']['town']['entry']['area'], 2)
        self.assertEqual(states['world']['worldmap']['selected'], 0)
        self.assertEqual(states['second']['worldmap']['selected'], 1)
        self.assertEqual([v['id'] for v in states['second']['worldmap']['dungeons']], [1,2])
        self.assertIsNone(states['closed']['worldmap'])
        self.assertEqual(states['closed']['town']['entry']['area'], 2)
        self.assertEqual(states['back']['town']['entry']['area'], 0)
        self.assertEqual(states['room']['town']['entry']['position'], [474,336])
        self.assertEqual(states['room']['town']['player']['axes'][1]['position'], 333)
        self.assertEqual(states['out']['town']['entry']['area'], 0)
        self.assertIsNone(states['restricted']['flow']['modal'])
        guide = states['restricted']['game_ui']['npc_dialog']
        self.assertEqual(guide['tutorial'], 19)
        self.assertEqual(guide['title'], '缺少赫顿玛尔地图')
        self.assertIn('你要去赫顿玛尔吗', guide['message'])
        self.assertIn('通关洛兰深处', states['condition']['game_ui']['npc_dialog']['message'])
        self.assertNotIn('npc-dialog:skip', states['condition']['control_names'])
        self.assertIsNone(states['dismissed']['game_ui']['npc_dialog'])
        self.assertEqual(states['dismissed']['game_ui']['completed_modules'],
                         states['restricted']['game_ui']['completed_modules'])
        self.assertEqual(guide['face'], ['Interface/NPC_Dialog_Face.img', 0])
        self.assertNotIn('<npc::', guide['message'])
        self.assertIn('npc-dialog:body', states['restricted']['control_names'])
        self.assertNotIn('message-title', states['restricted']['control_names'])
        self.assertEqual(states['restricted']['town']['entry']['town'], 1)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT town,area FROM character_area').fetchone(), (1,0))

    def test_locked_and_escape(self):
        """新角色的第二个地下城只能查看，取消选图后站在原门中不会再弹出。"""
        peer = self.peer()
        peer.roster()
        peer.create('选图限制')
        peer.close()
        events = [dict(type='wait_server'), dict(type='key', key='Enter'), dict(type='wait_server')]
        events += enter_street()
        for key, ms in [('ArrowDown', 600), ('ArrowRight', 3420), ('ArrowRight', 2860)]:
            events.extend([dict(type='key_state', key=key, down=True), dict(type='tick', milliseconds=ms),
                           dict(type='key_state', key=key, down=False), dict(type='wait_server')])
        events.extend([dict(type='tick', milliseconds=1700), dict(type='pointer', x=240, y=316),
                       dict(type='mouse', down=True), dict(type='mouse', down=False),
                       dict(type='checkpoint', name='locked'), dict(type='key', key='Escape'),
                       dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                       dict(type='checkpoint', name='returned')])
        data, _ = self.ui(events)
        states = data['checkpoints']
        self.assertEqual(states['locked']['worldmap']['level'], 1)
        self.assertEqual(states['locked']['worldmap']['selected'], 0)
        self.assertIn('worldmap-info-1-header', states['locked']['control_names'])
        self.assertNotIn('worldmap-info-1-header', states['returned']['control_names'])
        self.assertIsNone(states['returned']['worldmap'])
        self.assertEqual(states['returned']['town']['entry']['area'], 2)

    def test_denial_and_confirmation(self):
        """拒绝未踩门、伪造落点及越过准入条件的请求，检查原命令和两份通知。"""
        p = self.peer()
        p.roster()
        p.create('区域协议')
        p.send(4, b'\0')
        actor = struct.unpack_from('<H', p.receive()[2], 9)[0]
        p.read_player_sync()
        p.send(37, struct.pack('<HHBH',474,234,5,0))
        self.assertEqual([p.receive()[1] for _ in range(4)], [3,12,23,24])
        p.send(15)
        self.assertEqual(p.receive(), (1,15,b'\0\1'))
        p.send(38, struct.pack('<BBHHB',1,0,785,158,5))
        self.assertEqual(p.receive(), (1,38,b'\0\1'))
        p.send(37, struct.pack('<HHBH',474,326,2,100))
        p.send(38, struct.pack('<BBHHB',1,0,785,159,5))
        self.assertEqual(p.receive(), (1,38,b'\0\1'))
        p.send(38, struct.pack('<BBHHB',1,0,785,158,5))
        self.assertEqual(p.receive(), (1,38,b'\0\0'))
        body = struct.pack('<HBBHHBB',actor,1,0,785,158,5,3)
        self.assertEqual(p.receive(), (0,23,body))
        self.assertEqual(p.receive(), (0,24,bytes([1,0,1,0])+body[:2]+body[4:]))
        p.send(37, struct.pack('<HHBH',13,252,4,100))
        p.send(38, struct.pack('<BBHHB',2,1,3787,277,5))
        self.assertEqual(p.receive(), (1,38,b'\0\1'))
        # 选图请求只接受来源区域的地下城门。关闭前的位置更新不能移走门内角色。
        p.send(37, struct.pack('<HHBH', 1554, 261, 6, 100))
        p.send(38, struct.pack('<BBHHB', 1, 2, 8, 247, 5))
        self.assertEqual(p.receive(), (1, 38, b'\0\0'))
        self.assertEqual([p.receive()[1] for _ in range(2)], [23, 24])
        p.send(37, struct.pack('<HHBH', 650, 241, 6, 100))
        p.send(15)
        self.assertEqual(p.receive(), (1, 15, b'\1'))
        self.assertEqual(p.receive(), (0, 27, bytes(6)))
        p.send(37, struct.pack('<HHBH', 8, 247, 4, 100))
        p.send(15)
        self.assertEqual(p.receive(), (1, 15, b'\0\1'))
        p.send(142)
        p.send(15)
        self.assertEqual(p.receive(), (1, 15, b'\1'))
        self.assertEqual(p.receive(), (0, 27, bytes(6)))
