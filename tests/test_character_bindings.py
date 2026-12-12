"""原公共指令初始化与真实键历史仲裁衔接；不把单个职业键位写进公共状态机。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import subprocess
import unittest
from reference_character_bindings_exe import OriginalCharacterBindings
from reference_command_exe import OriginalCommands
from test_pvf import ROOT

PROBE = Path(os.environ.get('GAME_COMMAND_PROBE', ROOT / 'target/town-review/debug/examples/command_probe.exe'))


def run(frames):
    """通过实际公共指令构造器和历史更新器处理一组输入。"""
    result = subprocess.run([str(PROBE)], input=json.dumps([dict(kind='character_bindings', frames=frames)]).encode(),
                            capture_output=True, timeout=10)
    if result.returncode:
        raise RuntimeError(result.stderr.decode())
    return json.loads(result.stdout)[0]


class CharacterBindingTests(unittest.TestCase):
    """初始化内容来自完整原函数执行，边界输入再通过已对照的 CNCommandChecker。"""
    def test_original_constructor_and_registration_order(self):
        """比较原声明每一组及实际注册顺序，包含构造但未注册的 CREATURE。"""
        expected = OriginalCharacterBindings().initialize()
        actual = run([])
        self.assertEqual([command['units'] for command in actual['commands']], expected['commands'])
        self.assertEqual([actual['bindings']['creature']['units']], expected['unregistered'])

    def test_simultaneous_attack_jump_uses_original_history_match(self):
        """同帧键的历史顺序也参与匹配，不能只凭攻击先注册就推断攻击优先。"""
        result = run([dict(now_ms=0, pressed=[5, 6]), dict(now_ms=1, pressed=[5, 6]),
                      dict(now_ms=2, pressed=[]), dict(now_ms=3, pressed=[6])])
        attack, jump = result['bindings']['attack'], result['bindings']['jump']
        states = [frame['states'] for frame in result['trace']]
        history = [dict(key=key, pressed_at_ms=0, duration_ms=0, down=True, changed=True) for key in (5, 6)]
        original = OriginalCommands()
        for handle in (attack, jump):
            self.assertEqual(states[0][handle], original.evaluate(result['commands'][handle], history, 0))
        self.assertEqual(states[0][jump], 1)
        self.assertEqual(states[1][jump], 2)
        self.assertEqual(states[3][jump], 1)

    def test_dash_interval_inclusive_and_direction_independent(self):
        """两侧双击在原 500 毫秒边界有效，501 毫秒无效，混用左右不能构成同侧奔跑。"""
        for direction, slot in ((3, 0), (2, 1)):
            for elapsed in (499, 500, 501):
                result = run([dict(now_ms=0, pressed=[direction]), dict(now_ms=1, pressed=[]),
                              dict(now_ms=elapsed, pressed=[direction])])
                handle = result['bindings']['dash'][slot]
                self.assertEqual(result['trace'][-1]['states'][handle] == 1, elapsed <= 500)
        result = run([dict(now_ms=0, pressed=[3]), dict(now_ms=1, pressed=[]), dict(now_ms=50, pressed=[2])])
        self.assertTrue(all(result['trace'][-1]['states'][handle] == 0 for handle in result['bindings']['dash']))
