"""比尔马克帝国试验场原工厂、自然选招、指定动作、生成器和离屏绘制。"""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from test_monster_slot_evidence import Constructors, dispatch

ROOT = Path(__file__).resolve().parents[1]
CATS = [[1500, 5201, 0, 5005, 51, 0], [1500, 5204, 0, 5007, 52, 0],
        [1500, 5204, 3, 50072, 53, 0], [1500, 5205, 0, 5005, 52, 0]]


def replay(package, *args, **env):
    """仅运行指定的库测试，原目录和开发角色库不参与回放。"""
    subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', package, '--lib', '--', *args],
                   cwd=ROOT, check=True, env={**os.environ, **env})


class Vilmark(unittest.TestCase):
    """以未改动的原版派生类和实际绘制结果为两端核对。"""

    def test_classes(self):
        """从原 7C22C0 读取各模板最终的构造类和更新入口。"""
        image = Constructors()
        for index, name, update in [
            (5005, 'CNBloodLugaru', '855680'), (5007, 'CNCiel', '857a30'),
            (50072, 'CNHeart', '859710'), (11, 'CNTauArmy', '83d650'),
            (16, 'CNTauArmy', '83d650'), (17, 'CNTauMetaCow', '844150'),
        ]:
            actual = dispatch(image, index)
            self.assertEqual((actual[0], actual[3]), (name, update), index)

    def test_actions(self):
        """每种猫妖在原房间自行发动飞扑，并逐槽检查双向命中框、位移和结束状态。"""
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp)
            (path / 'cases.json').write_text(json.dumps(CATS))
            replay('dnf-game', 'monster_action_audit', '--ignored', MONSTER_AUDIT=temp)
            rows = [json.loads(line) for line in (path / 'combat.jsonl').read_text().splitlines()]
        self.assertEqual([row['case'] for row in rows], CATS)
        for row in rows:
            self.assertNotIn('error', row)
            self.assertGreater(row['natural']['delta'][2], 0, row['case'])
            self.assertEqual([s['slot'] for s in row['slots']], list(range(5)))
            for slot in row['slots']:
                self.assertEqual(len(slot['plays']), 2)
                for play in slot['plays']:
                    self.assertTrue(play['exited'] and play['attack_boxes'])
                    self.assertGreater(play['delta'][0], 0)
                    self.assertEqual(play['delta'][2] > 0, slot['slot'] != 0)

    def test_rooms(self):
        """运行两席生成器、跨帧交付与真实房间像素、比例检查。"""
        for package in ['dnf-game', 'dnf-client']:
            replay(package, 'vilmark')


if __name__ == '__main__':
    unittest.main()
