"""用本地 Citris-60 脚本、EXE、资源清单、角色更新和离屏渲染验证狂战士。"""
import json
import os
import re
from pathlib import Path
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from berserker_evidence import OUT, build, sha
from mastery_action_resources import collect


class Berserker(unittest.TestCase):
    """按实际转职列和觉醒列检查，防止将鬼剑士通用技能重复计入。"""

    def test_registry(self):
        """重算 SKL 和指令片段摘要，检查技能集合和觉醒标记。"""
        evidence = build()
        self.assertEqual(json.loads(OUT.read_bytes()), evidence)
        skills = evidence['skills']
        self.assertEqual(set(map(int, skills)), {
            19, 23, 24, 31, 34, 40, 54, 56, 63, 66, 70, 76, 78, 79, 81, 85, 90,
        })
        self.assertEqual({int(k) for k, v in skills.items() if v['awakening']}, {85, 90})
        audit = (ROOT / 'docs/pvf-script/berserker.md').read_text(encoding='utf8').split('## 逐项回归')[1]
        rows = re.findall(r'^\| (\d+) \| ([^|]+?) \|', audit, re.M)
        self.assertCountEqual(rows, [(key, value['name']) for key, value in skills.items()])

    def test_resources(self):
        """重新遍历 PVF 动画，检查独立资源包的文件校验值和所有未被其他包覆盖的引用。"""
        root = ROOT / 'dnf-client'
        for prefix in ('berserker', 'frenzy', 'bloodblast', 'bloodskills', 'giveblood', 'bloodball', 'personalcast', 'bloodcolumn'):
            with self.subTest(prefix=prefix):
                needed, sources = collect(prefix)
                manifest = json.loads((root / f'{prefix}-resources.json').read_bytes())
                self.assertEqual(manifest['scripts'], sources)
                installed = set()
                for package in manifest['packages']:
                    self.assertEqual(sha((root / package['output']).read_bytes()), package['sha256'])
                    installed.update(e['path'].lower() for e in package['entries'])
                self.assertFalse(needed - installed, needed - installed)

    def test_runtime(self):
        """通过快捷键、角色和对象更新、接收端与真实房间绘制执行测试，拒绝空筛选结果。"""
        for crate, cases in (
            ('dnf-game', ('armor', 'cancels', 'column_hold', 'target_kinds', 'passives', 'buffs', 'frenzy', 'frenzy_heal', 'sacrifice', 'blast',
                          'rave', 'rave_battle', 'rave_charge', 'outrage', 'hellbenter', 'hellbenter_timer')),
            ('dnf-client', ('render_hellbenter', 'column_frames', 'column_sound', 'render_blood', 'render_actions', 'render_personal_cast')),
        ):
            env = os.environ.copy()
            if crate == 'dnf-client':
                env.pop('DNF_DISABLE_DRAW_CACHE', None)
                env.pop('DNF_HELL_TIMINGS', None)
                env['DNF_VERIFY_DRAW_CACHE'] = '1'
            output = subprocess.run(
                ['cargo', 'test', '--offline', '--locked', '-p', crate, '--lib', 'berserker_'],
                cwd=ROOT, env=env, stdout=subprocess.PIPE, text=True, encoding='utf8')
            self.assertEqual(output.returncode, 0, output.stdout)
            output = output.stdout
            for case in cases:
                self.assertIn(f'berserker_{case} ... ok', output)


if __name__ == '__main__':
    unittest.main()
