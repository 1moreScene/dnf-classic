"""以原 ANI 时间消费者验证动作帧、速度、循环与长帧，不重写期待值公式。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_animation_exe import OriginalAnimation
from test_pvf import ROOT

PROBE = Path(os.environ.get('GAME_ANIMATION_PROBE', ROOT / 'target/town-review/debug/examples/animation_probe.exe'))


def case(delays, times, looping=False, speed=100, loops=None):
    """显式构造帧声明；测试时长和速度不是角色游戏默认值。"""
    frames = [dict(delay_ms=delay, loop_target=None, loop_repetitions=-1, flag=None,
                   attack_boxes=[], damage_boxes=[]) for delay in delays]
    for end, (start, count) in (loops or {}).items():
        frames[end].update(loop_target=start, loop_repetitions=count)
    return dict(clip=dict(frames=frames, looping=looping), times=times, speed=speed)


class CharacterAnimationTests(unittest.TestCase):
    """验证原时间字段，避免只比较视觉上恰好落在同一帧的局部结果。"""
    @classmethod
    def setUpClass(cls):
        """只载入固定哈希映像的隔离副本。"""
        cls.original = OriginalAnimation()

    def compare(self, cases):
        """相同声明和时钟分别送入 Rust 及原 x86，逐字段比较。"""
        proc = subprocess.run([str(PROBE)], input=json.dumps(cases).encode(), capture_output=True, timeout=90)
        self.assertEqual(proc.returncode, 0, proc.stderr.decode())
        observed = json.loads(proc.stdout)
        self.assertEqual(len(observed), len(cases))
        for index, (source, actual) in enumerate(zip(cases, observed)):
            expected = self.original.replay(source)
            with self.subTest(index=index, source=source):
                self.assertEqual(actual, expected)

    def test_frame_edges_and_speed(self):
        """检查延迟边界、百分比速度截断、单帧循环和长时间跳跃。"""
        cases = []
        times = [0, 1, 24, 25, 49, 50, 99, 100, 101, 199, 200, 10000]
        for speed in (0, 1, 75.5, 100, 133, 200):
            for looping in (False, True):
                for delays in ([100], [25, 50, 100], [0, 100, 0, 50]):
                    cases.append(case(delays, times, looping, speed))
        self.compare(cases)

    def test_local_loop_lifecycle(self):
        """局部重复计数、全局循环和长帧共用原累计顺序。"""
        cases = []
        for repetitions in (0, 1, 2, 5):
            for looping in (False, True):
                for speed in (75, 100, 133):
                    cases.append(case([20, 30, 40, 50], list(range(0, 1001, 5)) + [10000],
                                      looping, speed, {2: (1, repetitions)}))
        self.compare(cases)

    def test_zero_delay_self_repeat_has_no_duplicate_entry(self):
        """相同帧请求不重复触发帧进入；有限零延迟重复不使用自造次数上限拒绝。"""
        self.compare([case([0, 100], [0, 99, 100], loops={0: (0, 20)}),
                      case([0, 0], [0, 100]), case([0, 0, 100], [0, 100], loops={1: (0, 20)})])

    def test_randomized_positive_frames(self):
        """固定种子改变帧数、时钟增量与速度，期待值直接来自原函数。"""
        rng = random.Random(0xada970)
        cases = []
        for _ in range(256):
            delays = [rng.randrange(10, 300) for _ in range(rng.randrange(1, 12))]
            time = 0
            times = []
            for _ in range(20):
                time += rng.randrange(0, 3000)
                times.append(time)
            loops = {len(delays) - 1: (0, rng.randrange(5))} if len(delays) > 1 and rng.choice([False, True]) else None
            cases.append(case(delays, times, rng.choice([False, True]), rng.randrange(10, 300), loops))
        self.compare(cases)
