"""Python 驱动 Rust 公共物理，并逐位比较隔离 CPU 中执行的同版本原 EXE 指令。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import random
import struct
import subprocess
import unittest

from reference_physics_exe import OriginalPhysics
from test_pvf import ROOT
from reference_pvf import Archive
from test_chr import source_declarations
from reference_movement_exe import OriginalMovement

PROBE = Path(os.environ.get('GAME_PHYSICS_PROBE', ROOT / 'target/town-review/debug/examples/physics_probe.exe'))


def case(position, velocity, acceleration, remaining, elapsed, allowed=None):
    """构造来自物理接口的原始状态；不在 Python 中重写积分公式。"""
    return dict(axis=dict(position=position, velocity=velocity, acceleration=acceleration,
                          acceleration_remaining_ms=remaining), elapsed_ms=elapsed, allowed=allowed)


def bits(value):
    """把 JSON 十进制恢复为原存储精度，用 f32 位模式比较而非宽松容差。"""
    return struct.pack('<f', value).hex()


class CharacterPhysicsTests(unittest.TestCase):
    """覆盖原逐轴积分、有限加速结束、反向、边界扫描与浮点存储。"""
    @classmethod
    def setUpClass(cls):
        """一次加载固定哈希原代码，所有测试均不启动来源客户端进程。"""
        cls.original = OriginalPhysics()

    def compare(self, cases):
        """相同输入同时交给实际 Rust 与原机器码，核对结果和每个通行查询。"""
        proc = subprocess.run([str(PROBE)], input=json.dumps(cases).encode(), capture_output=True, timeout=90)
        self.assertEqual(proc.returncode, 0, proc.stderr.decode())
        actual = json.loads(proc.stdout)
        self.assertEqual(len(actual), len(cases))
        for index, (source, observed) in enumerate(zip(cases, actual)):
            for axis in range(3):
                expected = self.original.advance(source, axis)
                with self.subTest(index=index, axis=axis, source=source):
                    for field in ('position', 'velocity'):
                        self.assertEqual(bits(observed['axis'][field]), bits(expected['axis'][field]), (field, observed, expected))
                    for field in ('acceleration', 'acceleration_remaining_ms'):
                        self.assertEqual(observed['axis'][field], expected['axis'][field])
                    self.assertEqual(observed['state'], expected['state'])
                    self.assertEqual(observed['visited'], expected['visited'])

    def test_original_boundary_and_acceleration_lifecycle(self):
        """验证加速在帧中、帧末和零时长结束，以及最近整数越界后退与长帧限位。"""
        values = []
        for elapsed in (0, 1, 15, 16, 99, 100, 101, 1000, 5000):
            for remaining in (-1, 0, 1, 16, 100):
                values.append(case(0.25, 85, -1500, remaining, elapsed))
                values.append(case(-0.5, -85, 1500, remaining, elapsed, [-3, 3]))
        for position in (-2.51, -2.5, -2.49, -0.5, 0, 0.49, 0.5, 0.51, 2.49, 2.5, 2.51):
            for velocity in (-100000, -100, 0, 100, 100000):
                values.append(case(position, velocity, 0, -1, 1000, [-3, 3]))
        self.compare(values)

    def test_original_randomized_states(self):
        """以固定种子覆盖三轴相同消费者；期待值直接来自原机器码，不来自测试公式。"""
        rng = random.Random(0x520b50)
        cases = [case(rng.uniform(-1000, 1000), rng.uniform(-2000, 2000),
                      rng.randint(-4000, 4000), rng.choice([-1, 0, rng.randint(1, 1000)]),
                      rng.randint(0, 1000), rng.choice([None, [-1010, 1010]])) for _ in range(512)]
        self.compare(cases)

    def test_invalid_time_or_duration_is_rejected(self):
        """无效外部输入不得反向推进时间或把未定义持续时间送入原积分分支。"""
        for source in (case(0, 100, 0, -1, -1), case(0, 100, 1, -2, 16)):
            proc = subprocess.run([str(PROBE)], input=json.dumps([source]).encode(), capture_output=True, timeout=5)
            self.assertNotEqual(proc.returncode, 0)
            self.assertNotIn(b'panicked', proc.stderr)

    def test_lift_velocity_matches_original(self):
        """浮空力公式的整数截断、重量修正和单精度输出均直接对照原函数。"""
        values = [[power, weight, base] for power in (0, 30, 180, 350, 430, -30)
                  for weight in (1, 100, 67999, 68000, 68001, 100000)
                  for base in (100, 68000, 100000)]
        proc = subprocess.run([str(PROBE)], input=json.dumps([{'lift': v} for v in values]).encode(), capture_output=True, timeout=10)
        self.assertEqual(proc.returncode, 0, proc.stderr.decode())
        for source, actual in zip(values, json.loads(proc.stdout)):
            with self.subTest(source=source):
                self.assertEqual(bits(actual['velocity']), bits(self.original.lift_velocity(*source)))

    def test_six_original_jobs_jump_parameters(self):
        """以六个实际职业的初始跳跃力、重量及 CHR jump speed 调用相同公共消费者。"""
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        cases = []
        for path in ('character/swordman/swordman.chr', 'character/fighter/fighter.chr',
                     'character/gunner/gunner.chr', 'character/gunner/atgunner.chr',
                     'character/mage/mage.chr', 'character/priest/priest.chr'):
            records = source_declarations(archive.read(path).decode('cp949'))
            cases.append([int(records[('initial', '[jump power]')][0]),
                          int(records[('initial', '[weight]')][0]), int(records[('[jump speed]',)][0])])
        process = subprocess.run([str(PROBE)], input=json.dumps([{'lift': values} for values in cases]).encode(),
                                 capture_output=True, timeout=10)
        self.assertEqual(process.returncode, 0, process.stderr.decode())
        for source, actual in zip(cases, json.loads(process.stdout)):
            self.assertEqual(bits(actual['velocity']), bits(self.original.lift_velocity(*source)))

    def test_gravity_modes_map_gate_jump_speed_and_integer_order(self):
        """完整对照原重力消费者，避免把跳跃速度、地图附加重力和固定模式混用。"""
        values = [dict(gravity=dict(base_gravity=base, actor_adjustment=actor, map_adjustment=map_adjustment,
                                   jump_speed=speed, jump_speed_multiplier=multiplier), fixed=fixed)
                  for base in (-1500, 0, 1000, 2147483647) for actor in (-500, 500)
                  for map_adjustment in (None, -100, 200) for speed in (0, 95, 100)
                  for multiplier in (0.85, 1.0) for fixed in (False, True)]
        process = subprocess.run([str(PROBE)], input=json.dumps(values).encode(), capture_output=True, timeout=15)
        self.assertEqual(process.returncode, 0, process.stderr.decode())
        original = OriginalMovement()
        for source, actual in zip(values, json.loads(process.stdout)):
            with self.subTest(source=source):
                self.assertEqual(actual['acceleration'], original.gravity(source['gravity'], source['fixed']))
