"""从同版 PVF、EXE 和项目真实运行时回归未转职魔法师技能。"""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'tools'))
import mage_evidence
import mage_resources


class MageTests(unittest.TestCase):
    """证据检查与运行时用例分开，原客户端无需运行。"""

    def test_sources(self):
        """原技能表、关键分派和护盾原指令扫描必须匹配。"""
        data = mage_evidence.build()
        self.assertEqual(data, json.loads(mage_evidence.OUT.read_bytes()))
        self.assertEqual(set(map(int, data['skills'])),
                         {2,3,4,11,12,14,15,16,17,18,20,25,28,29,32,34,37,41,42,43})
        self.assertEqual(len(data['shield']), 75)
        self.assertEqual(set(map(int,data['weapons']['equipment'])),{33023,33324,33622,33925,34236})
        for name, expected in [('physical',{4,12,14}),('magical',{11,15,16,17,18})]:
            self.assertEqual({int(k) for k,v in data['skills'].items()
                              if v['weapon_effect_type']==name},expected)
        self.assertEqual([data['elements'][i] for i in (11,15,16,17,18,28,41,43)], [3,0,1,3,2,1,3,0])

    def test_packages(self):
        """增量资源在正式运行时挂载，读取每个包核对清单中的 SHA-256。"""
        root = ROOT/'dnf-client'
        for manifest in ('mage-resources.json','mage-audio.json'):
            data=json.loads((root/manifest).read_bytes())
            self.assertTrue(data['packages'])
            for package in data['packages']:
                path = root/(package['output'] if 'output' in package else package['path'])
                self.assertEqual(hashlib.sha256(path.read_bytes()).hexdigest(),package['sha256'],str(path))
        report=mage_resources.collect(mage_resources.Archive.open(root/'Script.pvf'))
        self.assertFalse(report['missing'])
        self.assertFalse(report['rejected_animations'])
        images=set(report['images']) | {'sprite/monster/goblin/body9.img'}
        self.assertFalse(images - mage_resources.mounted_images(root,''))
        tags=set(report['sound_tags'])
        for weapon in ('SPEAR','POLE','ROD','STAFF','BROOM'):
            tags.update((f'R_{weapon}',f'R_{weapon}_HIT'))
        for manifest in root.glob('*-audio.json'):
            tags.difference_update(json.loads(manifest.read_bytes()).get('tags',{}))
        self.assertFalse(tags)

    def test_game(self):
        """覆盖正式输入、对象、双方身份和回收。"""
        subprocess.run(['cargo','test','--locked','--offline','-p','dnf-game','--lib','--',
                        '::mage::','::mage_','noirpera_mage','monster_salvo_bomb_sub',
                        'equipment_summon_mage','noirpera_apc_mage_creation_limits','--test-threads=2'],cwd=ROOT,check=True)

    def test_render(self):
        """用游戏实际离屏渲染器比较全量和局部绘制。"""
        subprocess.run(['cargo','test','--locked','--offline','-p','dnf-client','--lib','--',
                        'mage_buff_frames','mage_skill_audio','air_skill_mage_launch'],cwd=ROOT,check=True)


if __name__=='__main__':
    unittest.main()
