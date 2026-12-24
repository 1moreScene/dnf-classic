"""从原档重建地狱队伍 APC 闭包，重放实际 KEY 与原普通 FastKnee 参数。"""
import json
import subprocess
import sys
import unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parents[1]
sys.path[:0]=[str(ROOT/'tools')]
from noirpera_apc_audit import collect
from reference_pvf import Archive
from gunner_melee_evidence import collect as gunner_collect
from gunner_shot_evidence import collect as shot_collect
from noirpera_mage_objects_evidence import collect as mage_objects_collect
from noirpera_firewitch_evidence import collect as firewitch_collect
from noirpera_apc_resources import mounted_images


class NoirperaApcs(unittest.TestCase):
    """原脚本声明、原代码执行、本项目回放三种证据分别验证。"""

    def test_scripts(self):
        """四根 AI 的导入与返回值决定 KEY，递归创建另有独立的原工厂登记域。"""
        report=collect(Archive.open(ROOT/'dnf-client/Script.pvf'))
        self.assertEqual(json.loads(json.dumps(report)),json.loads((ROOT/'docs/pvf-script/evidence/noirpera-apcs.json').read_text()))
        self.assertEqual(len(report['apcs']),14)
        self.assertFalse(report['missing'])
        self.assertIn('equipment/character/particle/redrock.ptl',report['scripts'])
        self.assertFalse(report['appearance_missing'])
        self.assertIn('apopis',report['apcs']['616']['selected_keys'])
        self.assertNotIn('gore',report['apcs']['616']['selected_keys'])
        self.assertTrue(any(row['index']==56113 for row in report['apcs']['616']['creations']))

    def test_original(self):
        """重跑固定 EXE 的参数、160组输入门、80组回旋阶段及144组残影取样边界。"""
        self.assertEqual(json.loads(json.dumps(gunner_collect())),json.loads((ROOT/'docs/pvf-script/evidence/gunner-melee.json').read_text()))
        self.assertEqual(json.loads(json.dumps(shot_collect())),json.loads((ROOT/'docs/pvf-script/evidence/gunner-shot.json').read_text()))

    def test_original_objects(self):
        """末动作实际21h登记和法师派生读取、元素精通由原指令重放，保持独立证据边界。"""
        self.assertEqual(json.loads(json.dumps(firewitch_collect())),json.loads((ROOT/'docs/pvf-script/evidence/noirpera-firewitch.json').read_text()))
        self.assertEqual(json.loads(json.dumps(mage_objects_collect())),json.loads((ROOT/'docs/pvf-script/evidence/noirpera-mage-objects.json').read_text()))

    def test_resources(self):
        """每张已知 IMG 都有正式清单；效果不能只在来源客户端目录里存在。"""
        report=json.loads((ROOT/'docs/pvf-script/evidence/noirpera-apcs.json').read_text())
        extra=json.loads((ROOT/'dnf-client/dungeon-noirpera-apc-resources.json').read_text())
        mounted=mounted_images(ROOT/'dnf-client')|{row['path'] for package in extra['packages'] for row in package['entries']}
        self.assertFalse(set(report['images'])-mounted)
        audio=json.loads((ROOT/'dnf-client/noirpera-apc-audio.json').read_text())
        # 原强拳6F8F10硬编码BUFF_POWERFIST，但同版声明/样本缺失；与既有SLASH_HIT一起保留真实边界。
        self.assertEqual(audio['missing_roots'],['BUFF_POWERFIST','SLASH_HIT'])

    def test_playback(self):
        """KEY 走实际职业仲裁和收状态，结果明确记录已用技能，不把选择按键视作施放成功。"""
        subprocess.run(['cargo','test','--locked','--offline','-p','dnf-game','--lib','noirpera_apc_'],cwd=ROOT,check=True)

    def test_enhanced_consumers(self):
        """Mami原KEY与增强星弹的原生状态、命中、尾迹和双席Canvas走同一正式库。"""
        subprocess.run(['cargo','test','--locked','--offline','-p','dnf-game','-p','dnf-client','--lib','noirpera_enhanced_'],cwd=ROOT,check=True)

    def test_player_contact(self):
        """实际客户端的 ANI 判交和公共受击结算，覆盖两性与两朝向。"""
        subprocess.run(['cargo','test','--locked','--offline','-p','dnf-client','--lib','noirpera_apc_'],cwd=ROOT,check=True)


if __name__=='__main__':
    unittest.main()
