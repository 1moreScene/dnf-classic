"""逐条校验角色、装备、装扮三份清单中圣职者武器层的正文与插地帧。"""
import hashlib
import json
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from priest_weapon_resources import PREFIX, candidates, motions, order_sources
from reference_npk import filename_key, read_index, parse_img, resolve, decode_pixels
from reference_pvf import Archive
from version_manifest import load_sources


class MonkWeapons(unittest.TestCase):
    """物件使用有效动作的最终帧，后景空白与整件武器全空分开检查。"""

    def test_mounted_weapons(self):
        """对照完整原包、每个引用图号与所有装备的末帧，反序枚举也应选中相同正文。"""
        client = load_sources()['client']
        installed = ROOT / 'dnf-client'
        chosen, evidence = candidates(client)
        self.assertEqual(evidence, json.loads((ROOT / 'docs/pvf-script/evidence/priest-weapon-images.json').read_bytes()))
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        refs, groups = motions(Archive.open(installed / 'Script.pvf'))
        self.assertEqual(set(chosen), set(refs))
        expected = {}
        owners = {}
        for path in (client / 'ImagePacks2').glob('sprite_character_priest_equipment_weapon*.NPK'):
            with path.open('rb') as f:
                for entry in read_index(f, path.stat().st_size, key):
                    name = entry['path'].lower()
                    if name in chosen:
                        owners.setdefault(name, []).append((path, entry))
                        if chosen[name] == path:
                            f.seek(entry['offset'])
                            expected[name] = hashlib.sha256(f.read(entry['bytes'])).hexdigest()
        for rows in owners.values():
            rows.sort(key=lambda row: row[0] != chosen[row[1]['path'].lower()])
        order_sources(client, owners)
        self.assertEqual({k: rows[-1][0] for k, rows in owners.items()}, chosen)
        actual = {}
        visible = set()
        last = set().union(*groups.values())
        for name in ('job-resources', 'equipment-runtime', 'avatar-equipment-runtime'):
            for package in json.loads((installed / (name + '.json')).read_bytes())['packages']:
                rows = package['entries']
                if not isinstance(rows, dict):
                    rows = {e['path'].lower(): e['sha256'] for e in rows}
                if not any(k.startswith(PREFIX) for k in rows):
                    continue
                path = installed / package['output']
                self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(), package['sha256'])
                with path.open('rb') as f:
                    for entry in read_index(f, path.stat().st_size, key):
                        k = entry['path'].lower()
                        self.assertNotIn(k, actual)
                        f.seek(entry['offset'])
                        raw = f.read(entry['bytes'])
                        actual[k] = hashlib.sha256(raw).hexdigest()
                        self.assertEqual(actual[k], rows[k])
                        image = parse_img(raw)
                        for i in refs[k]:
                            _, frame = resolve(image, i)
                            if (k, i) in last and not frame['empty']:
                                _, pixels = decode_pixels(raw, image, i)
                                # 1555、4444、8888 的 Alpha 均在小端像素最高位，排除有正文但全透明的帧。
                                stride, mask = {14: (2, 0x80), 15: (2, 0xf0), 16: (4, 0xff)}[frame['color']]
                                self.assertTrue(any(b & mask for b in pixels[stride - 1::stride]), (k, i))
                                visible.add((k, i))
        self.assertEqual(actual, expected)
        self.assertEqual([i for i, layers in groups.items() if not layers.intersection(visible)], [])
