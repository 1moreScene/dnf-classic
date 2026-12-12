"""原公共动作指令分派、请求队列及攻击预输入计数对照。"""
from __future__ import annotations
import copy
import itertools
import json
import os
from pathlib import Path
import subprocess
import unittest
from reference_action_control_exe import OriginalActionControl
from test_pvf import ROOT

PROBE = Path(os.environ.get('GAME_ACTION_CONTROL_PROBE', ROOT / 'target/town-review/debug/examples/action_control_probe.exe'))


def run(cases):
    """批量执行真正的公共动作消费者，期待值由原机器码单独产生。"""
    result = subprocess.run([str(PROBE)], input=json.dumps(cases).encode(), capture_output=True, timeout=30)
    if result.returncode:
        raise RuntimeError(result.stderr.decode())
    return json.loads(result.stdout)


def fixture():
    """提供完整公共上下文；具体连段帧由职业接口供给，本用例不规定职业缺省值。"""
    return dict(control=dict(controlling=True, pause_kind=0, state=0, dash_motion_available=True,
                             attack_motion_available=True, pick_up_instead_of_attack=False,
                             jump_phase=1, jump_attack_limit=1, jump_attack_count=0,
                             attack_index=0, animation_frame=5, combo_accept_frame=5,
                             attack_buffer=0, next_attack_override=-1),
                commands=dict(dash=[False, False], attack=False, jump=False),
                queue=dict(enabled=True, object_flags=0x111, pending=None))


class CharacterActionControlTests(unittest.TestCase):
    """不靠新增分派的同构 Python 代码，直接执行原分派及三个公共辅助函数。"""
    @classmethod
    def setUpClass(cls):
        """加载私有映像和固定布局的角色、指令注册表及原保护整数池。"""
        cls.original = OriginalActionControl()

    def compare(self, cases):
        """比较排队参数及预输入剩余次数，原请求函数同时检查优先级和允许位。"""
        for case, actual in zip(cases, run(cases)):
            with self.subTest(case=case):
                self.assertEqual(actual, self.original.process(case))

    def test_standing_running_air_and_combo_command_priority(self):
        """覆盖每组同时成立的查询状态；真实历史匹配此前由独立原指令测试覆盖。"""
        cases = []
        for state, pause, flags in itertools.product((0, 6, 8, 11), (0, 1, 2), itertools.product((False, True), repeat=4)):
            case = fixture()
            case['control'].update(state=state, pause_kind=pause)
            case['commands'].update(dash=list(flags[:2]), attack=flags[2], jump=flags[3])
            cases.append(case)
        self.compare(cases)

    def test_motion_availability_air_limit_and_combo_frame_edges(self):
        """奔跑无动作时继续检查跳跃；空中次数和连段帧分别覆盖临界值。"""
        cases = []
        for dash, attack, pickup in itertools.product((False, True), repeat=3):
            case = fixture()
            case['control'].update(dash_motion_available=dash, attack_motion_available=attack, pick_up_instead_of_attack=pickup)
            case['commands'].update(dash=[True, False], attack=True)
            cases.append(case)
        for phase, count, limit in itertools.product((0, 1, 2), (-1, 0, 1, 2), (0, 1, 2)):
            case = fixture()
            case['control'].update(state=6, jump_phase=phase, jump_attack_count=count, jump_attack_limit=limit)
            case['commands']['attack'] = True
            cases.append(case)
        for frame, accept, buffered, override in itertools.product((4, 5, 6), (None, 5), (0, 1, 2, 9), (-1, 0, 7)):
            case = fixture()
            case['control'].update(state=8, animation_frame=frame, combo_accept_frame=accept, attack_buffer=buffered, next_attack_override=override)
            cases.append(case)
        self.compare(cases)

    def test_native_request_gates_preserve_priority_but_consume_one_buffer(self):
        """高优先级阻止连段请求时，原 +774 仍只减一；保护死亡、禁用和非控制对象一并检查。"""
        cases = []
        for flags, enabled, controlling, previous, priority in itertools.product((0x111, 0x211), (False, True), (False, True), (0, 5), (0, 1, 2, 3)):
            case = fixture()
            case['control'].update(state=8, attack_buffer=3, controlling=controlling)
            case['queue'].update(enabled=enabled, object_flags=flags,
                                 pending=dict(state=previous, arguments=[9, 10], priority=priority, sent=True))
            cases.append(copy.deepcopy(case))
        self.compare(cases)
