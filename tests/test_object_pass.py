"""把同一组尺寸、通行类型和候选坐标交给原版指令与项目的角色移动逻辑。"""
import json
import subprocess
import unittest

from reference_object_pass import ObjectPassMachine
from test_character_world import case
from test_pvf import ROOT


def run_world(cases):
    """调用公共地图及实际角色物理入口，无需打开窗口。"""
    output = subprocess.check_output(
        ['cargo', 'run', '--quiet', '--locked', '-p', 'dnf-game', '--features', 'probe', '--example', 'world_probe'],
        cwd=ROOT, input=json.dumps(cases).encode())
    return json.loads(output)


class PassiveObjectPassTests(unittest.TestCase):
    """验证物件与图块的组合、类型条件、边界和大步长。"""

    @classmethod
    def setUpClass(cls):
        """原指令使用和其他角色物理测试一致的 Citris-60 映像。"""
        cls.original = ObjectPassMachine()

    def test_types(self):
        """普通角色的浮空高度和实际跳跃高度分开，队伍按两个对象的实际队伍比较。"""
        cases = []
        obstacle = dict(width=80, depth=15, position=[110, 60, 0], team=200)
        for tag in (None, '[pass all]', '[pass only float type]', '[do not pass]',
                    '[pass only red team]', '[pass only blue team]', '[do no pass]'):
            for team in (0, 1, 200):
                for z, height in ((0, 0), (90, 0), (0, 5)):
                    for x in (49, 50, 110, 170, 171):
                        sample = case([x, 60, z], 40, 10, team)
                        sample.update(floating_height=height, obstacles=[dict(obstacle, pass_type=tag)])
                        cases.append(sample)
        tree = dict(obstacle, pass_type='[do not pass]')
        for width, depth in ((0, 10), (40, 0), (0, 0), (40, 10)):
            for h in (0, 1):
                for zone in ([], [[0, 0, 224, 120]]):
                    for tile in (0, 1, 2):
                        for items in ([tree], [dict(tree, width=0)], [dict(tree, depth=0)],
                                      [dict(tree, position=[12, 39, 0]), tree]):
                            sample = case([110, 60, 55], width, depth, areas=zone)
                            sample['map']['tiles'][0][5][6] = tile
                            sample.update(floating_height=h, obstacles=items)
                            cases.append(sample)
        for sample, result in zip(cases, run_world(cases), strict=True):
            self.assertEqual(result['can_move'], self.original.can_move(sample), sample)

    def test_movement(self):
        """同一棵树的四边相接均不可通过，跳跃未改变浮空类型，绕行和单帧跨越分别验证。"""
        cases = []
        for start, axis, velocity in [
            ([849, 287, 0], 0, -240), ([531, 287, 0], 0, 240),
            ([669, 250, 0], 1, 100), ([669, 330, 0], 1, -100),
            ([849, 249, 0], 0, -240), ([849, 287, 90], 0, -240),
            ([849, 276, 0], 0, -350), ([849, 277, 0], 0, -350),
            ([849, 302, 0], 0, -350), ([849, 303, 0], 0, -350),
            ([730, 287, 0], 0, 120), ([730, 287, 0], 1, -120)]:
            sample = case(start, 40, 10, tiles=[[[0] * 14 for _ in range(33)] for _ in range(5)])
            sample.update(motion=[axis, velocity, 1000],
                          obstacles=[dict(width=80, depth=15, position=[669, 289, 0],
                                          team=200, pass_type='[do not pass]')])
            cases.append(sample)
        for sample, actual in zip(cases, run_world(cases), strict=True):
            expected = self.original.step(sample, *sample['motion'])
            self.assertEqual(tuple(actual['position']), expected, sample['object'])
