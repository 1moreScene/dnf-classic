"""天帷禁地。独立解析地图、工厂虚表和原版回调，回放实际 MAP 的所有常驻行。"""
from collections import Counter
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

from test_monster_slot_evidence import ROOT, Constructors, dispatch, registry
from test_sky_dragon import scene
from audit_skycastle_expellers import load_inputs, monster_rows
from test_hellparty_resources import entries
from reference_npk import filename_key
from version_manifest import load_sources

COUNTS = {1038: 36, 1039: 20, 1040: 40, 1041: 44, 1042: 28, 1043: 2}
CARGO = ['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0', 'test', '--locked',
         '--offline', '-p', 'dnf-game', '--lib']


class Bloodhell(unittest.TestCase):
    """保留原始脚本槽号，按 MAP 位置逐行验证。"""

    @classmethod
    def setUpClass(cls):
        """从当前 PVF 构造期望值，普通、指定、封印三组地图去重。"""
        example = ROOT / 'target/debug/examples/dungeon_object_audit.exe'
        pvf, catalog = load_inputs(example if example.exists() else None)
        cls.pvf = pvf
        cls.layout = catalog['dungeons']['27']
        cls.rooms = set(cls.layout['rooms'] + cls.layout['specified'] + cls.layout['seals'])
        cls.cases = []
        for room in sorted(cls.rooms):
            record = catalog['maps'][str(room)]
            raw = pvf.read(record['path']).decode('cp949', 'replace')
            for n, (index, _, scaled, level, _, kind) in enumerate(monster_rows(raw)):
                cls.cases.append([27, room, n, index, level + (39 if scaled else 0),
                                  {'[normal]': 0, '[champion]': 1, '[boss]': 3}[kind]])
        monsters = registry(pvf, 'monster')
        cls.motions = {}
        for index in COUNTS:
            raw = pvf.read(monsters[index]).decode('cp949', 'replace')
            block = raw.split('[attack motion]')[1].split('[/attack motion]')[0]
            cls.motions[index] = re.findall(r"`([^`]*)`", block)

    def test_rooms(self):
        """两张领主图和两张固定精英图分开计数。"""
        self.assertFalse(self.layout['errors'])
        self.assertEqual(self.rooms, set(range(6001, 6021)) | {60025})
        self.assertEqual(Counter(r[3] for r in self.cases), COUNTS)
        self.assertEqual({r[4] for r in self.cases}, {39})
        self.assertEqual([r[1:] for r in self.cases if r[5]], [
            [6017, 6, 1043, 39, 3], [6018, 5, 1043, 39, 3],
            [6019, 7, 1042, 39, 1], [6020, 5, 1042, 39, 1]])
        self.assertEqual(self.motions[1038], [''])

    def test_resources(self):
        """用原包逐条复核热加载的尘埃、降级图层和本副本补入的音效正文。"""
        root = ROOT / 'dnf-client'
        source = load_sources()['client']
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        manifest = json.loads((root / 'dungeon-bloodhell-resources.json').read_bytes())
        for name, digest in manifest['scripts'].items():
            self.assertEqual(sha256(self.pvf.read(name)).hexdigest(), digest, name)
        images = {}
        for package in manifest['packages']:
            images.update(entries(root / package['output'], key))
        self.assertEqual(set(images), {'sprite/monster/zealotrebirth/dust.img',
                                       'sprite/common/commoneffect/monsterpowerupdown.img'})
        for name, content in images.items():
            origins = manifest['image_candidates'][name]
            self.assertTrue(any(dict(entries(source / item['source'], key, {name}))[name] == content
                                for item in origins), name)
        audio = json.loads((root / 'bloodhell-audio.json').read_bytes())
        self.assertTrue({'NEN_GUARD', 'POWER_DOWN', 'B_RELIGION_THROW'} <= set(audio['tags']))
        for package in audio['packages']:
            names = set(package['entries'])
            actual = dict(entries(root / package['path'], key))
            self.assertEqual(set(actual), names)
            expected = dict(entries(source / package['source'], key, names))
            for name in names:
                self.assertEqual(sha256(actual[name]).digest(), sha256(expected[name]).digest(), name)

    def test_factory(self):
        """执行 7C22C0 及各自的构造入口，读取最终的更新、换招与 AI 虚函数。"""
        image = Constructors()
        for row in [
                (1038, 'e5054c', '821e40', '8213e0', '821ca0'),
                (1039, 'e4fe5c', '821390', '8224b0', '820f10'),
                (1040, 'e4e29c', '823530', '822c30', '822640'),
                (1041, 'e4e98c', '823630', '822d70', '822640'),
                (1042, 'e4f07c', '823730', '822de0', '822640'),
                (1043, 'e4f76c', '823d70', '823b40', '823a70')]:
            self.assertEqual(dispatch(image, row[0])[2:], list(row[1:]))

    def test_leader(self):
        """原版指令保留等待、严格大于、抽取和重置。隔离全局时钟、随机数、状态请求和父类。"""
        for state, elapsed, roll, control, used, casts, resets in [
                (0, 10000, 0, 1, 0, 0, 0), (0, 10001, 29, 1, 0, 1, 1),
                (0, 10001, 30, 1, 0, 0, 1), (0, 10001, 0, 0, 0, 0, 1),
                (0, 10001, 0, 1, 1, 0, 1), (1, 10001, 0, 1, 0, 0, 0)]:
            m, obj, _, calls, stub = scene()
            m.write(obj, 0xe4f76c)
            request = m.read(0xe4f76c + 0x2a0)
            m.write(obj + 0x1e20, state)
            m.write(obj + 0x30c4, 10000, 30, used)
            m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
            stub(0x823400)
            stub(0xbc3b90, 0, elapsed)
            m.cpu.mem_write(0x92b830, b'\xb8' + roll.to_bytes(4, 'little') + b'\xc3')
            stub(0x4a8e70, 0, control)
            stub(request, 5)
            stub(0x407070, 1)
            stub(0x557bf0)
            stub(0xbc3c70)
            stub(0xbc3bf0, 2)
            m.call(0x823d70, obj)
            self.assertEqual([c[1] for c in calls if c[0] == request], [8] * casts)
            self.assertEqual(m.read(obj + 0x30cc) & 255, used or casts)
            self.assertEqual(calls.count((0xbc3c70,)), resets)

    def test_guard_clock(self):
        """过早尝试会申请待机且重计，恰好达到间隔即可通过。"""
        for elapsed, control, cancel in [(4999, 1, 1), (5000, 1, 0), (4999, 0, 0)]:
            m, obj, _, calls, stub = scene()
            m.write(obj, 0xe4f76c)
            request = m.read(0xe4f76c + 0x2a0)
            m.write(obj + 0x20dc, 5)
            m.write(obj + 0x313c, 5000)
            m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
            stub(0x8229e0, 4)
            stub(0xbc3b90, 0, elapsed)
            stub(0x4a8e70, 0, control)
            stub(request, 5)
            stub(0xbc3c70)
            stub(0xbc3bf0, 2)
            m.call(0x823b40, obj, 8, 0, 0, 0)
            self.assertEqual([c[1] for c in calls if c[0] == request], [0] * cancel)
            self.assertEqual(calls.count((0xbc3c70,)), 1)

    def test_guard_limits(self):
        """执行 6D18E0 的队伍、高度、距离边界，距离调用本身单独隔离。"""
        for team, height, distance, yes in [(1, 225, 150, 1), (2, 0, 0, 0),
                                            (1, 226, 0, 0), (1, 0, 151, 0)]:
            m, obj, _, calls, stub = scene()
            target, table = 0x2020000, 0x2030000
            m.write(obj, 0xd96d64)
            m.write(obj + 0x8b0, 150)
            m.write(target, table)
            m.write(table + 0x1d0, 0x2040000)
            m.write(table + 0xa0, 0x2040010)
            stub(0x2040000, 0, team)
            stub(0x2040010, 0, height)
            stub(m.read(0xd96d64 + 0x1d0), 0, 1)
            stub(m.read(0xd96d64 + 8), 2, distance)
            self.assertEqual(m.call(0x6d18e0, obj, target) & 255, yes)

    def test_pixels(self):
        """回放两张领主图、6003 上门和 6005 双消化液，检查旋转、变色、裁剪与离场。"""
        subprocess.run(CARGO[:-2] + ['dnf-client', '--lib', '--', 'bloodhell_',
                                     'rotating_particles_reuse_', 'clipped_translucent_rows',
                                     'armor_outline_pixels_partial_repaint'],
                       cwd=ROOT, check=True)

    def test_runtime(self):
        """真实地图逐行自然选招，再分别强制向左、向右检查所有非空槽。"""
        subprocess.run(CARGO + ['--', 'bloodhell_', 'noirpera_vapor_player_attack_geometry',
                                'rebirth_zealot'], cwd=ROOT, check=True)
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder / 'cases.json').write_text(json.dumps(self.cases))
            subprocess.run(CARGO + ['monster_action_audit', '--', '--ignored'], cwd=ROOT, check=True,
                           env=dict(os.environ, MONSTER_AUDIT=temp, BLOODHELL_PROBES='1'))
            rows = list(map(json.loads, (folder / 'combat.jsonl').read_text(encoding='utf8').splitlines()))
        self.check_plays(rows)

    def check_plays(self, rows):
        """严查每行实际装入的槽和结束状态，独立统计自然触发。"""
        self.assertEqual([r['case'] for r in rows], self.cases)
        self.assertEqual(sum(len(r['slots']) for r in rows), 256)
        seen = {key: set() for key in COUNTS}
        objects = {(1041, 1): 30014, (1042, 1): 50590, (1043, 3): 30014,
                   (1043, 4): 50590, (1043, 5): 30517}
        for r in rows:
            index = r['case'][3]
            natural = {n for p in [r['natural'], *r['probes']] for n in p['states']}
            seen[index].update(natural)
            if index == 1043:
                self.assertEqual(natural, set(range(6)), r['case'])
            self.assertEqual([s['slot'] for s in r['slots']],
                             [i for i, path in enumerate(self.motions[index]) if path], r['case'])
            for slot in r['slots']:
                self.assertEqual(len(slot['plays']), 2)
                for play in slot['plays']:
                    self.assertTrue(play['exited'], (r['case'], slot['slot']))
                    obj = objects.get((index, slot['slot']))
                    if obj is not None:
                        self.assertIn(obj, [o[0] for o in play['objects']])
        for index, motions in self.motions.items():
            self.assertEqual(seen[index], {i for i, path in enumerate(motions) if path}, index)


if __name__ == '__main__':
    unittest.main()
