"""原 ANI 命中消费者与 Rust 共用机制对照，不从渲染像素或测试公式推断命中。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import random
import struct
import subprocess
import unittest
from reference_collision_exe import OriginalCollision
from test_pvf import ROOT

PROBE = Path(os.environ.get('GAME_COLLISION_PROBE', ROOT / 'target/town-review/debug/examples/collision_probe.exe'))


def box(origin, size):
    """生成明确的三维框输入。"""
    return dict(origin=list(origin), size=list(size))


class CharacterCollisionTests(unittest.TestCase):
    """覆盖零尺寸、相接边界、浮空高度、镜像和首个相交框。"""
    @classmethod
    def setUpClass(cls):
        """载入私有原映像，保护数值存储桩不改变计算流程。"""
        cls.original = OriginalCollision()

    def compare(self, cases):
        """同时执行 Rust 与原完整几何消费者，交集按单精度位比较。"""
        proc = subprocess.run([str(PROBE)], input=json.dumps(cases).encode(), capture_output=True, timeout=90)
        self.assertEqual(proc.returncode, 0, proc.stderr.decode())
        output = json.loads(proc.stdout)
        for index, (source, actual) in enumerate(zip(cases, output)):
            expected = self.original.intersect(source) if source['kind'] == 'boxes' else self.original.animation(source)
            with self.subTest(index=index, source=source):
                if expected is None:
                    self.assertIsNone(actual)
                else:
                    self.assertIsNotNone(actual)
                    for key in ('origin', 'size'):
                        self.assertEqual(struct.pack('<3f', *actual[key]), struct.pack('<3f', *expected[key]), (actual, expected))

    def test_zero_extent_and_touching_edges(self):
        """零尺寸排除与交集零尺寸成立是不同规则，三轴各自覆盖。"""
        cases = []
        for axis in range(3):
            for extent in (-5, 0, 1, 10):
                for coordinate in (-11, -10, -9, 0, 9, 10, 11):
                    origin, size = [0] * 3, [10] * 3
                    origin[axis], size[axis] = coordinate, extent
                    cases.append(dict(kind='boxes', left=box([0] * 3, [10] * 3), right=box(origin, size)))
        self.compare(cases)

    def test_randomized_float_boxes(self):
        """随机小数、负尺寸及不相交框的期待值来自原比较和交集写回。"""
        rng = random.Random(0xad6440)
        cases = [dict(kind='boxes', left=box([rng.uniform(-100, 100) for _ in range(3)], [rng.uniform(-5, 100) for _ in range(3)]),
                      right=box([rng.uniform(-100, 100) for _ in range(3)], [rng.uniform(-5, 100) for _ in range(3)])) for _ in range(512)]
        self.compare(cases)

    def test_original_frame_box_transform_and_order(self):
        """调用整个原 4FA010，验证左右朝向、浮空与每帧多个攻击/受击框的首命中顺序。"""
        rng = random.Random(0x4fa010)
        cases = []
        for _ in range(512):
            boxes = lambda: [[rng.randrange(-50, 50) for _ in range(3)] + [rng.randrange(1, 100) for _ in range(3)] for _ in range(rng.randrange(4))]
            cases.append(dict(kind='animation', attack=boxes(), damage=boxes(),
                attacker_position=[rng.randrange(100) for _ in range(3)], target_position=[rng.randrange(100) for _ in range(3)],
                attacker_facing_right=rng.choice([False, True]), target_facing_right=rng.choice([False, True])))
        self.compare(cases)
