"""炼狱的原版地图行、EXE 施法分支、实际打包正文与战斗回放。"""
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

from test_monster_slot_evidence import Archive, Constructors, ROOT, dispatch, registry
from test_dungeon import EXT, PVF
from test_sky_dragon import scene
from audit_skycastle_expellers import load_inputs, monster_rows
from monster_act_objects import DUNGEON_IMAGES, script_dependencies
from reference_npk import filename_key, read_index
from version_manifest import load_sources

COUNTS = {200: 26, 201: 14, 202: 2, 210: 29, 211: 38, 252: 61,
          260: 2, 261: 2, 263: 2, 602: 46, 50012: 1, 50095: 2}
CARGO = ['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
         'test', '--offline', '--locked']


class Purgatory(unittest.TestCase):
    """从原版 MAP、MOB 和 AIC 构造预期，项目端读取实际安装的宽屏版。"""

    @classmethod
    def setUpClass(cls):
        """按原放置顺序保留难度零、单人的等级、初始攻击开关和空槽位置。"""
        tool = ROOT / ('target/debug/examples/dungeon_object_audit' + EXT)
        cls.pvf, census = load_inputs(tool if tool.exists() else None)
        layout = census['dungeons']['23']
        cls.rooms = set(layout['rooms'] + layout['specified'] + layout['seals'])
        cls.cases, cls.slots = [], {}
        raw = cls.pvf.read(registry(cls.pvf, 'dungeon')[23])
        basis = int(re.search(rb'\[basis level\]\s*(\d+)', raw)[1])
        cls.maps = {i: cls.pvf.read(census['maps'][str(i)]['path']).decode('cp949', 'replace')
                    for i in sorted(cls.rooms)}
        for room, script in cls.maps.items():
            for n, (index, _, scaled, level, _, kind) in enumerate(monster_rows(script)):
                cls.cases.append([23, room, n, index, level + basis * scaled,
                                  {'[normal]': 0, '[champion]': 1, '[boss]': 3}[kind]])
        cls.mobs, cls.objects = (registry(cls.pvf, k) for k in ('monster', 'passiveobject'))
        for index in COUNTS:
            raw = ' '.join(cls.pvf.read(cls.mobs[index]).decode('cp949', 'replace').split())
            kinds = raw.split('[attack kind]')[1].split('[/attack kind]')[0].split()
            paths = re.findall(r'`([^`]*)`', raw.split('[attack motion]')[1].split('[/attack motion]')[0])
            cls.slots[index] = {i: bool(int(kinds[i*12+3])) for i, path in enumerate(paths) if path}

    def test_rooms(self):
        """精英、领主、任务房、独立 APC 行和八个封印组分别核对。"""
        self.assertEqual(self.rooms, set(range(3401, 3426)) | {60010})
        self.assertEqual(Counter(c[3] for c in self.cases), COUNTS)
        self.assertEqual([c[1:] for c in self.cases if c[-1]], [
            [3415, 2, 200, 32, 1], [3423, 4, 202, 34, 3], [3424, 3, 202, 34, 3]])
        self.assertIn([23, 3425, 8, 50012, 35, 0], self.cases)
        self.assertRegex(self.maps[3418], r'\[ai character\]\s+1400\s+1429\s+237\s+0\s+`\[monster\]`')
        for path in ('quest/epic/3-5.qst', 'quest/epic/3-4(1).qst'):
            self.assertRegex(self.pvf.read(path), rb'\[appear map\]\s+23\s+-1\s+3425\s+100')
        block = self.maps[60010].split('`[hellparty]`')[1].split('`[/hellparty]`')[0]
        groups = list(map(int, block.split()))
        self.assertEqual(groups[::3], [141, 4, 57, 146, 147, 148, 143, 145])
        self.assertEqual(groups[1::3], [20]*8)
        self.assertEqual(groups[2::3], [1]*8)
        table = self.pvf.read('etc/hellparty.etc').decode('cp949', 'replace')
        teams = {int(i): list(map(int, body.split()[1:])) for i, body in
                 re.findall(r'\[group index\]\s*(\d+)\s*\[group\](.*?)\[/group\]', table, re.S)}
        self.assertEqual([len(teams[i])//2 for i in groups[::3]], [3, 3, 2, 5, 4, 5, 7, 7])
        self.assertEqual({pair for i in groups[::3] for pair in zip(teams[i][::2], teams[i][1::2])},
                         {(20609, 1), (617, 1), (25618, 1)})

    def test_classes(self):
        """执行 7C22C0，核对实际构造的虚表、更新、切换状态和派生 AI。"""
        exe = Constructors()
        for index, vtable, tick, switch, mode in [
                (252, 0xe1f6ec, 0x82faa0, 0x8308b0, 0x82cd70),
                (260, 0xe2131c, 0x8336a0, 0x834aa0, 0x832f90),
                (261, 0xe2284c, 0x8336a0, 0x8343b0, 0x8356f0),
                (263, 0xe2213c, 0x8336a0, 0x8343b0, 0x8356d0),
                (602, 0xe33954, 0x828080, 0x82bc50, 0x824f40),
                (50012, 0xe24b9c, 0x8336a0, 0x835830, 0x7b9d50)]:
            self.assertEqual([int(x, 16) for x in dispatch(exe, index)[2:]],
                             [vtable, tick, switch, mode], index)

    def test_start_cast(self):
        """保留 8343B0 和 832BC0，按两层原虚表验证读条参数、音效请求和挂层次序。"""
        for vt, entry, argument, length, requests in [
                (0xe2284c, 0x8343b0, 0, 800, 1), (0xe2284c, 0x8343b0, 2, 800, 1),
                (0xe24b9c, 0x835830, 3, 3500, 2)]:
            m, obj, _, calls, stub = scene()
            m.write(obj, vt)
            m.write(obj+0x28e4, argument)
            stub(0x402180)
            stub(0x50ef20, 4)
            for off, count in [(0x118, 4), (0x4b0, 6), (0x3b0, 1), (0xfc, 1), (0x57c, 2), (0x104, 10)]:
                stub(m.read(vt+off), count)
            stub(0xad9bc0, 1)
            stub(0xad8630, 0, length)
            stub(0x833e80, 1)
            m.call(entry, obj, 10, 0, 0, 0)
            self.assertEqual(calls.count((0x4a5f60, 0xe79644, 0xffffffff, 0, 0)), requests)
            self.assertEqual([c[1] for c in calls if c[0] == 0x7a6ff0], [2, 2, 2, 4, 5, 6, 4, 5, 6])
            self.assertIn((0x4bacf0, length, 1), calls)
            self.assertEqual([c[1] for c in calls if c[0] == 0x4bbd80], [(-100) & 0xffffffff, 100, 200])

    def test_dark_cast(self):
        """执行 835830 换态与 505B80 原消息分派。只隔离父类、控制权、装卸和队列边界。"""
        for state, control in [(0, 1), (0, 0), (3, 1), (1, 1)]:
            m, obj, _, calls, stub = scene()
            vt = 0xe24b9c
            m.write(obj, vt)
            m.write(obj+0x28e4, 3)
            stub(0x402180, 0, 10)
            stub(0xb48bc0, 3)
            stub(0xb48b70, 4)
            stub(0x4a8e70, 0, control)
            stub(m.read(vt+0x2cc), 13)
            stub(m.read(vt+0x3b0), 1)
            stub(m.read(vt+0x108), 1)
            stub(0x833e80, 1)
            stub(m.read(vt+0x580))
            stub(0x8343b0, 4)
            m.call(0x835830, obj, state, 0, 0, 0)
            self.assertEqual([c for c in calls if c[0] in (0xb48bc0, 0xb48b70)],
                             [(0xb48bc0, 8, 0, 0), (0xb48b70, 9, 0, 0, 4000)] if state == 0 else [])
            self.assertEqual([c for c in calls if c[0] == 0x4fa8f0],
                             [(0x4fa8f0, 20014, 10, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0)]
                             if state == 0 and control else [])
            self.assertEqual([c[1] for c in calls if c[0] == 0x7a6ff0], [4, 5, 6])
            self.assertEqual(calls[-3:], [(0x833e80, 0), (0x7a6b10,), (0x8343b0, state, 0, 0, 0)])
        m.write(obj+0x2b58, 0)
        stub(0x4be230, 1)
        stub(m.read(vt+0x618), 1)
        for command, mode in [(8, 16), (9, 13)]:
            calls.clear()
            m.write(obj+0x4000, command)
            m.call(0x505b80, obj, obj+0x4000)
            self.assertEqual(calls[0], (0x832df0, mode))

    def test_remote_rain(self):
        """运行 649280。模拟时钟只返回 ECX 指向的值，验证观察席取的是雨区自己的 +50。"""
        m, obj, _, calls, stub = scene()
        vt = 0xd61244
        m.write(obj, vt)
        m.write(obj+0x528, obj+0x4000)
        m.write(obj+0x4000, 0xe24b9c)
        m.write(obj+0x880, 3000, 125, (-125) & 0xffffffff)
        stub(0x4aae90)
        stub(0x4a8e70, 0, 0)
        stub(m.read(0xe24b9c+0x2c), 1, 1)
        stub(m.read(vt+0x170), 1)
        m.cpu.mem_write(0xbc3b90, bytes.fromhex('8b 01 c3'))
        for now, last in [(0, 0), (124, 0), (125, 125), (1500, 250), (2999, 375), (3000, 500)]:
            m.write(obj+0x50, now)
            calls.clear()
            m.call(0x649280, obj)
            self.assertEqual(m.read(obj+0x888), last)
            self.assertIn((0x4a5ca0, 0x211), calls)
            self.assertEqual((0x4aba40, 0) in calls, now == 3000)

    def test_resources(self):
        """追到 ANI 图集表和实际挂载的清单，并直接比对补入图集与原 NPK 字节。"""
        installed = Archive.open(PVF)
        roots = [self.mobs[n] for n in (*COUNTS, 250, 1006, 61727, 61459)]
        roots.extend(self.objects[n] for n in (30003, 30004, 30005, 30014, 30022, 30042, 1028,
                                              1029, 48001, 48012, 48024, 20014, 20015, 30518, 20001,
                                              20018, 30064, 30504, 30505))
        roots.append('common/etc/animation/endofcasting.ani')
        for path in roots:
            self.assertEqual(self.pvf.read(path), installed.read(path), path)
        images, _, missing = script_dependencies(self.pvf, roots, self.objects, self.mobs)
        self.assertEqual(missing, {('passiveobject/monster/cosmofiend/sealedgateofhelldungeon2.obj',
                                    'PVF', 'passiveobject/monster/cosmofiend/particle/barreldestroy.ptl')})
        needed = set(images)
        for group in (*DUNGEON_IMAGES, 'wavehop'):
            manifest = json.loads((PVF.parent / f'{group}-resources.json').read_bytes())
            needed.difference_update(manifest['image_candidates'])
        self.assertFalse(needed)
        manifest = json.loads((PVF.parent / 'dungeon-monster-objects-resources.json').read_bytes())
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        names = {'sprite/monster/zombie/'+name+'.img' for name in
                 ('zeyeballglow', 'zeyeexplode', 'zeyeexplodeglow')}
        for package in manifest['packages']:
            for entry in package['entries']:
                if entry['path'] not in names:
                    continue
                names.remove(entry['path'])
                for path in (PVF.parent/package['output'], load_sources()['client']/'ImagePacks2'/entry['source']):
                    with path.open('rb') as stream:
                        row, = [r for r in read_index(stream, path.stat().st_size, key) if r['path'] == entry['path']]
                        stream.seek(row['offset'])
                        self.assertEqual(hashlib.sha256(stream.read(row['bytes'])).hexdigest(), entry['sha256'])
        self.assertFalse(names)
        sounds = json.loads((PVF.parent/'monster-hit-audio.json').read_bytes())
        self.assertTrue({'ZOMBIE_BITE', 'ZOMBIE_EYEEXPLOTION', 'ZOMBIE_EYEPULL', 'ZOMBIE_DMG',
                         'ZOMBIE_DIE', 'ZOMBIE_FIND', 'ZOMBIE_ATK', 'TAU_EQUAKE'} <= set(sounds['tags']))

    def test_battle(self):
        """指定槽左右回放与自然发动分列，避免将状态十的施法当成普通攻击。"""
        binary = os.environ.get('DNF_GAME_TEST_PROGRAM')
        command = [binary] if binary else CARGO + ['-p', 'dnf-game', '--lib', '--']
        subprocess.run(command+['purgatory_', 'breakable_vehicle_zealot',
                                'temple_starfish_', 'temple_spirit_', 'temple_assists',
                                'temple_natural_summons', 'noirpera_fallen_', 'temple_aura',
                                'monster_salvo_starfish', 'monster_salvo_conditionals'], cwd=ROOT, check=True)
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder/'cases.json').write_text(json.dumps(self.cases))
            subprocess.run(command+['monster_action_audit', '--ignored'], cwd=ROOT,
                           env=dict(os.environ, MONSTER_AUDIT=temp), check=True)
            rows = list(map(json.loads, (folder/'combat.jsonl').read_text(encoding='utf-8').splitlines()))
        self.check_playback(rows)

    def check_playback(self, rows):
        """每处摆放都应主动攻击。吐毒、投眼、飞刀和滚动生成物按原槽检查数量及发射高度。"""
        self.assertEqual([r['case'] for r in rows], self.cases)
        self.assertEqual(sum(len(s['plays']) for row in rows for s in row['slots']), 888)
        objects = {(201, 2): [30003], (202, 2): [30003], (202, 3): [30003]*3,
                   (211, 2): [30004], (263, 1): [30014], (263, 2): [30014],
                   (50012, 1): [30042], (50012, 2): [30042], (50095, 5): [48012]}
        for row in rows:
            index = row['case'][3]
            chosen = set(row['natural']['states'])
            for probe in row['probes']:
                chosen.update(probe['states'])
            self.assertTrue(chosen, row['case'])
            self.assertLessEqual(chosen, self.slots[index].keys(), row['case'])
            if index == 602:
                self.assertEqual(chosen, {0}, row['case'])
            self.assertEqual({s['slot']: s['enabled'] for s in row['slots']}, self.slots[index], row['case'])
            for slot in row['slots']:
                self.assertEqual(len(slot['plays']), 2)
                key = index, slot['slot']
                for play in slot['plays']:
                    self.assertTrue(play['exited'], (row['case'], slot['slot']))
                    if key in objects:
                        self.assertEqual([obj[0] for obj in play['objects']], objects[key], row['case'])
                        if index in (263, 50012):
                            self.assertEqual(play['objects'][0][1][2], {1: 50, 2: 20}[slot['slot']])

    def test_server(self):
        """在内存库切换活动，并检查普通与深渊两种选图。"""
        subprocess.run(CARGO+['-p', 'dnf-server', '--bin', 'dnf-server', 'purgatory_rooms'],
                       cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
