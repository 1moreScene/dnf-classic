"""以原始 PVF、NPK 独立核对普通难度的候选范围、通路及客户端实际加载结果。"""
from collections import defaultdict
import hashlib
import json
import posixpath
import re
import subprocess
import unittest

from reference_ani import parse
from reference_npk import decode_pixels, filename_key, parse_img, read_index, sha256
from test_dungeon import Archive, EXT, PROBE, PVF, ROOT, TOOL, block, numbers
from version_manifest import load_sources
from verify_client_resources import DUNGEON_IMAGES


def pairs(text):
    """按声明顺序还原坐标或编号、条件对。"""
    values = list(map(int, text.split()))
    return list(zip(values[::2], values[1::2], strict=True))


def grid(text):
    """根据本版语言表将 A 到 P 转换为四位通路。"""
    value = re.search(r"\[greed\]\s+\x60([A-P\s]+)\x60", text)
    return [] if not value else [ord(c) - 65 for c in value[1] if not c.isspace()]


class OrdinaryMaps(unittest.TestCase):
    """每个登记表都从本地来源读取，避免漏收时与资源工具同时缩小范围。"""

    @classmethod
    def setUpClass(cls):
        """普通入口由实际建房代码枚举。"""
        cls.pvf = Archive.open(PVF)
        cls.catalog = json.loads(subprocess.check_output([PROBE.with_name('dungeon_catalog' + EXT), PVF], timeout=60))

    def sources(self, name, suffix):
        """用独立读取器展开登记表，跳过 map.lst 中的非文件项。"""
        index = self.pvf.read(f'{name}/{name}.lst').decode('cp949')
        return {int(i): self.pvf.read(f'{name}/{p}').decode('cp949', errors='replace')
                for i, p in re.findall(r'(\d+)\s+\x60([^\x60]+)\x60', index) if p.lower().endswith(suffix)}

    def test_declarations(self):
        """按两类指定表和未指定格的 MAP 标签检查每个格子，双向遍历所有可达格。"""
        worlds = self.sources('worldmap', '.wdm')
        dungeons = self.sources('dungeon', '.dgn')
        maps = self.sources('map', '.map')
        self.assertEqual((len(worlds), len(dungeons)), (15, 64))
        candidates = defaultdict(list)
        for i, source in sorted(maps.items()):
            kind = re.search(r'\[type\]\s+\x60\[(normal|boss)\]\x60', source)
            if not kind or '[dungeon]' not in source:
                continue
            for d in map(int, block(source, 'dungeon').split()):
                # 缺少通路声明的任务房间不参加普通抽取。
                for shape in set(grid(source)[::2]):
                    candidates[d, kind[1] == 'boss', shape].append(i)
        rows = {str(w): [list(pair) for pair in pairs(block(s, 'dungeon'))] for w, s in worlds.items()}
        self.assertEqual(self.catalog['worlds'], rows)
        unconditional = {d for entries in rows.values() for d, condition in entries if condition == -1}
        ordinary = {d for d in unconditional if not re.search(
            r'\[(?:required item|dungeon type|powerwar dungeon)\]', dungeons[d])}
        self.assertEqual({d for d in ordinary if '[dimension dungeon]' in dungeons[d]}, {62, 63})
        self.assertEqual(ordinary, set(map(int, self.catalog['dungeons'])))
        mazes, layouts, rooms, starts = set(), set(), set(), set()
        for d in ordinary:
            entry = self.catalog['dungeons'][str(d)]
            image = re.search(r'\[minimap image\]\s+\x60([^\x60]+)\x60', dungeons[d])[1]
            self.assertEqual(entry['minimap_image'], image)
            self.assertIn([d, -1], rows[str(entry['world'])])
            self.assertEqual([entry['level']], numbers(dungeons[d], 'minimum required level', 1))
            declarations = dungeons[d].split('[maze info]')[1:]
            expected = {(n, pos) for n, raw in enumerate(declarations) if '[quest connection]' not in raw
                        for pos in pairs(block(raw, 'boss map'))}
            self.assertCountEqual(expected, [(v['info']['maze_index'], tuple(v['info']['boss_position']))
                                             for v in entry['layouts']])
            for layout in entry['layouts']:
                n = layout['info']['maze_index']
                boss = tuple(layout['info']['boss_position'])
                mazes.add((d, n))
                layouts.add((d, n, boss))
                raw = declarations[n]
                width, height = numbers(raw, 'size', 2)
                shapes = grid(raw)
                specs = {}
                for tag, text in re.findall(r'\[((?:boss )?map specification)\](.*?)\[/\1\]', raw, re.S):
                    x, y, *ids = map(int, text.split())
                    specs[x, y, tag.startswith('boss')] = ids
                cells = {tuple(r['position']): r for r in layout['rooms']}
                queue, seen = [boss], set()
                while queue:
                    x, y = pos = queue.pop()
                    if pos in seen:
                        continue
                    seen.add(pos)
                    self.assertTrue(0 <= x < width and 0 <= y < height)
                    shape = shapes[y * width + x]
                    exits = [(x+dx, y+dy) for bit, dx, dy in ((1, 1, 0), (2, 0, -1), (4, -1, 0), (8, 0, 1))
                             if bit & shape]
                    self.assertCountEqual(exits, map(tuple, cells[pos]['exits']))
                    for target in exits:
                        self.assertIn(list(pos), cells[target]['exits'])
                    queue.extend(exits)
                    wanted = specs.get((x, y, pos == boss)) or candidates[d, pos == boss, shape]
                    self.assertTrue(wanted, (d, n, boss, pos))
                    self.assertEqual(wanted, cells[pos]['maps'], (d, n, boss, pos))
                    rooms.update(wanted)
                self.assertEqual(seen, set(cells))
                positions = pairs(block(raw, 'start map'))
                self.assertEqual(positions, [tuple(p) for p, _ in layout['starts']])
                for pos, ids in layout['starts']:
                    valid = [i for i in cells[tuple(pos)]['maps'] if '[dungeon start area]' in maps[i]
                             and min(numbers(maps[i], 'dungeon start area', 4)[2:]) > 0]
                    self.assertEqual(ids, valid)
                    starts.update(ids)
        self.assertEqual((len(ordinary), len(mazes), len(layouts), len(rooms), len(starts)), (42, 45, 71, 842, 73))
        self.assertEqual(sorted(rooms), self.catalog['maps'])
        self.assertEqual(sorted(starts), self.catalog['starts'])
        self.assertTrue(all('[monster]' in maps[i] and block(maps[i], 'monster').strip() for i in starts))

    def test_monster_loading(self):
        """全部普通 MAP 用实际模板、等级和位置构造游戏对象，不能仅验证路径存在。"""
        result = json.loads(subprocess.check_output(
            [PROBE.with_name('dungeon_catalog' + EXT), PVF, '--battle'], timeout=120))
        self.assertEqual(result['rooms'], len(self.catalog['maps']))
        self.assertEqual(result['errors'], {})
        dungeons = self.sources('dungeon', '.dgn')
        maps = self.sources('map', '.map')
        self.assertEqual(set(map(int, result['spawns'])), set(self.catalog['maps']))
        apc_registry = self.pvf.read('aicharacter/aicharacter.lst').decode('cp949', 'replace')
        apc_paths = dict(re.findall(r'(\d+)\s+\x60([^\x60]+\.aic)\x60', apc_registry, re.I))
        roles = ('normal', 'champion', 'super champion', 'boss')
        pattern = (r'(-?\d+)\s+(-?\d+)\s+(-?\d+)\s+(?:-?\d+\s+){5}'
                   r'\x60\[(fixed|ratio|half)\]\x60\s+\x60\[(normal|champion|super champion|boss)\]\x60')
        apc_pattern = (r'(\d+)\s+(?:-?\d+\s+){3}\x60\[(?:character|monster)\]\x60\s+'
                       r'\x60\[(normal|champion|super champion|boss)\]\x60')
        for key, (dungeon, parties) in result['spawns'].items():
            basis, = numbers(dungeons[dungeon], 'basis level', 1)
            source = maps[int(key)]
            rows = []
            for tag in ('monster', 'monster condition'):
                if f'[/{tag}]' in source:
                    rows.extend(re.findall(pattern, block(source, tag)))
            # APC 使用独立 MAP 行号和 AIC 等级，每个摆放行与队伍人数无关。
            apcs = []
            if '[/ai character]' in source:
                for line, (index, role) in enumerate(re.findall(apc_pattern, block(source, 'ai character'))):
                    aic = self.pvf.read('aicharacter/' + apc_paths[index]).decode('cp949', 'replace')
                    info = re.search(r'(?ms)^\[minimum info\]\s*(.*?)(?=^\[|\Z)', aic)[1]
                    fields = re.findall(r'\x60[^\x60]*\x60|<[^>]+>|\S+', info)
                    apcs.append([line, int(index), int(fields[5]), 5 + roles.index(role)])
            self.assertEqual(len(parties), 4)
            for members, actual in enumerate(parties, 1):
                expected = []
                for line, (index, relative, offset, copies, role) in enumerate(rows):
                    level = int(offset) + (basis if int(relative) else 0)
                    kind = roles.index(role)
                    count = {'fixed': 1, 'half': (members+1)//2, 'ratio': members}[copies]
                    expected.extend([[line, int(index), level, kind]] * count)
                self.assertCountEqual(actual, expected + apcs, (key, members))

    def test_monster_sources(self):
        """按八个整数与复制类型定位 MAP 行，核对普通、条件列表顺序及每个登记的 MOB 来源。"""
        rows = self.catalog['monsters']
        files = {int(n): 'monster/' + name.lower() for n, name in re.findall(
            r'(\d+)\s+\x60([^\x60]+)\x60', self.pvf.read('monster/monster.lst').decode('cp949'))}
        maps = self.sources('map', '.map')
        paths = {}
        counts = [0, 0]
        self.assertEqual(set(map(int, rows['placements'])), set(self.catalog['maps']))
        for i in self.catalog['maps']:
            for k, tag in enumerate(('monster', 'monster condition')):
                section = block(maps[i], tag) if f'[/{tag}]' in maps[i] else ''
                ids = list(map(int, re.findall(
                    r'(-?\d+)\s+(?:-?\d+\s+){7}\x60\[(?:fixed|ratio|half)\]\x60', section)))
                self.assertEqual(rows['placements'][str(i)][k], ids, (i, tag))
                counts[k] += len(ids)
                for number in ids:
                    paths[str(number)] = files[number]
        self.assertEqual(counts, [6692, 96])
        self.assertEqual(rows['sources'], paths)
        for path in paths.values():
            self.assertTrue(self.pvf.read(path), path)

    def test_death_images(self):
        """独立逐项读取死亡掩码，核对普通地图的可见范围和所有已登记 MOB 的尸块图集。"""
        pack = json.loads((PVF.parent / 'dungeon-deaths-resources.json').read_bytes())
        mobs = self.sources('monster', '.mob')
        ordinary = set(map(int, self.catalog['monsters']['sources']))
        self.assertTrue(ordinary.issubset(mobs))
        for ids, expected in [(set(mobs), (430, 127, 83, 16, 29)), (ordinary, (193, 52, 24, 0, 29))]:
            images = set()
            visible = disabled = missing = empty = 0
            for number in ids:
                _, tag, tail = mobs[number].partition('[die effect]')
                if not tag:
                    missing += 1
                    continue
                _, image, mask = map(int, tail.split()[:3])
                if mask & 1:
                    disabled += 1
                elif image <= 0:
                    empty += 1
                else:
                    visible += 1
                    images.add(image)
                    self.assertIn(f'sprite/monster/common/m{image:04d}.img', pack['image_candidates'], number)
            self.assertEqual((visible, disabled, missing, empty, len(images)), expected)

    def test_scenes(self):
        """每张地图经过实际图层和音频加载，每一种首房组合核对职业足迹与场景绘制。"""
        rows = json.loads(subprocess.check_output([PROBE.with_name('dungeon_maps_probe' + EXT)], cwd=ROOT, timeout=240))
        self.assertFalse([r for r in rows if r['error']])
        self.assertEqual({r['map'] for r in rows}, set(self.catalog['maps']))
        actual = [(r['dungeon'], r['maze'], tuple(r['boss']), tuple(r['position']), r['map']) for r in rows]
        expected = [(int(d), v['info']['maze_index'], tuple(v['info']['boss_position']), tuple(cell['position']), i)
                    for d, entry in self.catalog['dungeons'].items() for v in entry['layouts']
                    for cell in v['rooms'] for i in cell['maps']]
        self.assertEqual(len(expected), 2154)
        self.assertCountEqual(actual, expected)
        starts = [(int(d), v['info']['maze_index'], tuple(v['info']['boss_position']), tuple(pos), i)
                    for d, entry in self.catalog['dungeons'].items() for v in entry['layouts']
                    for pos, ids in v['starts'] for i in ids]
        self.assertEqual(len(starts), 157)
        self.assertCountEqual([k for k, r in zip(actual, rows) if r['first']], starts)

    def test_dimension_gate(self):
        """从阿法利亚的同一选图门逐格换房、回溯、离屏绘制，并实际解码每房的音轨。"""
        scenes = PROBE.with_name('dungeon_maps_probe' + EXT)
        self.assertEqual(self.catalog['worlds']['13'], [[62, -1], [63, -1], [64, 5155]])
        catalog = PROBE.with_name('dungeon_catalog' + EXT)
        base = json.loads(subprocess.check_output([catalog, PVF, '--base-pack', '116', '203'], timeout=90))
        self.assertEqual((len(base['dungeons']), len(base['maps']), len(base['monsters']['sources'])), (42, 875, 236))
        self.assertTrue({'62', '63', '64'}.isdisjoint(base['dungeons']))
        rows = json.loads(subprocess.check_output([scenes, '--world', '13', '5155'], cwd=ROOT, timeout=180))
        self.assertFalse([row for row in rows if row['error']])
        expected = {62: range(16100, 16111), 63: range(16200, 16210), 64: range(16300, 16306)}
        self.assertEqual({row['dungeon'] for row in rows}, expected.keys())
        for dungeon, maps in expected.items():
            rooms = sorted((row for row in rows if row['dungeon'] == dungeon), key=lambda row: row['position'])
            self.assertEqual([row['map'] for row in rooms], list(maps))
            self.assertEqual([row['map'] for row in rooms if row['first']], [maps[0]])
            self.assertEqual(rooms[-1]['position'], rooms[-1]['boss'])
        numbers = sorted(row['map'] for row in rows)
        audio = json.loads(subprocess.check_output([scenes, '--audio'], input=json.dumps(numbers).encode()))
        self.assertEqual(sorted(map(int, audio)), numbers)
        for map_id, tag in [(16110, 'M_GBLKINGDOM_BOSS'), (16209, 'M_SKYCASTLE_BOSS'), (16305, 'M_SQUADWAR_BOSS')]:
            self.assertIn(tag, audio[str(map_id)])

    def test_gran_floris(self):
        """仅开放 116 和 203，检查隐藏图全部普通房间及召唤师的两个救援位置。"""
        rows = json.loads(subprocess.check_output(
            [PROBE.with_name('dungeon_maps_probe' + EXT), '116', '203'], cwd=ROOT, timeout=150))
        self.assertFalse([r for r in rows if r['error']])
        self.assertEqual({r['dungeon'] for r in rows}, {9, 1000})
        self.assertEqual({r['dungeon'] for r in rows if r['first']}, {9, 1000})
        rescue = [r for r in rows if r['map'] == 2828]
        self.assertCountEqual([(r['boss'], r['position']) for r in rescue],
                              [([2, 1], [3, 2]), ([3, 2], [2, 1])])
        self.assertTrue(all(r['dungeon'] == 1000 and not r['first'] for r in rescue))
        # 隐藏地图也要从正式候选表追踪怪物、图集和场景声音，不能仅检查选图气泡。
        catalog = PROBE.with_name('dungeon_catalog' + EXT)
        expanded = json.loads(subprocess.check_output([catalog, PVF, '116', '203'], timeout=90))
        self.assertEqual(set(expanded['dungeons']) - set(self.catalog['dungeons']), {'9', '1000'})
        self.assertTrue({r['map'] for r in rows} <= set(expanded['maps']))
        sources = json.loads((PVF.parent / 'dungeon-monsters-resources.json').read_bytes())['scripts']
        sources.update(json.loads((PVF.parent / 'dungeon-entry-resources.json').read_bytes())['scripts'])
        self.assertFalse(set(expanded['monsters']['sources'].values()) - sources.keys())
        audio = json.loads((PVF.parent / 'dungeon-maps-audio.json').read_bytes())
        self.assertIn('M_DARK_SUNDERLAND', audio['tags'])

    def test_quest_resources(self):
        """以全部 WDM 条件独立复核离线收集范围，并让正式混音器读取普通房和特殊首房。"""
        catalog = PROBE.with_name('dungeon_catalog' + EXT)
        conditions = {q for rows in self.catalog['worlds'].values() for _, q in rows if q >= 0}
        expected = json.loads(subprocess.check_output([catalog, PVF, *map(str, sorted(conditions))]))
        expanded = json.loads(subprocess.check_output([catalog, PVF, '--all-quests']))
        self.assertEqual(expanded, expected)
        entries = json.loads(subprocess.check_output([catalog, PVF, '--entries']))
        maps = set(entries['maps']) | set(expanded['maps'])
        scenes = PROBE.with_name('dungeon_maps_probe' + EXT)
        audio = json.loads(subprocess.check_output([scenes, '--audio'], input=json.dumps(sorted(maps)).encode()))
        self.assertEqual(set(map(int, audio)), maps)
        self.assertEqual(audio['6401'], ['M_HAMELN'])
        self.assertEqual(audio['6402'], ['M_HAMELN'])
        for index in (6418, 6420, 6424, 6416, 6422, 6423):
            self.assertEqual(audio[str(index)], ['M_HAMELN_BOSS'])
        report = json.loads((PVF.parent / 'dungeon-entry-resources.json').read_bytes())
        self.assertFalse(set(expanded['monsters']['sources'].values()) - report['scripts'].keys())
        self.assertIn('monster/thief/mouseheadsueanimation/stay.ani', report['scripts'])
        # MOB 的动作依赖在入口增量之前打包，客户端按两份清单的并集装载。
        objects = json.loads((PVF.parent / 'dungeon-monster-objects-resources.json').read_bytes())
        self.assertIn('sprite/monster/mouseheadsue/mouseheadsue.img',
                      report['image_candidates'] | objects['image_candidates'])
        rows = json.loads(subprocess.check_output([scenes, *map(str, sorted(conditions))], timeout=240))
        self.assertFalse([row for row in rows if row['error']])
        opened = set(expanded['dungeons']) - self.catalog['dungeons'].keys()
        self.assertEqual({row['dungeon'] for row in rows}, set(map(int, opened)))
        hameln = {r['map'] for r in rows if r['dungeon'] == 51}
        self.assertTrue({6401, 6402, 6417, 6418, 6420, 6424, 6416, 6422, 6423} <= hameln)

    def test_projectile_layers(self):
        """独立读取所有已挂载 MOB 的投掷编号，按原 OBJ 的主体和附层逐帧核对客户端绘制。"""
        groups = [*DUNGEON_IMAGES, 'dungeon-entry']
        reports = [json.loads((PVF.parent / f'{group}-resources.json').read_bytes()) for group in groups]
        mobs = {path for report in reports for path in report.get('scripts', {})
                if isinstance(path, str) and path.endswith('.mob')}
        ids = {int(n) for mob in mobs for block in re.findall(
            rb'\[throw attack\](.*?)\[/throw attack\]', self.pvf.read(mob), re.S)
            for n in re.findall(rb'\x60\[passive object index\]\x60\s+(\d+)', block)}
        self.assertTrue({30530, 30531, 30534} <= ids)
        owners = {int(n): 'passiveobject/' + name for n, name in re.findall(
            r'(\d+)\s+\x60([^\x60]+)\x60', self.pvf.read('passiveobject/passiveobject.lst').decode('cp949'))}
        rendered = json.loads(subprocess.check_output(
            [PROBE.with_name('dungeon_maps_probe' + EXT), '--projectiles'],
            input=json.dumps([groups, sorted(ids)]).encode(), timeout=120))
        self.assertEqual(set(map(int, rendered)), ids)
        for index in sorted(ids):
            owner = owners[index].lower().replace('\\', '/')
            raw = self.pvf.read(owner).decode('cp949', 'replace')
            paths = re.findall(r'\[basic motion\]\s+\x60([^\x60]+)\x60', raw)
            for block in re.findall(r'\[add object effect\](.*?)\[/add object effect\]', raw, re.S):
                paths.extend(re.findall(r'\x60([^\x60]+)\x60', block))
            # 5F0670、5EC690 的 CNFlyBombSub 直接使用前三份 etc motion 作为创建附层。
            if index in (30022, 50590):
                extra = re.search(r'\[etc motion\](.*?)\[/etc motion\]', raw, re.S)
                paths.extend(re.findall(r'`([^`]+)`', extra[1])[:3])
            expected = []
            for name in paths:
                path = posixpath.normpath(posixpath.join(posixpath.dirname(owner), name.lower().replace('\\', '/')))
                expected.append([path, len(parse(self.pvf.read(path))['frames'])])
            self.assertCountEqual(rendered[str(index)], expected, owner)

    def test_quest_monsters(self):
        """加载所有普通及任务候选的实战模板，单列原 PVF 自身缺失的动作，禁止放宽漏图检查。"""
        result = json.loads(subprocess.check_output(
            [PROBE.with_name('dungeon_catalog' + EXT), PVF, '--battle', '--all-quests'], timeout=600))
        self.assertEqual(result['rooms'], len(result['spawns']))
        self.assertIn([3, 50092, 53, 0], result['spawns']['6402'][1][0])
        for index, mob in [(6418, 1078), (6420, 1078), (6424, 1078),
                           (6416, 1077), (6422, 1077), (6423, 1077)]:
            for rows in result['spawns'][str(index)][1]:
                self.assertEqual([m for _, m, _, role in rows if role == 3], [mob])
        self.assertEqual(result['errors'], {})

    def animation_frames(self, animations):
        """按原版 ANI 引用的 IMG 路径和实际帧号去重，供重封包解码校验。"""
        needed = defaultdict(set)
        for path in animations:
            ani = parse(self.pvf.read(path))
            for frame in ani['frames']:
                index, number = frame['image_path_index'], frame['image_frame']
                if index >= 0 and number >= 0:
                    name = ani['image_paths'][index]['text'].lower().replace('\\', '/')
                    if name:
                        needed[name if name.startswith('sprite/') else 'sprite/' + name].add(number)
        return needed

    def test_monster_actions(self):
        """独立展开 ACT 附层和帧声音，再按 ANI 实际引用的帧号从已挂载包解码。"""
        root = PVF.parent
        report = json.loads((root / 'dungeon-monster-actions-resources.json').read_bytes())
        audio = json.loads((root / 'monster-action-audio.json').read_bytes())
        animations, sounds = set(), set()
        for owner in report['scripts']:
            if not owner.endswith('.act'):
                continue
            raw = self.pvf.read(owner)
            for tag, body in re.findall(rb'(?ms)^\[([^]]+)\](.*?)(?=^\[|\Z)', raw):
                names = re.findall(rb'`([^`]+)`', body)
                if tag in (b'SOUND', b'SOUND PROBABILITY'):
                    sounds.update(name.decode('ascii') for name in names)
                if tag in (b'SUB ANI', b'SUB ANI WITH XY'):
                    for name in names:
                        path = posixpath.join(posixpath.dirname(owner), name.decode('cp949'))
                        path = posixpath.normpath(path.replace('\\', '/')).lower()
                        if path in self.pvf.by_path:
                            animations.add(path)
        self.assertEqual(animations, {p for p in report['scripts'] if p.endswith('.ani')})
        self.assertEqual(sounds, set(audio['roots']) | set(audio.get('missing_roots', [])))
        needed = self.animation_frames(animations)
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        common = ('mastery', 'illusion', 'hundredsword')
        for group in common:
            shared = json.loads((root / f'{group}-resources.json').read_bytes())['image_candidates']
            self.assertTrue(needed.keys() & shared.keys())
            self.assertTrue(report['image_candidates'].keys().isdisjoint(shared))
        for group in (*common, 'dungeon-monster-actions', 'dungeon-monsters', 'dungeon-summons', 'dungeon',
                      'dungeon-maps', 'town', 'town-area', 'town-object', 'town-player', 'game-ui', 'ui', 'job'):
            manifest = json.loads((root / f'{group}-resources.json').read_bytes())
            if needed.keys().isdisjoint(manifest['image_candidates']):
                continue
            for pack in manifest['packages']:
                file = root / pack['output']
                with file.open('rb') as stream:
                    for row in read_index(stream, file.stat().st_size, key):
                        path = row['path'].lower().replace('\\', '/')
                        if path in needed:
                            stream.seek(row['offset'])
                            data = stream.read(row['bytes'])
                            img = parse_img(data)
                            for number in needed.pop(path):
                                decode_pixels(data, img, number)
        self.assertFalse(needed)

    def test_packages(self):
        """所有增量脚本摘要、合包 IMG 和音效同时经过独立读取与 Rust 目录检查。"""
        root, source = PVF.parent, load_sources()['client']
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        tool = TOOL.with_name('npk-tool' + EXT)
        manifest = json.loads((root / 'dungeon-maps-resources.json').read_bytes())
        monsters = json.loads((root / 'dungeon-monsters-resources.json').read_bytes())
        for motion in ('damage1', 'damage2', 'sit', 'down'):
            self.assertIn(f'monster/goblin/animation_goblin2/{motion}.ani', monsters['scripts'])
        summons = json.loads((root / 'dungeon-summons-resources.json').read_bytes())
        self.assertIn('monster/soldier/sandorexpeller.mob', summons['scripts'])
        self.assertIn('sprite/monster/soldier/sandorexpellerchest.img', summons['image_candidates'])
        self.assertTrue(summons['image_candidates'].keys().isdisjoint(monsters['image_candidates']))
        actions = json.loads((root / 'dungeon-monster-actions-resources.json').read_bytes())
        self.assertEqual({p for p in actions['scripts'] if p.endswith('.act')},
                         {p for p in monsters['scripts'] | summons['scripts'] if p.endswith('.act')})
        self.assertIn('monster/newmonsters/aganzo/gang/animation/weapon/stay_wp.ani', actions['scripts'])
        self.assertIn('sprite/monster/arad/gang_wp.img', actions['image_candidates'])
        self.assertIn('sprite/monster/arad/grimman_weapon.img', actions['image_candidates'])
        for shared in (monsters, summons):
            self.assertTrue(actions['image_candidates'].keys().isdisjoint(shared['image_candidates']))
        hud = json.loads((root / 'dungeon-monster-hud.json').read_bytes())
        self.assertEqual(set(hud['image_candidates']), {'sprite/common/etc/category.img',
                         'sprite/common/etc/combo.img', 'sprite/monster/monsterface.img'})
        for row in hud['files']:
            self.assertEqual(sha256(root / row['path']), row['sha256'])
            self.assertEqual(sha256(source / row['path']), row['sha256'])
        deaths = json.loads((root / 'dungeon-deaths-resources.json').read_bytes())
        self.assertIn('monster/common/particle/monsterdiepiece.ptl', deaths['scripts'])
        for name in ('m0001', 'm0009', 'monsterdieblood', 'monsterdiesmoke', 'monsterdieflash'):
            self.assertIn(f'sprite/monster/common/{name}.img', deaths['image_candidates'])
        audio = json.loads((root / 'dungeon-maps-audio.json').read_bytes())
        self.assertEqual(audio['missing_children'], ['HORROR_AMB_10'])
        hits = json.loads((root / 'monster-hit-audio.json').read_bytes())
        self.assertEqual(hits['database'], audio['database'])
        self.assertIn('STAFF_HIT', hits['roots'])
        self.assertIn('sounds/effect/staff_hit.wav', [p for pack in hits['packages'] for p in pack['entries']])
        frame_audio = json.loads((root / 'monster-action-audio.json').read_bytes())
        self.assertEqual(frame_audio['database'], audio['database'])
        self.assertIn('RESERCHER_SKILL', frame_audio['roots'])
        self.assertIn('sounds/mon/actx/researcher_skill.wav',
                      [p for pack in frame_audio['packages'] for p in pack['entries']])
        finale = json.loads((root / 'dungeon-finale-resources.json').read_bytes())
        sounds = json.loads((root / 'dungeon-finale-audio.json').read_bytes())
        self.assertIn('common/commoneffect/animation/laststrikeforkillboss.ani', finale['scripts'])
        self.assertEqual(set(finale['image_candidates']), {'sprite/interface/newresult/reward.img',
                                                           'sprite/monster/draconian/ef_attackheart1.img'})
        self.assertIn('R_STAGE_FINALE', sounds['roots'])
        for path, digest in (manifest['scripts'] | monsters['scripts'] | summons['scripts'] |
                             deaths['scripts'] | finale['scripts'] | actions['scripts']).items():
            self.assertEqual(hashlib.sha256(self.pvf.read(path)).hexdigest(), digest, path)
        entry = json.loads((root / 'dungeon-entry-resources.json').read_bytes())
        entry_audio = json.loads((root / 'dungeon-entry-audio.json').read_bytes())
        self.assertEqual(entry_audio['database'], audio['database'])
        self.assertTrue({'M_HAMELN', 'MOTH_ATK_LOOP', 'MOUSE_TOWER', 'MOUSE_RUSH_LOOP'} <= set(entry_audio['tags']))
        frames = self.animation_frames(p for p in entry['scripts'] if p.endswith('.ani'))
        needed = {path: frames[path] for path in entry['image_candidates'] if path in frames}
        for file in [audio['database'], *audio['music'], *entry_audio['music']]:
            self.assertEqual(sha256(root / file['path']), file['sha256'])
            self.assertEqual(sha256(source / file['path']), file['sha256'])
        reports = (hud, manifest, monsters, summons, actions, deaths, audio, hits, frame_audio, finale, sounds, entry, entry_audio)
        for package in (pack for report in reports for pack in report['packages']):
            groups = defaultdict(dict)
            if 'output' in package:
                path = root / package['output']
                for row in package['entries']:
                    original = source / 'ImagePacks2' / row['source'] if 'source' in row else source / package['source']
                    groups[original][row['path']] = row['sha256']
            else:
                path = root / package['path']
                name = re.sub(r'^(dungeon_maps|dungeon-entry|monster_hit|monster-action|finale)_', '', path.name)
                original = source / package.get('source', 'SoundPacks/' + name)
                self.assertEqual(sha256(original), package['source_sha256'])
                groups[original] = dict.fromkeys(package['entries'])
            self.assertEqual(sha256(path), package['sha256'])
            rust = json.loads(subprocess.check_output([tool, 'list', path]))
            with path.open('rb') as after:
                packed = read_index(after, path.stat().st_size, key)
                self.assertEqual([r['path'] for r in packed], [r['path'] for r in rust])
                todo = {r['path']: r for r in packed}
                self.assertEqual(len(todo), len(packed))
                for original, group in groups.items():
                    with original.open('rb') as before:
                        rows = {r['path']: r for r in read_index(before, original.stat().st_size, key)}
                        for name, digest in group.items():
                            row, src = todo.pop(name), rows[name]
                            after.seek(row['offset'])
                            before.seek(src['offset'])
                            data = after.read(row['bytes'])
                            self.assertEqual(data, before.read(src['bytes']), name)
                            # 增量包除原始字节外，还需验证 ANI 引用的帧号以及所有链接帧。
                            if package in entry['packages'] and (numbers := needed.pop(name.lower(), None)):
                                img = parse_img(data)
                                for number in numbers:
                                    decode_pixels(data, img, number)
                            if digest:
                                self.assertEqual(hashlib.sha256(data).hexdigest(), digest)
                self.assertFalse(todo)
        self.assertFalse(needed)
