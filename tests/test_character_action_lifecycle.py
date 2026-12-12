"""直接对照原状态 6/7/8 完成分支，检查准备、腾空、下落、落地、空攻及队列覆盖。"""
from __future__ import annotations
import copy
import itertools
import json
import os
from pathlib import Path
import subprocess
import unittest
from reference_action_lifecycle_exe import OriginalActionLifecycle
from test_pvf import ROOT

PROBE = Path(os.environ.get('GAME_ACTION_LIFECYCLE_PROBE', ROOT / 'target/town-review/debug/examples/action_lifecycle_probe.exe'))


def fixture():
    """提供实际帧和物理状态的明确调用上下文，不在夹具规定职业默认值。"""
    return dict(lifecycle=dict(state=6, controlling=True, animation=dict(frame=1, finished=False, is_jump_motion=True),
                              compound_animation=False, jump_phase=0, jump_mode=0, jump_end_ms=500, now_ms=500,
                              jump_start_frame=1, jump_fall_frame=8, jump_power=430, vertical_velocity=0,
                              vertical_motion_state=0, desired_horizontal='Stopped', facing='Right', jump_attack_count=0, air_turn_lock=0),
                queue=dict(enabled=True, object_flags=0x111, pending=None))


class CharacterActionLifecycleTests(unittest.TestCase):
    """动画定位接口只记录副作用；分支、参数向量和请求优先级由原函数决定。"""
    @classmethod
    def setUpClass(cls):
        """固定哈希原映像与原保护值池供批量上下文复用。"""
        cls.original = OriginalActionLifecycle()

    def compare(self, cases):
        """同时核对请求队列和转向、复合/主体定位的真实有序调用。"""
        process = subprocess.run([str(PROBE)], input=json.dumps(cases).encode(), capture_output=True, timeout=30)
        self.assertEqual(process.returncode, 0, process.stderr.decode())
        output = json.loads(process.stdout)
        self.assertEqual(len(output), len(cases))
        for case, actual in zip(cases, output):
            with self.subTest(case=case):self.assertEqual(actual, self.original.process_lifecycle(case))

    def test_prepare_fall_landing_and_attack_completion(self):
        """覆盖空 ANI、原临界帧、零速度、落地状态以及攻击结束先于落地的分支顺序。"""
        cases = []
        for state, phase, mode, animation, velocity, physical in itertools.product((6,7,8),(0,1,2),(0,1),
                (None,dict(frame=0,finished=False,is_jump_motion=True),dict(frame=1,finished=False,is_jump_motion=True),
                 dict(frame=7,finished=True,is_jump_motion=True),dict(frame=8,finished=False,is_jump_motion=False)),
                (-1,0,1),(0,4)):
            case=fixture();case['lifecycle'].update(state=state,jump_phase=phase,jump_mode=mode,animation=animation,vertical_velocity=velocity,vertical_motion_state=physical)
            cases.append(case)
        self.compare(cases)

    def test_sitting_motion_completes_standing_recovery(self):
        """原状态一的独立 ANI 结束分支用于受击后起身；空主体和未结束动画不能提前站立。"""
        cases=[]
        for controlling,animation in itertools.product((False,True),(None,dict(frame=0,finished=False,is_jump_motion=False),dict(frame=0,finished=True,is_jump_motion=False))):
            case=fixture();case['lifecycle'].update(state=1,controlling=controlling,animation=animation)
            cases.append(case)
        self.compare(cases)

    def test_air_turn_compound_seek_and_deadline_edges(self):
        """主体重复定位不能合并；复合定位与主体定位分开，空中转向检查两个原保护字段。"""
        cases=[]
        for compound, direction, count, lock, mode in itertools.product((False,True),('Stopped','Left','Right'),(0,1),(0,1),(0,1)):
            case=fixture();case['lifecycle'].update(jump_phase=1,compound_animation=compound,desired_horizontal=direction,jump_attack_count=count,air_turn_lock=lock,jump_mode=mode)
            cases.append(case)
        for end,now in itertools.product((499,500,501),(499,500,501)):
            case=fixture();case['lifecycle'].update(jump_phase=2,jump_mode=1,jump_end_ms=end,now_ms=now)
            cases.append(case)
        self.compare(cases)

    def test_authority_pending_death_and_priority_do_not_skip_local_effects(self):
        """非控制端不排队；更高优先级、死亡保护及禁用队列不阻止原本地帧定位。"""
        cases=[]
        for controlling,enabled,pending in itertools.product((False,True),(False,True),
                (None,dict(state=5,arguments=[2],priority=0,sent=True),dict(state=8,arguments=[1],priority=1,sent=False))):
            case=fixture();case['lifecycle'].update(controlling=controlling,jump_phase=1,vertical_velocity=-1,vertical_motion_state=4)
            case['queue'].update(enabled=enabled,object_flags=0x211,pending=copy.deepcopy(pending));cases.append(case)
        self.compare(cases)
