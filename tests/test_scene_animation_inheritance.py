"""场景重建须保留独立实例身份，不能把重复名称合并为一份时钟。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import re
import subprocess
import unittest
from reference_pvf import Archive
from test_pvf import ROOT

PROBE = Path(os.environ.get('SCENE_ANIMATION_INHERITANCE_PROBE', ROOT/'target/debug/examples'/('scene_animation_inheritance_probe.exe' if os.name == 'nt' else 'scene_animation_inheritance_probe')))


class SceneAnimationInheritanceTests(unittest.TestCase):
    """比较实际重建前后状态及后续运行，输入通过公共控制器设置。"""
    @classmethod
    def setUpClass(cls):
        """使用当前 CHR 声明的真实移动与跳跃 ANI，不构造等长假动画掩盖错误对应。"""
        archive = Archive.open(ROOT/'dnf-client/Script.pvf')
        text = archive.read('character/swordman/swordman.chr').decode('cp949')
        cls.move = 'character/swordman/'+re.search(r'\[move motion\]\s*`([^`]+)`', text, re.I)[1].lower()
        cls.jump = 'character/swordman/'+re.search(r'\[jump motion\]\s*`([^`]+)`', text, re.I)[1].lower()

    def entry(self, frame=0, paused=False, game=True, path=None):
        """每条配置都是独立对象，相同名称和路径也保持独立操作句柄。"""
        return dict(name='same-name', path=path or self.move, game_clock=game, frame=frame, paused=paused)

    def run_cases(self, cases):
        """调用真实场景装载、动画操作和继承接口，任何 panic 或资源诊断都失败。"""
        result = subprocess.run([str(PROBE)], input=json.dumps(cases).encode(), cwd=ROOT, capture_output=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stderr.decode('utf-8', errors='replace'))
        return json.loads(result.stdout)

    def test_duplicate_names_keep_separate_frames_and_pause_states(self):
        """两份同名同路径实例分别处于第二/第五帧，且一份暂停，重建后不得合并。"""
        cases = [dict(old=[self.entry(2, game=game), self.entry(5, paused=True, game=game)], new=[self.entry(game=game), self.entry(game=game)], elapsed_ms=360, after_ms=110, removed=[]) for game in [False, True]]
        for case, result in zip(cases, self.run_cases(cases)):
            with self.subTest(game=case['old'][0]['game_clock']):
                self.assertEqual([state['animation'] for state in result['inherited']], [state['animation'] for state in result['before']])
                self.assertEqual(result['after'][1]['animation']['frame'], 5)
                if case['old'][0]['game_clock']:
                    self.assertNotEqual(result['after'][0]['animation']['frame'], 2)

    def test_new_duplicate_and_destroyed_old_instance_do_not_reuse_one_clock(self):
        """旧实例只可对应一次，新增重复项从当前场景时刻开始，销毁项不参与匹配。"""
        cases = [dict(old=[self.entry(2), self.entry(5, paused=True)], new=[self.entry() for _ in range(count)], elapsed_ms=360, after_ms=110, removed=removed) for count, removed in [(3, []), (2, [0])]]
        for case, result in zip(cases, self.run_cases(cases)):
            expected = [state['animation']['frame'] for state in result['before'] if state['alive']]
            expected += [0]*(len(case['new'])-len(expected))
            self.assertEqual([state['animation']['frame'] for state in result['inherited']], expected)
            self.assertNotEqual(result['after'][-1]['animation']['frame'], 0)

    def test_binding_change_starts_new_timeline_at_current_scene_time(self):
        """新场景改变时钟所有者时不能复制旧类型实例，也不能从零时刻追赶累计场景时间。"""
        cases = [dict(old=[self.entry(5, paused=True, game=old_game)], new=[self.entry(game=not old_game)], elapsed_ms=360, after_ms=110, removed=[]) for old_game in [False, True]]
        for case, result in zip(cases, self.run_cases(cases)):
            with self.subTest(old_game=case['old'][0]['game_clock']):
                self.assertEqual(result['inherited'][0]['animation']['frame'], 0)
                if case['new'][0]['game_clock']:
                    self.assertNotEqual(result['after'][0]['animation']['frame'], 0)

    def test_same_name_different_paths_match_their_own_instances(self):
        """重排不同路径的同名实例时，身份还须包括路径，不能仅按名称出现次序关联。"""
        case = dict(old=[self.entry(2, paused=True), self.entry(4, paused=True, path=self.jump)], new=[self.entry(path=self.jump), self.entry()], elapsed_ms=360, after_ms=110, removed=[])
        result = self.run_cases([case])[0]
        self.assertEqual([state['animation']['frame'] for state in result['inherited']], [4, 2])
        self.assertEqual([state['animation']['frame'] for state in result['after']], [4, 2])

    def test_destroyed_new_instance_does_not_claim_old_animation(self):
        """新场景已经销毁的控件不得重新持有动画，也不得占用活实例的继承位置。"""
        case = dict(old=[self.entry(5, paused=True)], new=[self.entry(), self.entry()], elapsed_ms=360, after_ms=110, removed=[], removed_new=[0])
        result = self.run_cases([case])[0]
        for states in [result['inherited'], result['after']]:
            self.assertFalse(states[0]['alive'])
            self.assertIsNone(states[0]['animation'])
            self.assertEqual(states[1]['animation']['frame'], 5)
