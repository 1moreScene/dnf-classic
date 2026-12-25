"""用本地原版构造器、PVF 和独立 IMG 解码器复核怪物部件。"""
import hashlib
import json
import subprocess
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from monster_equipment import CLIENT, OUTPUT, collect, source, dependencies
from npk_img_probe import filename_key, read_index
from reference_npk import parse_img, decode_pixels
from reference_pvf import Archive


class MonsterEquipment(unittest.TestCase):
    """分开检查分派、打包和左右朝向的实际绘制。"""

    def test_resources(self):
        """重新执行原工厂，核对重封范围、每项正文及所有非空像素帧。"""
        archive = Archive.open(CLIENT / 'Script.pvf')
        groups = collect(archive)
        self.assertEqual(sum(map(len, groups.values())), 127)
        self.assertTrue(any(50072 in ids for ids in groups.values()))
        self.assertEqual(OUTPUT.read_text(encoding='utf8'), source(groups))
        expected, scripts = dependencies(archive, groups)
        report = json.loads((CLIENT / 'dungeon-monster-equipment-resources.json').read_bytes())
        self.assertEqual(report['scripts'], scripts)
        self.assertEqual(set(report['image_candidates']), expected)
        key = filename_key(ROOT / 'raw-exe/DNF.exe')
        found = set()
        for pack in report['packages']:
            file = CLIENT / pack['output']
            self.assertEqual(hashlib.sha256(file.read_bytes()).hexdigest(), pack['sha256'])
            with file.open('rb') as stream:
                for entry in read_index(stream, file.stat().st_size, key):
                    path = entry['path'].lower().replace('\\', '/')
                    self.assertNotIn(path, found)
                    found.add(path)
                    stream.seek(entry['offset'])
                    data = stream.read(entry['bytes'])
                    self.assertEqual({hashlib.sha256(data).hexdigest()},
                                     {c['sha256'] for c in report['image_candidates'][path]})
                    image = parse_img(data)
                    for n, frame in enumerate(image['frames']):
                        if frame['kind'] == 'pixels' and not frame['empty']:
                            self.assertTrue(decode_pixels(data, image, n)[1], (path, n))
        self.assertEqual(found, expected)

    def test_runtime(self):
        """通过客户端离屏画布和正式战斗模板验证组合，包含已有霸体绘制。"""
        command = ['cargo']
        for package in ('dnf-game', 'dnf-pvf', 'dnf-client'):
            command.extend(['--config', f'profile.dev.package.{package}.opt-level=0'])
        subprocess.run(command + ['test', '--offline', '--locked', '-p', 'dnf-game',
                                  '-p', 'dnf-client', '--lib', '--no-fail-fast', '--',
                                  'monster_equipment', 'monster_armor_pixels'], cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
