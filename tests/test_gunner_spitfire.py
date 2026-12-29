"""核对用户提供的 Citris-60 资料、实际 x86 抽样、增量资源、双端和触控回放。"""
import json
import os
from pathlib import Path
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from gunner_spitfire_evidence import REPORT, collect, sha
from gunner_spitfire_resources import collect as dependencies, filename_key, load_sources, read_index


class Spitfire(unittest.TestCase):
    def test_original(self):
        """先执行原版，再对比上次记录的脚本、教师、版本及对应消费者。"""
        evidence = collect()
        self.assertEqual(evidence, json.loads(REPORT.read_bytes()))
        rows = evidence['skills']
        self.assertEqual(len(rows), 65)
        self.assertEqual({r['id'] for r in rows if r['group'] == '转职'},
                         {1, 2, 31, 38, 48, 49, 53, 57, 58, 61, 76, 77, 78, 82, 87, 90})
        self.assertEqual([(r['id'], r['cap'], r['awake']) for r in rows if r['group'] == '觉醒'],
                         [(69, 0, 10), (70, 0, 20)])
        self.assertEqual([r['id'] for r in rows if r['group'] == '偷学'], [11, 40, 42])
        self.assertEqual(evidence['grants']['awakening'], [[69, 1]])
        original = evidence['original']
        self.assertEqual(original['selected'], [1, 2, 4, 6])
        self.assertEqual(original['flashes'], {'1': 0, '2': 1, '30': 3, '31': 4, '38': 4})
        self.assertEqual(original['terrain'], [
            [[-47, 202, 0, 0], 1, '6400'],
            [[-47, 202, 31, 0], 2, '6400'],
            [[-47, 202, 5, 0], 2, ''],
            [[-47, 202, 0, 0], 1, ''],
            [[], 0, ''],
        ])
        for rate, *result in original['rates']:
            self.assertEqual(result, [int(n * rate / 1000) for n in (-1801, -47, 0, 1, 701, 2203)])

    def test_resources(self):
        """逐个读取增量包中 IMG 原始字节，核对 NPK 索引、源文件、音频包和全部脚本的散列。"""
        output = ROOT / 'dnf-client'
        source = load_sources()['client']
        requested, scripts, sounds = dependencies(output)
        manifest = json.loads((output / 'gunner-spitfire-resources.json').read_bytes())
        self.assertEqual(manifest['scripts'], scripts)
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        checked = set()
        for package in manifest['packages']:
            path = output / package['output']
            src = source / package['source']
            self.assertEqual(sha(path.read_bytes()), package['sha256'])
            with src.open('rb') as original, path.open('rb') as subset:
                table = {e['path'].lower(): e for e in read_index(original, src.stat().st_size, key)}
                for entry in read_index(subset, path.stat().st_size, key):
                    name = entry['path'].lower()
                    self.assertNotIn(name, checked)
                    checked.add(name)
                    old = table[name]
                    original.seek(old['offset'])
                    subset.seek(entry['offset'])
                    self.assertEqual(sha(original.read(old['bytes'])), sha(subset.read(entry['bytes'])), name)
        self.assertEqual(requested, checked)
        # 地图专用包不会在训练场自动挂载。这里要检查实际子包，避免名字被全局索引误去重。
        self.assertIn('sprite/common/commoneffect/firelight.img', checked)
        audio = json.loads((output / 'gunner-spitfire-audio.json').read_bytes())
        self.assertEqual(set(audio['roots']), sounds)
        for package in audio['packages']:
            self.assertEqual(sha((output / package['path']).read_bytes()), package['sha256'])

    def test_runtime(self):
        """运行当前工作区的真实 Rust 游戏和 854×480 场景测试，不依赖输入设备。"""
        required = {
            'protocol': ('spitfire_tactical_stationary_secondary', 'spitfire_napalm_stationary_direction'),
            'game': ('gunner_spitfire_cross_steyr', 'gunner_spitfire_terrain',
                     'gunner_ordnance_spitfire_cancel', 'spitfire_napalm_charge_peer',
                     'spitfire_squad_trace_and_death', 'niel_secondary_device_aim_release'),
            'client': ('gunner_spitfire_support_party', 'gunner_spitfire_touch_ammo',
                       'gunner_spitfire_touch_scope', 'gunner_spitfire_touch_squad',
                       'gunner_spitfire_touch_grenades', 'gunner_spitfire_touch_ordnance'),
        }
        env = {**os.environ, 'RUST_MIN_STACK': '16777216'}
        for component, names in required.items():
            executable = os.environ.get('DNF_SPITFIRE_' + component.upper() + '_TEST')
            if executable:
                command = [str(Path(executable).resolve())]
                catalog = subprocess.check_output(command + ['--list'], cwd=ROOT, env=env, text=True)
                for name in names:
                    self.assertIn('::' + name + ': test', catalog)
            else:
                command = ['cargo', 'test', '--offline', '--locked',
                           '-p', 'dnf-' + component, '--lib', '--']
            filters = ['spitfire']
            if component == 'game':
                filters.extend(['gunner_ammo', 'gunner_ordnance', 'gunner_heavy', 'gunner_launcher_steyr'])
            if component == 'protocol':
                filters.append('peer::combat')
            subprocess.run(command + ['--test-threads=1', *filters], cwd=ROOT, env=env, check=True)


if __name__ == '__main__':
    unittest.main()
