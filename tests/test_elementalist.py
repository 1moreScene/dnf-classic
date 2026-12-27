"""本地 Citris-60 元素师的技能边界、原 CPU 结果、资源闭包及正式客户端回归。"""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
import elementalist_evidence as native
import elementalist_resources as resources


class ElementalistTests(unittest.TestCase):
    """原版查询、运行时和绘制分开执行，挂载验证仍用游戏所读的文件。"""

    def test_native(self):
        """通过 7407DD、74E3FC、72CC68 和公共技能查询比对归档中的原结果。"""
        data = native.build()
        self.assertEqual(data, json.loads(native.OUT.read_bytes()))
        self.assertEqual({int(i) for i, s in data['skills'].items() if s['normal']},
                         {19, 26, 27, 31, 38, 55, 56, 57, 58, 59, 61, 62, 63, 64, 107})
        self.assertEqual({int(i) for i, s in data['skills'].items() if s['awakened']}, {73, 74})
        active = {row['skill'] for row in data['casts']}
        self.assertEqual(active, {26, 27, 31, 55, 56, 57, 58, 59, 74})
        self.assertTrue(active.issubset(data['order']))
        self.assertEqual(len(data['casts']), 36)
        self.assertEqual(len(data['costs']), 90)
        self.assertEqual(len(data['charge_limits']), 45)
        self.assertEqual(len(data['mobile_hits']), 48)
        for state, skill, bonus, base, result in data['mobile_hits']:
            rate = 1000 + (bonus if state in (0, 11) and skill != -1 else 0)
            self.assertEqual(result, base * rate // 1000)

    def test_resources(self):
        """沿 ANI、OBJ、PTL 追踪实际 IMG 与声音标签，独立检查 NPK 输出摘要。"""
        root = ROOT / 'dnf-client'
        for manifest in ('elementalist-resources.json', 'elementalist-audio.json'):
            data = json.loads((root / manifest).read_bytes())
            self.assertTrue(data['packages'])
            for package in data['packages']:
                path = root / (package['output'] if 'output' in package else package['path'])
                self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(), package['sha256'], str(path))
        report = resources.collect(resources.Archive.open(root / 'Script.pvf'))
        self.assertFalse(report['missing'])
        self.assertFalse(report['rejected_animations'])
        images = set(report['images']) | resources.awakening.EXTRA_IMAGES
        self.assertFalse(images - resources.mounted_images(root, ''))
        tags = set(report['sound_tags'])
        for path in root.glob('*-audio.json'):
            tags.difference_update(json.loads(path.read_bytes()).get('tags', {}))
        self.assertFalse(tags)

    def test_game(self):
        """相同角色的职业入口、对象、控制席、接收席及武器表。"""
        subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game', '--lib', '--',
                        '::mage::', '::mage_', 'noirpera_mage', 'elementalist', '--test-threads=2'],
                       cwd=ROOT, check=True)

    def test_client(self):
        """离屏全帧对照、武器层和原声组解码。"""
        subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-client', '--lib', '--',
                        'elementalist', 'mage_buff_frames', 'mage_skill_audio', '--test-threads=1'],
                       cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
