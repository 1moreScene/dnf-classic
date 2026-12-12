"""原城镇本地轴速、远端预测校正与点通行的独立机器码对照。"""
from __future__ import annotations
import itertools
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_virtual_character_exe import OriginalVirtualCharacter
from test_pvf import ROOT

PROBE = Path(os.environ.get('GAME_VIRTUAL_CHARACTER_PROBE', ROOT / 'target/town-review/debug/examples/virtual_character_probe.exe'))


def run(cases):
    """调用实际 Rust 城镇移动记录，不启动用户客户端或真实网络。"""
    result = subprocess.run([str(PROBE)], input=json.dumps(cases).encode(), capture_output=True, timeout=30)
    if result.returncode:
        raise RuntimeError(result.stderr.decode())
    return json.loads(result.stdout)


def character(position=(100, 200), velocity=(0, 0), directions=('Stopped', 'Stopped'), multiplier=1):
    """构造完整可复查的对象状态，不把测试坐标作为游戏出生点。"""
    return dict(axes=[dict(position=p, velocity=v, acceleration=0, acceleration_remaining_ms=-1) for p, v in zip(position, velocity)],
                directions=list(directions), facing='Right', speed_multiplier=multiplier,
                target=[int(p) for p in position], previous_position=[int(p) for p in position])


def map_data(rectangles):
    """提供故意全可走的格子，验证城镇入口只消费虚拟区域，空区域也不回退到格子。"""
    return dict(tiles=[[[0] * 14 for _ in range(10)]], extended_tiles=[], virtual_movable_area=rectangles)


class VirtualCharacterTests(unittest.TestCase):
    """原实际收包链、写包入口、目标处理及公共物理共同生成期待值。"""
    @classmethod
    def setUpClass(cls):
        """装入私有同版本映像，不调用输入驱动、渲染、音频或网络设备。"""
        cls.original = OriginalVirtualCharacter()

    def compare(self, cases, method):
        """逐位比较浮点写回，并对照原保护倍率、整数目标和方向。"""
        for index, (source, actual) in enumerate(zip(cases, run(cases))):
            with self.subTest(index=index, source=source):
                self.assertEqual(actual, getattr(self.original, method)(source))

    def test_town_velocity_uses_original_distinct_bases_and_truncation(self):
        """城镇两轴直向/斜向为 223/186、149/122，与副本角色基础分开。"""
        cases = [dict(kind='velocity', directions=[x, y], multiplier=rate)
                 for x, y, rate in itertools.product(('Left', 'Right', 'Stopped'), ('Up', 'Down', 'Stopped'),
                                                     (0, 0.85, 1, 1.333, -1, 100000000))]
        self.compare(cases, 'velocity')

    def test_receive_direction_speed_and_original_prediction_chain(self):
        """全部字节方向直接经过原解码；非零速度字按有符号 short 百分比读取。"""
        cases = [dict(kind='receive', character=character(multiplier=1.333), position=[150, 250], direction=direction, speed=100)
                 for direction in range(256)]
        for speed in (0, 1, 85, 133, 32767, 32768, 65535):
            for direction in range(1, 10):
                cases.append(dict(kind='receive', character=character(multiplier=0.85), position=[150, 250], direction=direction, speed=speed))
        self.compare(cases, 'receive')

    def test_idle_correction_threshold_and_target_crossing(self):
        """静止小于五十的差值保留本地坐标；目标跨越时逐轴校正并停止。"""
        receives = [dict(kind='receive', character=character(), position=[100 + delta, 200 - delta], direction=5, speed=0)
                    for delta in (-51, -50, -49, 0, 49, 50, 51)]
        self.compare(receives, 'receive')
        cases = []
        for previous, current, target in itertools.product((0, 10, 20), (0, 9.49, 9.5, 10, 10.5, 11, 20), (0, 10, 20)):
            for horizontal in ('Left', 'Right', 'Stopped'):
                actor = character(position=(current, current), directions=(horizontal, 'Down'), multiplier=1.1)
                actor['previous_position'] = [previous, previous]
                actor['target'] = [target, target]
                cases.append(dict(kind='target', character=actor))
        self.compare(cases, 'target')

    def test_town_point_passability_has_no_grid_fallback(self):
        """无地图可通行，存在地图但没有虚拟区域则不可通行；矩形末端不包含。"""
        cases = [dict(kind='pass', map=world, point=[x, y])
                 for world in (None, map_data([]), map_data([[0, 0, 20, 20]]), map_data([[-10, -10, 10, 10], [20, 20, 5, 5]]))
                 for x, y in itertools.product((-11, -10, -1, 0, 19, 20, 24, 25), repeat=2)]
        self.compare(cases, 'passable')

    def test_shared_physics_queries_original_town_point_consumer(self):
        """X、Y 逐轴扫描直接连接原 4B3B20，保留最后可通行整数点及原速度。"""
        rng = random.Random(0x4b3b20)
        cases = []
        for _ in range(96):
            actor = character(position=(rng.uniform(0, 20), rng.uniform(0, 20)), velocity=(rng.randrange(-200, 201), rng.randrange(-200, 201)))
            cases.append(dict(kind='physics', character=actor, elapsed_ms=rng.choice([0, 1, 16, 100, 1000]),
                              map=rng.choice([None, map_data([]), map_data([[0, 0, 20, 20]])])))
        self.compare(cases, 'physics')
