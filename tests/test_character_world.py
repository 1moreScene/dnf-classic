"""以原机器码独立检查公共地图边界、格子扫描、虚拟区域与扩展图块。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_world_exe import OriginalWorld
from test_pvf import ROOT

PROBE = Path(os.environ.get('GAME_WORLD_PROBE', ROOT / 'target/town-review/debug/examples/world_probe.exe'))


def case(position, width=10, depth=8, team=0, bounded=True, tiles=None, extended=None, areas=None):
    """提供明确地图和对象输入，夹具数值不作为游戏默认配置。"""
    return dict(map=dict(tiles=tiles if tiles is not None else [[[0] * 14 for _ in range(10)]],
                         extended_tiles=extended or [], virtual_movable_area=areas or []),
                object=dict(position=position, width=width, depth=depth, team=team, bounded_by_map=bounded))


class CharacterWorldTests(unittest.TestCase):
    """所有原通行期待值来自同版本隔离 CPU；覆盖结果不等于完整角色验收。"""
    @classmethod
    def setUpClass(cls):
        """一次加载固定哈希原映像，供每组合法地图容器复用。"""
        cls.original = OriginalWorld()

    def compare(self, cases):
        """把相同地图交给 Rust 与原地图消费者，逐项比较。"""
        proc = subprocess.run([str(PROBE)], input=json.dumps(cases).encode(), capture_output=True, timeout=90)
        self.assertEqual(proc.returncode, 0, proc.stderr.decode())
        observed = json.loads(proc.stdout)
        self.assertEqual(len(observed), len(cases))
        for index, (source, actual) in enumerate(zip(cases, observed)):
            expected = self.original.can_place(source)
            with self.subTest(index=index, object=source['object']):
                self.assertEqual(actual['can_place'], expected)

    def test_center_bounds_and_inclusive_last_cell(self):
        """检查中心与足迹边界的区别、格子相接处、零尺寸和负坐标截断。"""
        cases = []
        for x in (-20, -1, 0, 1, 15, 16, 17, 223, 224, 225):
            for y in (-13, -1, 0, 11, 12, 119, 120):
                for bounded in (False, True):
                    cases.append(case([x, y, 0], bounded=bounded))
        for width, depth in ((0, 0), (0, 8), (10, 0), (1, 1), (31, 23)):
            for x in (0, 15, 16, 17, 31):
                item = case([x, 12, 0], width, depth)
                item['map']['tiles'][0][1][1] = 2
                cases.append(item)
        self.compare(cases)

    def test_virtual_area_uses_center_and_half_open_edges(self):
        """虚拟区域覆盖全部图块类型；尺寸不缩小区域，右边和下边排除。"""
        cases = []
        for width in (0, 1, 200):
            for x in (9, 10, 29, 30, 49, 50, 59, 60):
                for y in (19, 20, 39, 40):
                    cases.append(case([x, y, 0], width, 8, tiles=[[[2] * 14 for _ in range(10)]],
                                      areas=[[10, 20, 20, 20], [50, 20, 10, 20]]))
        self.compare(cases)

    def test_pass_types_height_teams_and_extended_tiles(self):
        """高度、队伍与默认类型均由原消费者判定，扩展图块逐排按普通列数索引。"""
        cases = []
        for kind in range(-1, 7):
            for team in (-1, 0, 1, 2):
                for z in (-1, 0, 1, 25):
                    cases.append(case([24, 24, z], team=team, tiles=[[[kind] * 14 for _ in range(10)]]))
        tiles = [[[0] * 14 for _ in range(5)] for _ in range(2)]
        extended = [[[kind] * 14 for _ in range(10)] for kind in (0, 2, 3, 4, 2)]
        for x in (0, 223, 224, 447, 448):
            for y in (59, 60, 179, 180, 299, 300):
                for team in (0, 1):
                    cases.append(case([x, y, 5], team=team, tiles=tiles, extended=extended))
        self.compare(cases)

    def test_randomized_grid_and_footprints(self):
        """固定种子横跨多个普通和扩展图块，不使用 Rust 公式生成期待值。"""
        rng = random.Random(0x4905e0)
        tiles = [[[rng.randrange(7) for _ in range(14)] for _ in range(10)] for _ in range(3)]
        extended = [[[rng.randrange(7) for _ in range(14)] for _ in range(10)] for _ in range(6)]
        cases = [case([rng.randrange(-30, 700), rng.randrange(-30, 400), rng.randrange(3)],
                      rng.randrange(40), rng.randrange(30), rng.randrange(3), rng.choice([False, True]),
                      tiles, extended) for _ in range(512)]
        self.compare(cases)
