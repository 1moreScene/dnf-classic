"""在 Citris-60 原映像、PVF、分包和战斗循环间核对邪龙与祭品。"""
import json
import subprocess
import sys
import unittest
from hashlib import sha256
from pathlib import Path

from reference_passive_action import PassiveActionMachine
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))


class Drake(unittest.TestCase):
    """限定当前映像的原虚函数、对象构造和资源引用。"""

    def test_original(self):
        """执行两个朝向写入，另查原生状态入口和实际分配点。"""
        m = PassiveActionMachine()
        for offset, expected in [(0x14, 0x7E2B60), (0x194, 0x7E40F0), (0x238, 0x7E3A70),
                                 (0x2B0, 0x7E4B80), (0x6C8, 0x7E2B40)]:
            self.assertEqual(m.read(0xE411FC + offset), expected)
        self.assertEqual(m.read(0xE418EC + 0x268), 0x7E4D50)
        self.assertEqual(m.read(0xE418EC + 0x168), 0x7E3040)
        m.write(m.obj, m.slots)
        for slot in (0xC8, 0xC4):
            entry = m.stop + 0x400 + slot * 4
            m.write(m.slots + slot, entry)
            m.stub(entry, 1, 1)
        m.call(0x7E2B40, m.obj)
        self.assertEqual([args for _, obj, args in m.log if obj == m.obj], [[0], [0]])
        for index, site in [(30395, 0x61716F), (30396, 0x6171A9), (30511, 0x616E1D),
                            (30512, 0x616E57), (30548, 0x61816A)]:
            self.assertEqual(PassiveActionMachine().factory(index), site)

    def test_assets(self):
        """按原路径核查归档、重打包图像正文与声音，不把原包缺失的第三条受击音计为已收集。"""
        from reference_npk import filename_key, read_index
        from version_manifest import load_sources
        data = ROOT / 'dnf-client'
        report = json.loads((data / 'dungeon-monster-objects-resources.json').read_bytes())
        pvf = Archive.open(data / 'Script.pvf')
        paths = {p for p in report['scripts'] if '/drake/' in p}
        for name in ('chain', 'chainexp', 'breath', 'slower', 'suicidingexplosion'):
            self.assertIn(f'passiveobject/monster/drake/{name}.obj', paths)
        for path in paths:
            self.assertEqual(sha256(pvf.read(path)).hexdigest(), report['scripts'][path])
        key = filename_key(ROOT / 'raw-exe/DNF.exe')

        def hashes(path, wanted):
            """跳过其他图集，按偏移核对所选 IMG 全文。"""
            result = {}
            with path.open('rb') as file:
                for row in read_index(file, path.stat().st_size, key):
                    name = row['path'].lower().replace(chr(92), '/')
                    if name in wanted:
                        file.seek(row['offset'])
                        result[name] = sha256(file.read(row['bytes'])).hexdigest()
            return result

        images = {k: v[0] for k, v in report['image_candidates'].items() if '/drake/' in k}
        self.assertTrue(images)
        mounted = {}
        for pack in report['packages']:
            mounted.update(hashes(data / pack['output'], images))
        self.assertEqual(set(mounted), set(images))
        for path in {v['source'] for v in images.values()}:
            selected = {k: mounted[k] for k, v in images.items() if v['source'] == path}
            self.assertEqual(hashes(load_sources()['client'] / path, selected), selected)
        audio = json.loads((data / 'underfoot-audio.json').read_bytes())
        for name in ('DEATH_BREATH_LOOP', 'DEATH_DRAGON_DMG_01', 'DEATH_DRAGON_DMG_02'):
            self.assertIn(name, audio['tags'])
        for pack in audio['packages']:
            self.assertEqual(sha256((data / pack['path']).read_bytes()).hexdigest(), pack['sha256'])

    def test_battle(self):
        """原图回放五槽、提前击杀、两端收发和冰龙回归。"""
        subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-game',
                        '--lib', '--', 'drake_', 'scasa_'], cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
