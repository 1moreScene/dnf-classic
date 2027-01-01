"""正式角色会话进入洛兰，独立检查房间、输入和加载顺序。"""
from viewport import HEIGHT, INSET, SIZE, WIDTH, camera_x
from functools import cache
from contextlib import closing
import hashlib
import subprocess
import json
import re
import mysql_database
import struct
import unittest

import test_characters as characters
import test_town_presence as town
from reference_npk import decode_pixels, filename_key, parse_img, read_index, sha256
from reference_cutscene import extend_picture
from test_ui_runtime import png
from version_manifest import load_sources
from reference_dungeon_exe import DungeonMachine, loading_data
from test_dungeon import Archive, PVF, block, numbers


@cache
def map_span(path):
    """从安装包的 MAP 声明取得真实地砖列数，避免由相机位置反推边界。"""
    source = Archive.open(PVF).read(path).decode('cp949')
    return len(re.findall(r"\x60[^\x60]+\x60", block(source, "tile"))) * 224


def camera(room):
    """实际宽屏首列的世界坐标，换算到以居中界面为原点的坐标系。"""
    x, y = room['camera']
    return camera_x(x, map_span(room['map_path'])) + INSET, y


def native_start(entry, actor_id):
    """从原 MAP 和 TIL 构造起点附近的地面查询，通道位于地图边缘，不涉及本次搜索。"""
    pvf = Archive.open(PVF)
    path = entry['map_path']
    source = pvf.read(path).decode('cp949')
    rect = numbers(source, 'dungeon start area', 4)
    tiles = []
    for tile in re.findall(r"\x60([^\x60]+)\x60", block(source, "tile")):
        raw = pvf.read(path.rsplit("/", 1)[0] + "/" + tile).decode("cp949")
        tiles.append(list(map(int, re.findall(r"-?\d+", raw.split("[pass type]")[1].split("[")[0]))))
    w, h = entry['footprint']

    def passable(x, y):
        """按出生时的地面足迹检查所有覆盖列和行。"""
        left, top = x - w // 2, y - h // 2
        return all(tiles[i // 14][j * 14 + i % 14] not in (1, 2, 4)
                   for i in range(left // 16, (left + w) // 16 + 1)
                   for j in range(top // 12, (top + h) // 12 + 1))

    return DungeonMachine().spawn(rect, [w, h], actor_id * entry['map_index'], passable)


def return_to_selection():
    """地下城先经命令 45 回城，重新打开城镇菜单才能选择角色。"""
    return [dict(type='key', key='Escape'), dict(type='click', control='system:town'), dict(type='wait_server'),
            dict(type='key', key='Escape'), dict(type='click', control='system:character'), dict(type='wait_server')]


def gate_events():
    """由实际方向键经过赛利亚房间和两段街道，不设置任何客户端坐标。"""
    events = [dict(type='wait_server'), dict(type='key', key='Enter'), dict(type='wait_server')]
    events += town.enter_street()
    for key, ms in [('ArrowDown', 600), ('ArrowRight', 3420), ('ArrowRight', 2860)]:
        events.extend([dict(type='key_state', key=key, down=True), dict(type='tick', milliseconds=ms),
                       dict(type='key_state', key=key, down=False), dict(type='wait_server')])
    return events + [dict(type='tick', milliseconds=1700), dict(type='checkpoint', name='gate')]


class DungeonSession(unittest.TestCase):
    """使用临时端口、MySQL 和正式频道，保持用户已有服务器不变。"""
    setUp = characters.CharacterTests.setUp
    start = characters.CharacterTests.start
    stop = characters.CharacterTests.stop
    tearDown = characters.CharacterTests.tearDown
    peer = characters.CharacterTests.peer
    ui = characters.CharacterTests.ui

    def create(self):
        """经原创建角色协议建立角色，关闭连接后由正式客户端重新选角。"""
        peer = self.peer()
        peer.roster()
        peer.create('洛兰验证')
        peer.close()

    def check_entry_audio(self, state, count):
        """核对从提交到收到确认的事件顺序和次数，过滤角色及背景声音。"""
        tags = ['MAP_SELECT', 'CLICK_BUTTON2', 'MAP_DISAPPEAR']
        actual = [c['Play']['tag'] for c in state['audio']['commands'] if 'Play' in c]
        self.assertEqual([tag for tag in actual if tag in tags], tags[:count])

    def alternate_entry(self, trigger, reselect=False):
        """已选气泡和物理空格都只提交一次，等待期间不重复发包或退出。"""
        self.create()
        space = dict(type='physical_key_state', key='Space', down=True)
        release = dict(space, down=False)
        events = gate_events()
        events.insert(-2, space)
        events += [space, release, dict(type='checkpoint', name='held'),
                   dict(type='window_focus', value=False), space, release,
                   dict(type='window_focus', value=True)]
        if reselect:
            # 仅调整临时库中测试角色的等级，使两张图都能被点选。
            with closing(mysql_database.Session(self.root / 'characters.json')) as db:
                db.execute('UPDATE characters SET level=2')
                db.commit()
            events += [dict(type='click', control='worldmap-dungeon-1'),
                       dict(type='checkpoint', name='other'), trigger,
                       dict(type='checkpoint', name='selected'), dict(type='tick', milliseconds=1000)]
        events += [dict(type='checkpoint', name='ready'), trigger,
                   dict(type='wait_server'), dict(type='checkpoint', name='submitted'),
                   trigger, space, space, release, dict(type='key', key='Escape'),
                   dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                   dict(type='tick', milliseconds=2400), dict(type='checkpoint', name='entry'),
                   *return_to_selection()]
        data, _ = self.ui(events)
        states = data['checkpoints']
        self.assertFalse(states['held']['worldmap']['submitted'])
        self.check_entry_audio(states['held'], 0)
        if reselect:
            self.assertEqual(states['other']['worldmap']['selected'], 1)
            self.assertEqual(states['selected']['worldmap']['selected'], 0)
            self.check_entry_audio(states['selected'], 0)
        self.assertFalse(states['ready']['worldmap']['submitted'])
        self.check_entry_audio(states['ready'], 0)
        self.assertTrue(states['submitted']['worldmap']['submitted'])
        self.check_entry_audio(states['submitted'], 2)
        self.check_entry_audio(states['entry'], 3)
        self.assertEqual(states['entry']['flow']['page'], 'dungeon')
        self.assertEqual(data['flow']['page'], 'select')

    def test_learn_before_first_room(self):
        """林纳斯处学习强制鬼斩后不重登，首房确认应使用刚学到的非零槽技能。"""
        from test_npc import click
        self.create()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=2')
            db.execute('UPDATE character_progress SET skill_points=10, sp_awarded_level=2')
            db.execute('INSERT INTO character_tutorial_modules SELECT character_id,45 FROM characters')
        events = gate_events()
        street = 3 + len(town.enter_street())
        events[street:street] = click(30, 235) + [
            dict(type='click', control=k)
            for k in ('npc:learn', 'learn:page:3', 'learn:skill:28', 'learn:accept')
        ] + [dict(type='wait_server'), dict(type='checkpoint', name='learned'),
             dict(type='click', control='learn:exit')]
        events += [dict(type='click', control='worldmap-start'), dict(type='wait_server'),
                   dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                   dict(type='tick', milliseconds=2400)]
        data, _ = self.ui(events, 'learn-entry')
        info = data['checkpoints']['learned']['game_ui']['data']['skill_info']
        self.assertIn([132, 28, 1], info['skills'])
        self.assertEqual(info['sp'], 0)
        self.assertEqual(data['flow']['page'], 'dungeon')
        self.assertEqual(data['dungeon']['phase'], 'Ready')

    def test_seeded_item_move(self):
        """开发种子角色在同一连接上移动徽章再进图，命令 19 与 40 共享掩码和新库存。"""
        self.stop()
        self.start('--dev-seed-items')
        self.create()
        events = gate_events()
        events[3:3] = [dict(type='key', key='I'), dict(type='click', control='inventory:kind:1'),
                       dict(type='click', control='inventory:avatar-page:1'),
                       dict(type='pointer', x=358, y=285), dict(type='mouse', down=True),
                       dict(type='pointer', x=538, y=375), dict(type='mouse', down=False),
                       dict(type='wait_server'), dict(type='checkpoint', name='moved'),
                       dict(type='key', key='Escape')]
        events += [dict(type='click', control='worldmap-dungeon-0'), dict(type='wait_server'),
                   dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                   dict(type='tick', milliseconds=2400)]
        data, _ = self.ui(events, 'seeded-entry')
        main = data['checkpoints']['moved']['game_ui']['data']['inventory']['spaces']['0']
        self.assertNotIn('169', main)
        self.assertEqual(main['196']['id'], 2050)
        self.assertEqual(data['flow']['page'], 'dungeon')

    def test_bubble(self):
        """直接再次点击已选中的洛兰气泡。"""
        self.alternate_entry(dict(type='click', control='worldmap-dungeon-0'))

    def check_dungeon_title(self, png_path):
        """A4B5CB 的宽 200 居中框跟随右沿，两种长度的标题中心都应距右沿 60 像素。"""
        width, height, pixels = characters.png(png_path)
        self.assertEqual((width, height), SIZE)
        columns = [x for row in pixels[6:20] for x in range(width - 202, width)
                   if row[x*3:x*3+3] == bytes([204,193,167])]
        self.assertTrue(columns)
        self.assertAlmostEqual((min(columns)+max(columns)+1)/2, width - 60, delta=2)

    def test_second_dungeon(self):
        """临时角色达到洛兰深处最低等级，正式选图和频道共同确认该副本的首图。"""
        self.create()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=2')
        events = gate_events() + [dict(type='click', control='worldmap-dungeon-1'),
                                  dict(type='click', control='worldmap-start'), dict(type='wait_server'),
                                  dict(type='tick', milliseconds=1000), dict(type='wait_server'),
                                  dict(type='tick', milliseconds=2400)]
        data, _ = self.ui(events)
        self.assertEqual(data['flow']['page'], 'dungeon')
        self.assertEqual(data['dungeon']['phase'], 'Ready')
        self.assertEqual(data['dungeon']['map_index'], 101)
        self.assertNotIn('current-channel', data['control_names'])
        title = data['ui']['states'][data['control_names'].index('current-dungeon')]
        self.assertEqual(title['text'], '洛兰深处 - 普通')
        self.check_dungeon_title(self.root / 'screen.png')

    def test_reselect(self):
        """切至洛兰深处，再选回洛兰，隔一秒再次点击才提交。"""
        self.alternate_entry(dict(type='click', control='worldmap-dungeon-0'), reselect=True)

    def test_space(self):
        """由窗口共用的物理空格按下沿确认，开场长按不会触发。"""
        self.alternate_entry(dict(type='physical_key_state', key='Space', down=True))

    def test_difficulty_mask(self):
        """通过左右按钮切换洛兰难度，用原图独立合成选中图、难度遮罩和公共标题。"""
        self.create()
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            db.execute('INSERT INTO dungeon_permissions SELECT character_id,1,3 FROM characters')
        events = gate_events()
        levels = [0, 1, 2, 3, 2, 1, 0]
        for step, level in enumerate(levels):
            if step:
                button = 'worldmap-next' if level > levels[step - 1] else 'worldmap-prev'
                events.append(dict(type='click', control=button))
            events.extend([dict(type='pointer_leave'), dict(type='checkpoint', name=str(step),
                           screenshot=str(self.root / f'mask-{step}.png'))])
        data, _ = self.ui(events)
        dungeon = data['checkpoints']['gate']['worldmap']['dungeons'][0]
        x, y = dungeon['worldmap_info'][1]
        image = 'sprite/' + dungeon['image'].lower()
        heading = 'sprite/interface/selectdungeonwarning.img'
        root = characters.ROOT / 'dnf-client'
        reference = characters.Reference()
        for package in json.loads((root / 'town-area-resources.json').read_bytes())['packages']:
            for entry in package['entries']:
                if entry['path'] in (image, heading):
                    with (root / package['output']).open('rb') as stream:
                        stream.seek(entry['offset'])
                        raw = stream.read(entry['bytes'])
                    reference.images[entry['path']] = (raw, parse_img(raw))
        # 避开半透明圆角和下方按钮，保留原先出现数字的右上角及难度标识。
        rect = (x + 5, y + 4, 158, 58)
        for step, level in enumerate(levels):
            self.assertEqual(data['checkpoints'][str(step)]['worldmap']['difficulty'], level)
            reference.canvas = bytearray(WIDTH * HEIGHT * 3)
            reference.sprite(image, 0)
            if level:
                reference.sprite(image, 4 + level, (x, y))
            reference.sprite(heading, 0, (x, y - 12))
            actual = b''.join(png(self.root / f'mask-{step}.png')[2])
            self.assertEqual(characters.region(actual, rect), characters.region(reference.canvas, rect), step)

    def test_countdown(self):
        """最后十秒按秒播放一次，超时退回城镇，未进入建房流程。"""
        self.create()
        events = gate_events()
        for ms, name in [(18600, 'before'), (1, 'first'), (999, 'same'), (1, 'second'), (8998, 'zero'), (1, 'limit'), (1, 'done')]:
            events += [dict(type='tick', milliseconds=ms), dict(type='wait_server'),
                       dict(type='checkpoint', name=name)]
        data, _ = self.ui(events)
        for name, count in [('before', 0), ('first', 1), ('same', 1), ('second', 2), ('zero', 3), ('limit', 3)]:
            state = data['checkpoints'][name]
            self.assertIsNotNone(state['worldmap'])
            played = [c['Play']['tag'] for c in state['audio']['commands'] if 'Play' in c]
            self.assertEqual(played.count('MAP_COUNTDOWN'), count, name)
        self.assertIsNone(data['worldmap'])
        self.assertIsNone(data['dungeon'])
        self.assertEqual(data['flow']['page'], 'town')

    def check_cutscene(self):
        """由源 NPK 解码洛兰插图，鼠标移出后逐像素核对黑场和完整画面。"""
        root = characters.ROOT
        manifest = json.loads((root / 'dnf-client/town-area-resources.json').read_bytes())
        name = 'sprite/map/cutscene/granfloris.img'
        package = next(p for p in manifest['packages'] if any(e['path'] == name for e in p['entries']))
        source = load_sources()['client'] / package['source']
        with source.open('rb') as f:
            entries = read_index(f, source.stat().st_size, filename_key(root / 'raw-exe/DNF.exe'))
            entry = next(e for e in entries if e['path'] == name)
            f.seek(entry['offset'])
            body = f.read(entry['bytes'])
        image = parse_img(body)
        self.assertEqual(image['frames'][0]['color'], 14)
        _, pixels = decode_pixels(body, image, 0)
        lut = [(v << 3) | (v >> 2) for v in range(32)]
        rgb = bytes(lut[(v >> k) & 31] for (v,) in struct.iter_unpack('<H', pixels) for k in (10, 5, 0))
        wide = bytearray(WIDTH * HEIGHT * 3)
        stride = image['frames'][0]['width'] * 3
        for y in range(HEIGHT):
            start = (y*WIDTH + INSET) * 3
            wide[start:start+stride] = rgb[y*stride:(y+1)*stride]
        extend_picture(wide, name, 0)
        for label, expected in [('black', bytes(len(wide))), ('cutscene', wide)]:
            w, h, rows = png(self.root / (label + '.png'))
            self.assertEqual((w, h), SIZE)
            self.assertEqual(hashlib.sha256(b''.join(rows)).digest(), hashlib.sha256(expected).digest(), label)

    def check_score_panel(self):
        """在隐藏评分的同一帧独立叠加原图，核对标签、两行百分比、被击和评级的最终像素。"""
        root = characters.ROOT / 'dnf-client'
        name = 'sprite/common/etc/combo.img'
        manifest = json.loads((root / 'dungeon-monster-hud.json').read_bytes())
        package, entry = next((p, e) for p in manifest['packages'] for e in p['entries'] if e['path'] == name)
        with (root / package['output']).open('rb') as stream:
            stream.seek(entry['offset'])
            raw = stream.read(entry['bytes'])
        image = parse_img(raw)
        reference = characters.Reference()
        reference.images[name] = (raw, image)
        reference.canvas = bytearray(b''.join(png(self.root / 'score-hidden.png')[2]))
        panel = image['frames'][153]
        for frame, x, y in [(153, 570 - panel['trim_x'], 308), (164, 567, 308), (164, 552, 324),
                            (154, 553, 308), (154, 538, 324), (154, 583, 340), (165, 567, 356)]:
            reference.sprite(name, frame, (x + INSET, y), alpha=165)
        rows = png(self.root / 'score-restored.png')[2]
        left, right = (WIDTH - 102) * 3, (WIDTH - 12) * 3
        for y in range(308, 370):
            start = y * WIDTH * 3
            self.assertEqual(rows[y][left:right], reference.canvas[start+left:start+right], y)

    def test_play(self):
        """登录、进入洛兰、实际移动和动作，返回选角释放房间。"""
        self.create()
        events = gate_events()
        folder = characters.ROOT / 'artifacts/dungeon'
        folder.mkdir(exist_ok=True)
        events.extend([dict(type='click', control='worldmap-start'), dict(type='wait_server'),
                       dict(type='pointer_leave'), dict(type='checkpoint', name='loaded')])
        for ms, name in [(999, 'waiting'), (1, 'ack'), (150, 'leaving'), (150, 'black'),
                         (150, 'appear'), (150, 'cutscene'), (1499, 'hold'), (151, 'fade'),
                         (149, 'last'), (1, 'entry')]:
            events.append(dict(type='tick', milliseconds=ms))
            if name in ('waiting', 'ack'):
                events.append(dict(type='wait_server'))
            checkpoint = dict(type='checkpoint', name=name)
            if name in ('black', 'cutscene', 'entry'):
                checkpoint['screenshot'] = str(self.root / (name + '.png'))
            events.append(checkpoint)

        def hold(key, ms, label):
            """通过公共键盘快照保持、释放并留取客户端内部实际状态。"""
            events.append(dict(type='physical_key_state', key=key, down=True))
            advance(ms)
            events.extend([dict(type='checkpoint', name=label),
                           dict(type='physical_key_state', key=key, down=False)])

        def advance(ms):
            """分帧推进起跳和下落，确保前一帧的速度能在下一次物理积分中生效。"""
            events.extend(dict(type='tick', milliseconds=min(32, ms-at)) for at in range(0, ms, 32))

        for label in ('score-hidden', 'score-restored'):
            events.extend([dict(type='key', key='End'),
                           dict(type='checkpoint', name=label, screenshot=str(self.root / (label + '.png')))])
        hold('ArrowUp', 820, 'up')
        advance(96)
        hold('ArrowLeft', 420, 'move')
        events.append(dict(type='checkpoint', name='view', screenshot=str(self.root / 'view.png')))
        events.append(dict(type='tick', milliseconds=120))
        hold('KeyX', 70, 'attack')
        events.append(dict(type='tick', milliseconds=1100))
        hold('ArrowLeft', 32, 'tap')
        advance(48)
        hold('ArrowLeft', 128, 'run')
        advance(144)
        hold('KeyC', 224, 'jump')
        hold('KeyX', 48, 'jump_attack')
        advance(1152)
        hold('KeyZ', 70, 'skill')
        events.extend(return_to_selection())
        data, _ = self.ui(events)
        states = data['checkpoints']
        report = {k: v['dungeon'] for k, v in states.items()}
        (folder / ('room-%s.png' % report['entry']['map_index'])).write_bytes((self.root / 'entry.png').read_bytes())
        (folder / 'lorien.png').write_bytes((self.root / 'view.png').read_bytes())
        snapshot = json.dumps(report, ensure_ascii=False, indent=2)
        (folder / 'session.json').write_text(snapshot, 'utf8')
        (folder / ('session-%s.json' % report['entry']['map_index'])).write_text(snapshot, 'utf8')
        (folder / 'cutscene.png').write_bytes((self.root / 'cutscene.png').read_bytes())
        self.check_cutscene()
        for name in ['loaded', 'waiting']:
            self.assertTrue(states[name]['worldmap']['submitted'])
            self.assertEqual(states[name]['dungeon']['phase'], 'Loading')
            self.check_entry_audio(states[name], 2)
        for name, alpha in [('ack', 0), ('leaving', 127), ('black', 255), ('appear', 127),
                            ('cutscene', 0), ('hold', 0), ('fade', 127), ('last', 254)]:
            self.assertEqual(states[name]['flow']['page'], 'town', name)
            self.assertEqual(states[name]['screen_fade'], alpha, name)
            self.check_entry_audio(states[name], 3)
        entry = states['entry']
        self.assertEqual(entry['screen_fade'], 0)
        self.check_entry_audio(entry, 3)
        self.assertEqual(entry['flow']['page'], 'dungeon')
        self.assertNotIn('score-panel', states['score-hidden']['control_names'])
        self.check_score_panel()
        for point in (entry, states['score-restored']):
            labels = dict(zip(point['control_names'], point['ui']['states']))
            for name, pos in [('panel', [585, 308]), ('style-0', [553, 308]),
                              ('technic-0', [538, 324]), ('hits-0', [583, 340]),
                              ('grade', [567, 356])]:
                item = labels['score-' + name]
                self.assertEqual(item['position'], [pos[0] + INSET, pos[1]])
                self.assertEqual(item['alpha'], 165)
            self.assertNotIn('combo-label', labels)
        self.assertNotIn('current-channel', entry['control_names'])
        title = entry['ui']['states'][entry['control_names'].index('current-dungeon')]
        self.assertEqual(title['text'], '洛兰 - 普通')
        self.check_dungeon_title(self.root / 'entry.png')
        self.assertIn('G_LORIEN', entry['audio']['stage'])
        self.assertIn('M_FOREST_01_NEW', entry['audio']['stage'])
        self.assertIsNone(entry['worldmap'])
        self.assertIsNone(entry['town'])
        self.assertEqual(entry['active_character'], states['gate']['active_character'])
        self.assertEqual(report['entry']['phase'], 'Ready')
        self.assertIn(report['entry']['map_index'], (3, 4))
        actor_id = struct.unpack_from('<H', bytes(entry['flow']['character_session']), 9)[0]
        offset = None
        for key in ('entry', 'move', 'jump', 'jump_attack'):
            point = states[key]
            controls = dict(zip(point['control_names'], point['ui']['states']))
            styles = dict(zip(point['control_names'], point['ui']['parameters']))
            room = report[key]
            x, y, z = room['position']
            cx, cy = camera(room)
            positions = []
            for suffix, value in [('level', f"Lv.{room['level']}"), ('name', '洛兰验证')]:
                label = f'actor-{actor_id}-{suffix}'
                self.assertTrue(controls[label]['visible'])
                self.assertEqual(controls[label]['text'], value)
                self.assertTrue(styles[label]['parameters']['outline'])
                px, py = controls[label]['position']
                positions.append((px - x + cx, py - y + cy + z))
            self.assertLess(positions[0][0], positions[1][0])
            self.assertEqual(positions[0][1], positions[1][1])
            if offset is None:
                offset = positions
            self.assertEqual(positions, offset, key)
        self.assertEqual(report['entry']['position'], native_start(report['entry'], actor_id))
        self.assertLess(report['up']['position'][1], report['entry']['position'][1])
        self.assertEqual(report['attack']['state'], 'NormalAttack')
        self.assertEqual(report['run']['state'], 'Running')
        steps = states['run']['audio']['commands']
        walking = {'Object': [actor_id, 1]}
        running = {'Object': [actor_id, 16]}
        self.assertIn('WALK_SOIL_LOOP', [c['Play']['tag'] for c in steps
                                         if c.get('Play', {}).get('group') == walking])
        self.assertEqual([c['Play']['tag'] for c in steps if c.get('Play', {}).get('group') == running],
                         ['RUN_SOIL_LOOP'])
        self.assertIn({'Stop': running}, states['jump']['audio']['commands'][len(steps):])
        self.assertLess(report['run']['velocity'][0], report['move']['velocity'][0])
        self.assertEqual(report['jump']['state'], 'Jump')
        self.assertEqual(report['jump_attack']['state'], 'JumpAttack')
        self.assertGreater(report['jump_attack']['position'][2], 0)
        self.assertEqual(report['skill']['z_skill'], 46)
        self.assertFalse(report['jump']['z_cooling'])
        self.assertTrue(report['skill']['z_cooling'])
        self.assertLess(report['skill']['mp'], report['jump']['mp'])
        self.assertNotIn('hud:mp:flash:0', states['jump']['control_names'])
        names = states['skill']['control_names']
        flash = states['skill']['ui']['states'][names.index('hud:mp:flash:0')]
        self.assertGreater(flash['alpha'], 0)
        self.assertLess(flash['alpha'], 255)
        self.assertLess(report['move']['position'][0], report['entry']['position'][0])
        self.assertGreater(report['jump']['position'][2], 0)
        self.assertEqual(data['flow']['page'], 'select')
        self.assertIsNone(data['dungeon'])
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT town,area FROM character_area').fetchone(), (1,2))

    def loading_peer(self, inventory=False, channel=None, avatar=False, materials=(), level=None, last_point=False,
                     belt=False, creature=False, creature_food=False):
        """独立发包到达首房，使用与 Rust 分离的原指令计算确认值。"""
        p = self.peer()
        if channel is not None:
            p.change_channel(channel)
        p.roster()
        p.create('加载校验')
        if level is not None:
            with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
                db.execute('UPDATE characters SET level=? WHERE name=?', (level, '加载校验'))
        if avatar:
            with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id) '
                           'SELECT character_id,3,0,39000 FROM characters WHERE name=?', ('加载校验',))
        if creature:
            # 由选角流程为第 19 槽建立宠物实例，后续逐房获得宠物经验。
            with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id) '
                           'SELECT character_id,3,19,63003 FROM characters WHERE name=?', ('加载校验',))
        if creature_food:
            with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                           'SELECT character_id,7,189,24,1 FROM characters WHERE name=?', ('加载校验',))
        if inventory:
            # 末格使用足以使乘十结果跨过有符号边界的正天数，检查截断和高字算术右移。
            # 两件 27000 用已登记的武器卡片，沿用 test_enchant.py 的非零附魔样本。
            with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
                db.executemany(
                    'INSERT INTO character_items(character_id,space,slot,item_id,additional,attribute,durability,enchant) '
                    'SELECT character_id,?,?,?,?,?,?,? FROM characters WHERE name="加载校验"',
                    [(3,9,27000,876,229,17,3639), (0,3,27000,554,66,13,3600), (0,231,2050,3,0,0,1000000),
                     (0,169,2051,1,0,0,0), (1,1,39000,1,0,0,0), (0,232,27000,1,1,1,0)])
        if belt:
            with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
                db.execute('INSERT INTO character_items(character_id,space,slot,item_id,durability) '
                           'SELECT character_id,3,15,16000,2 FROM characters WHERE name=?', ('加载校验',))
        if materials:
            with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
                db.executemany(
                    'INSERT INTO character_items(character_id,space,slot,item_id,additional) '
                    'SELECT character_id,0,?,?,? FROM characters WHERE name="加载校验"', materials)
        p.send(4, b'\0')
        kind, opcode, selection = p.receive()
        self.assertEqual((kind, opcode), (1, 4))
        self.dungeon_actor = struct.unpack_from('<H', selection, 9)[0]
        p.read_player_sync()
        request = struct.pack('<HBB', 1, 0, 0)
        p.send(16, request)
        self.assertEqual(p.receive(), (1, 16, b'\0\x13'))
        p.send(37, struct.pack('<HHBH', 474, 234, 5, 0))
        self.assertEqual([p.receive()[1] for _ in range(4)], [3, 12, 23, 24])
        for x, y, direct, area, dest_x, dest_y in [(474, 326, 2, 0, 785, 158), (1554, 261, 6, 2, 8, 247)]:
            p.send(37, struct.pack('<HHBH', x, y, direct, 100))
            p.send(38, struct.pack('<BBHHB', 1, area, dest_x, dest_y, 5))
            self.assertEqual([p.receive()[1] for _ in range(3)], [38, 23, 24])
        p.send(37, struct.pack('<HHBH', 650, 241, 6, 100))
        p.send(15)
        self.assertEqual([p.receive()[1] for _ in range(2)], [15, 27])
        if last_point:
            with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
                db.execute('UPDATE characters SET used_fatigue=max_fatigue-1 WHERE name=?', ('加载校验',))
        refused = [(1, 1, 0, 8), (1, 0, 1, 0x13)]
        if level is None:
            refused.insert(0, (2, 0, 0, 0x15))  # 仅新建角色等级不足以进入洛兰深处
        for index, difficulty, mode, code in refused:
            p.send(16, struct.pack('<HBB', index, difficulty, mode))
            self.assertEqual(p.receive(), (1, 16, bytes([0, code])))
        p.send(16, request)
        self.assertEqual(p.receive(), (1, 16, b'\1'))
        kind, opcode, body = p.receive()
        self.assertEqual((kind, opcode), (0, 28))
        index, difficulty, maze, bx, by, _, _ = struct.unpack('<H6B', body)
        self.assertEqual((index, difficulty, maze, by), (1, 0, 0, 2))
        self.assertIn(bx, (0, 1))
        kind, opcode, body = p.receive()
        self.assertEqual((kind, opcode), (0, 29))
        x, y, _, flags, state, room, mobs = struct.unpack_from('<BBIBBHB', body)
        self.assertGreater(mobs, 0)
        self.assertEqual(len(body), 13 + 11 * mobs)
        rows = list(struct.iter_unpack('<HBHHBBBB', body[11:11+11*body[10]]))
        self.assertEqual([v[2] for v in rows], list(range(10000, 10000 + mobs)))
        self.assertTrue(all(v[0] == 0 and v[3] in (1, 2) and v[4] > 0 for v in rows))
        self.first_room = (room, rows, (x, y), (bx, by))
        items, hell = body[-2:]
        self.assertIn(x, (0, 1))
        self.assertIn(room, (3, 4))
        self.assertEqual((y, flags, state, items, hell), (0, 0, 1, 0, 0))
        p.send(16, request)
        self.assertEqual(p.receive(), (1, 16, b'\0\x13'))
        currency, skills = loading_data(self.root, '加载校验')
        self.assertIn((1, 46, 1), skills)
        values = DungeonMachine().loading(currency, skills, 0x5566)
        if inventory or materials:
            worn = [(9, 27000, 1, 5, 17)] if inventory else []
            if belt:
                worn.append((15, 16000, 1, 0, 2))
            main = [(3, 27000, 1, 2, 13), (231, 2050, 3, None, 1000000),
                    (169, 2051, 1, None, 0), (232, 27000, 1, 1, 1)] if inventory else []
            main.extend((*row, None, 0) for row in materials)
            items = DungeonMachine().inventory(currency, worn, main, 0x5566)
            values = struct.pack('<I', items) + values[4:]
        return p, values

    def test_equipment_summon(self):
        """14897 的站立召唤和 20125 的定时属性经正式角色、背包确认与场景绘制，各扣一次。"""
        self.create()
        with closing(mysql_database.Session(self.root/'characters.json')) as db, db:
            db.execute('UPDATE characters SET level=45')
            db.executemany(
                'INSERT INTO character_items(character_id,space,slot,item_id,additional,durability) '
                'SELECT character_id,?,?,?,?,? FROM characters WHERE name="洛兰验证"',
                [(3, 12, 14897, 0, 1), (0, 73, 3033, 20, 0),
                 (3, 16, 20125, 0, 0), (0, 74, 3037, 1, 0)])
        events = gate_events()
        # 在城镇跨过项链的一轮计时，站立和计时都不能触发装备，也不能预扣首房的材料。
        events[3:3] = [dict(type='tick', milliseconds=61000), dict(type='wait_server'),
                       dict(type='checkpoint', name='town')]
        events += [
            dict(type='click', control='worldmap-dungeon-0'), dict(type='wait_server'),
            dict(type='tick', milliseconds=1000), dict(type='wait_server'),
            dict(type='tick', milliseconds=2400), dict(type='tick', milliseconds=16),
            dict(type='wait_server'), dict(type='tick', milliseconds=16),
            dict(type='checkpoint', name='circle'), dict(type='tick', milliseconds=5000),
            dict(type='checkpoint', name='summoned'), dict(type='tick', milliseconds=60000),
            dict(type='wait_server'), dict(type='checkpoint', name='expired'),
            dict(type='tick', milliseconds=30000), dict(type='checkpoint', name='restored')]
        data, _ = self.ui(events, 'equipment-summon')
        checks = data['checkpoints']
        town_bag = checks['town']['game_ui']['data']['inventory']['spaces']['0']
        self.assertEqual([town_bag[s]['additional'] for s in ('73', '74')], [20, 1])
        self.assertEqual(checks['circle']['game_ui']['data']['inventory']['spaces']['0']['74']['additional'], 1)
        self.assertFalse(checks['circle']['dungeon']['summons'][0]['waiting'])
        summons = checks['summoned']['dungeon']['summons']
        self.assertEqual([(s['index'], s['level'], s['waiting']) for s in summons], [(1000, 50, True)])
        # 召唤阵的等待标记不能证明怪物已进入战斗，另查双标识、来源、队伍和独立生命。
        actors = checks['summoned']['dungeon']['battle']['monsters']
        summoned = [m for m in actors if m['identity'] == summons[0]['network']]
        self.assertEqual(len(summoned), 1)
        monster = summoned[0]
        self.assertEqual((monster['index'], monster['level'], monster['team']), (1000, 50, 0))
        self.assertEqual(monster['source'], summons[0]['owner'])
        self.assertGreater(monster['hp'], 0)
        self.assertFalse(monster['hostile'])
        self.assertEqual(checks['expired']['dungeon']['summons'], [])
        changes = checks['expired']['dungeon']['equipment_changes']
        self.assertEqual([c[0] for c in changes], [dict(kind=31, percent=False, value=50)])
        self.assertEqual(checks['restored']['dungeon']['equipment_changes'], [])
        bag = checks['expired']['game_ui']['data']['inventory']['spaces']['0']
        self.assertEqual(bag['73']['additional'], 10)
        self.assertNotIn('74', bag)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT slot,additional FROM character_items WHERE space=0 AND slot IN (73,74)').fetchall(), [(73,10)])

    def test_equipment_consumption(self):
        """从同一个背包值发起批量扣料，验证加载限制、重复槽、余量不足、旧快照与整堆移除。"""
        peer, loading = self.loading_peer(materials=[(73,3033,10),(74,3037,5)])
        def consume(rows, check=loading[:4]):
            """487D50 的原因二正文，响应的数量为本次实际扣减量。"""
            peer.send(18,bytes([0,len(rows)])+b''.join(struct.pack('<HHII',2,*r) for r in rows)+check)
            return peer.receive()
        rows = [(73,3033,10),(74,3037,2)]
        denied=(1,18,bytes([0,23,0]))
        self.assertEqual(consume(rows),denied)
        peer.send(40,loading)
        self.assertEqual(peer.receive(),(0,30,b''))
        self.assertEqual(consume([rows[0],rows[0]]),denied)
        self.assertEqual(consume([rows[0],(74,3037,6)]),denied)
        self.assertEqual(consume([rows[0],(74,3033,1)]),denied)
        self.assertEqual(consume(rows),(1,18,bytes([1,0,2])+struct.pack('<HIHI',73,10,74,2)))
        kind,opcode,body=peer.receive()
        self.assertEqual((kind,opcode,body[:3]),(0,14,bytes([0,2,0])))
        self.assertEqual(struct.unpack_from('<HI',body,3),(73,0xffffffff))
        self.assertEqual(struct.unpack_from('<HII',body,24),(74,3037,3))
        # 4EF0DC 的技能报告不应额外回复或再次扣除同一份材料。下一次回应仍应为旧快照拒绝。
        peer.send(0x29,struct.pack('<BHH',0,0xffff,0x7fff))
        self.assertEqual(consume([rows[1]]),denied)
        with closing(mysql_database.Session(self.root/'characters.json')) as db:
            self.assertEqual(db.execute('SELECT slot,additional FROM character_items WHERE space=0 AND slot IN (73,74)').fetchall(),[(74,3)])

    def test_equipment_confirmation(self):
        """原指令校验穿戴、背包 EQU、普通与限期 STK，排除装扮和 231 以外的格。"""
        p,body=self.loading_peer(inventory=True)
        p.send(40,body)
        self.assertEqual(p.receive(),(0,30,b''))

    def test_status_durability(self):
        """只用临时库，校验加载门、部位、扣至零和背包隔离。"""
        peer, body = self.loading_peer(inventory=True, belt=True)

        def wear(slot, success):
            """命令仅携带部位，成功应答回显同一部位。"""
            peer.send(0x33, bytes([slot]))
            expected = bytes([1, slot]) if success else bytes([0, 0x15])
            self.assertEqual(peer.receive(), (1, 0x33, expected))

        wear(9, False)
        peer.send(40, body)
        self.assertEqual(peer.receive(), (0, 30, b''))
        for slot in (3, 10, 11, 19, 255):
            wear(slot, False)
        wear(15, True)
        wear(15, True)
        wear(15, False)
        for _ in range(17):
            wear(9, True)
        wear(9, False)
        with closing(mysql_database.Session(self.root / 'characters.json')) as db:
            self.assertEqual(db.execute('SELECT durability FROM character_items WHERE space=3 AND slot=15')
                             .fetchone(), (0,))
            rows = db.execute('SELECT space, slot, durability FROM character_items '
                              'WHERE item_id=27000 AND (slot=9 OR slot=3)').fetchall()
        self.assertIn((3, 9, 0), rows)
        self.assertIn((0, 3, 13), rows)

    def test_leave_town(self):
        """同区旁观者在拒绝后仍可见角色，建房后收到离开且后续移动不再广播。"""
        a = self.peer()
        a.roster()
        for name in ('首房甲', '街道乙'):
            self.assertEqual(a.create(name)[0], b'\1')
        b = self.peer()
        b.roster()
        for index, peer in enumerate((a, b)):
            town.TownPresence.select(self, peer, index)
            town.TownPresence.cross(self, peer, town.position(474, 326, 2), 0, 785, 158)
            others = [(a, town.area(a.actor, 2, 8, 247))] if index else []
            town.TownPresence.cross(self, peer, town.position(1554, 261, 6), 2, 8, 247, others)
        gate = town.position(650, 241, 6)
        a.send(37, gate)
        self.assertEqual(b.receive(), (0, 22, struct.pack('<H', a.actor) + gate))
        a.send(15)
        self.assertEqual([a.receive()[1] for _ in range(2)], [15, 27])
        a.send(16, struct.pack('<HBB', 2, 0, 0))
        self.assertEqual(a.receive(), (1, 16, b'\0\x15'))
        move = town.position(308, 233, 6)
        b.send(37, move)
        self.assertEqual(a.receive(), (0, 22, struct.pack('<H', b.actor) + move))
        a.send(16, struct.pack('<HBB', 1, 0, 0))
        self.assertEqual([a.receive()[1] for _ in range(3)], [16, 28, 29])
        self.assertEqual(b.receive(), (0, 6, struct.pack('<H', a.actor)))
        a.send(37, move)
        a.send(7)
        self.assertEqual(a.receive(), (1, 7, b'\1\0'))
        b.send(7)
        self.assertEqual(b.receive(), (1, 7, b'\1\0'))
        a.roster()
        town.TownPresence.select(self, a, 0)

    def test_confirmation(self):
        """仅合法加载值第一次成功，重发不再放行。"""
        p, body = self.loading_peer()
        p.send(40, body)
        self.assertEqual(p.receive(), (0, 30, b''))
        p.send(40, body)
        with self.assertRaises((EOFError, ConnectionError)):
            p.receive()

    def test_bad_values(self):
        """仅篡改第二个值不可通过角色加载确认。"""
        p, body = self.loading_peer()
        p.send(40, body[:4] + bytes([body[4] ^ 1]) + body[5:])
        with self.assertRaises((EOFError, ConnectionError)):
            p.receive()

    def test_early(self):
        """选图之前直接发加载完成没有确认通知。"""
        p = self.peer()
        p.roster()
        p.send(40, bytes(8))
        with self.assertRaises((EOFError, ConnectionError)):
            p.receive()


