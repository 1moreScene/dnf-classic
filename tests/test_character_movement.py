"""原移动参数、输入方向、斜向修正对照，不使用通用游戏手感常数。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import random
import struct
import subprocess
import unittest
from reference_movement_exe import OriginalMovement
from test_pvf import ROOT

PROBE = Path(os.environ.get('GAME_MOVEMENT_PROBE', ROOT / 'target/town-review/debug/examples/movement_probe.exe'))


def run(cases):
    """批量调用实际公共方向与参数消费者。"""
    result = subprocess.run([str(PROBE)], input=json.dumps(cases).encode(), capture_output=True, timeout=30)
    if result.returncode:
        raise RuntimeError(result.stderr.decode())
    return json.loads(result.stdout)


class CharacterMovementTests(unittest.TestCase):
    """执行原指令获取期待值，包括停止、相反键、按键释放及非整数倍率。"""
    @classmethod
    def setUpClass(cls):
        """加载私有原映像，不运行输入驱动与用户客户端。"""
        cls.original = OriginalMovement()

    def test_axis_speed_matches_original(self):
        """横向与斜向使用不同基础速度，率为 1000 的特殊分支及正负加速逐位比较。"""
        rng = random.Random(0x4c8c80)
        cases = []
        for rate in (-1000, 0, 1, 850, 999, 1000, 1001, 2000):
            for direction in ('Left', 'Right', 'Up', 'Down', 'Stopped'):
                for diagonal in (False, True):
                    cases.append(dict(kind='axis', direction=direction, diagonal=diagonal, movement_rate=rate,
                                      parameters=dict(straight_speed=rng.randrange(-1000, 1000), diagonal_speed=rng.randrange(-1000, 1000), acceleration=rng.randrange(-2000, 2000))))
        for rate in (2147483647, -2147483648):
            for direction in ('Left', 'Right'):
                cases.append(dict(kind='axis', direction=direction, diagonal=True, movement_rate=rate,
                                  parameters=dict(straight_speed=2147483647, diagonal_speed=-2147483648, acceleration=2147483647)))
        for source, actual in zip(cases, run(cases)):
            expected = self.original.axis(source)
            with self.subTest(source=source):
                self.assertEqual(struct.pack('<f', actual['velocity']), struct.pack('<f', expected['velocity']))
                self.assertEqual(actual['acceleration'], expected['acceleration'])

    def test_state_entry_base_parameters_from_original_instructions(self):
        """实际执行步行与奔跑状态入口中的参数生产区段，不用猜测的统一奔跑倍数。"""
        cases = [dict(kind='parameters', running=running, modifiers=modifiers, jumping=jumping)
                 for running in (False, True) for jumping in (False, True) for modifiers in ([1, 1], [0.85, 0.95], [1.333, 1.5], [0, -1], [1e10, -1e10])]
        for source, actual in zip(cases, run(cases)):
            self.assertEqual(actual, self.original.base_parameters(source['running'], source['modifiers'], source['jumping']))

    def test_opposite_keys_restore_held_direction_and_confusion(self):
        """松开较新的相反键后恢复旧键，混乱在选出真实方向后反转。"""
        for confused in (False, True):
            frames = [dict(now_ms=0, pressed=[0, 2]), dict(now_ms=1, pressed=[0, 1, 2, 3]),
                      dict(now_ms=2, pressed=[0, 2]), dict(now_ms=3, pressed=[])]
            histories = [[(0, True), (2, True)], [(0, True), (2, True), (1, True), (3, True)],
                         [(0, True), (2, True), (1, False), (3, False)], [(0, False), (2, False), (1, False), (3, False)]]
            actual = run([dict(kind='directions', frames=frames, confused=confused)])[0]
            self.assertEqual(actual, [self.original.directions(history, confused) for history in histories])