class DungeonResources(unittest.TestCase):
    """对照本机来源归档和游戏实际读取的选择性素材。"""

    def test_packages(self):
        """按源包目录和原偏移核对每一个 IMG，脚本继续由 PVF 提供。"""
        client = load_sources()['client']
        root = characters.ROOT / 'dnf-client'
        key = filename_key(characters.ROOT / 'raw-exe/DNF.exe')
        manifest = json.loads((root / 'dungeon-resources.json').read_bytes())
        archive = Archive.open(PVF)
        for path, digest in manifest['scripts'].items():
            self.assertEqual(hashlib.sha256(archive.read(path)).hexdigest(), digest)
        declarations = {}
        for index, rel in re.findall(rb'(\d+)\s+\x60([^\x60]+)\x60', archive.read('dungeon/dungeon.lst')):
            data = archive.read('dungeon/' + rel.decode('cp949'))
            name, frame = re.search(rb'\[cutscene image\]\s+\x60([^\x60]+)\x60\s+(\d+)', data).groups()
            declarations[int(index)] = ('sprite/' + name.decode('ascii').lower(), int(frame))
        self.assertEqual((len(declarations), len(set(declarations.values()))), (64, 11))
        self.assertNotEqual(declarations[1], declarations[11])
        self.assertNotEqual(declarations[11], declarations[21])
        frames = dict(declarations.values())
        frames['sprite/common/etc/monolayer.img'] = 0
        shared = json.loads((root / 'town-area-resources.json').read_bytes())
        shared_packs = [p for p in shared['packages'] if any(e['path'] in frames for e in p['entries'])]
        self.assertTrue(set(manifest['image_candidates']).isdisjoint(shared['image_candidates']))
        for package in manifest['packages'] + shared_packs:
            source, output = client / package['source'], root / package['output']
            self.assertEqual(sha256(source), package['source_sha256'])
            self.assertEqual(sha256(output), package['sha256'])
            tool = characters.CLIENT.with_name('npk-tool' + characters.CLIENT.suffix)
            rust = json.loads(subprocess.check_output([tool, 'list', output]))
            with source.open('rb') as before, output.open('rb') as after:
                entries = read_index(before, source.stat().st_size, key)
                packed = read_index(after, output.stat().st_size, key)
                self.assertLess(len(packed), len(entries))
                self.assertEqual([row['path'] for row in rust], [row['path'] for row in packed])
                original = {row['path']: row for row in entries}
                for row, wanted in zip(packed, package['entries'], strict=True):
                    entry = original[row['path']]
                    before.seek(entry['offset'])
                    after.seek(row['offset'])
                    body = after.read(row['bytes'])
                    self.assertEqual(body, before.read(entry['bytes']))
                    self.assertEqual(hashlib.sha256(body).hexdigest(), wanted['sha256'])
                    if row['path'] in frames:
                        index = frames.pop(row['path'])
                        _, pixels = decode_pixels(body, parse_img(body), index)
                        self.assertTrue(pixels)
        self.assertFalse(frames)
        audio = json.loads((root / 'dungeon-audio.json').read_bytes())
        for file in [audio['database'], *audio['music']]:
            self.assertEqual(sha256(client / file['path']), file['sha256'])
            self.assertEqual(sha256(root / file['path']), file['sha256'])

        self.assertIn('MAP_SELECT', audio['tags'])
        self.assertIn('MAP_COUNTDOWN', audio['tags'])
        self.assertTrue(audio['packages'])
        for package in audio['packages']:
            output = root / package['path']
            source = client / 'SoundPacks' / output.name.removeprefix('dungeon_')
            self.assertEqual(sha256(source), package['source_sha256'])
            self.assertEqual(sha256(output), package['sha256'])
            rust = json.loads(subprocess.check_output([tool, 'list', output]))
            with source.open('rb') as before, output.open('rb') as after:
                entries = {e['path']: e for e in read_index(before, source.stat().st_size, key)}
                packed = read_index(after, output.stat().st_size, key)
                self.assertEqual([row['path'] for row in rust], [row['path'] for row in packed])
                self.assertCountEqual([row['path'] for row in packed], package['entries'])
                for row in packed:
                    original = entries[row['path']]
                    before.seek(original['offset'])
                    after.seek(row['offset'])
                    self.assertEqual(before.read(original['bytes']), after.read(row['bytes']))
