"""通过原完整辅助链比较公共移动控制，包含真实物理写入、减少控制与公共输入更新。"""
from __future__ import annotations
import copy
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_movement_control_exe import OriginalMovementControl, DIRECTIONS
from test_pvf import ROOT

PROBE = Path(os.environ.get('GAME_MOVEMENT_CONTROL_PROBE',ROOT/'target/town-review/debug/examples/movement_control_probe.exe'))


def source():
    """设置来源已知的普通参数并明确给出所有测试环境。"""
    return dict(movement=dict(axes=[dict(parameters=dict(straight_speed=143,diagonal_speed=119,acceleration=0),accept_direction_input=True,stop_at_zero_velocity=False),
                                   dict(parameters=dict(straight_speed=114,diagonal_speed=95,acceleration=0),accept_direction_input=True,stop_at_zero_velocity=False)],
                              directions=['Stopped','Stopped'],movement_rate=1000,animation_rate=1000,rate_sources=[1,0],rate_multipliers=[1,1],
                              pause_kind=0,direction_request_blocked=False,preserved_axis=-1,preserved_direction='Right'),
                physics=dict(axes=[dict(position=0,velocity=0,acceleration=0,acceleration_remaining_ms=-1) for _ in range(3)],
                             owner_attached=True,locally_controlled=True,synchronization_needed=0),
                rates={'1':1234,'2':987,'3':876,'4':765},external_vector=True,input_directions=['Stopped','Stopped'],operations=[])


class MovementControlTests(unittest.TestCase):
    """原方向门与输入更新不是同一套门，原物理同步保持在实际控制端方法中。"""
    @classmethod
    def setUpClass(cls):
        """装入固定版本的全部共享方法。"""
        cls.original=OriginalMovementControl()

    def compare(self,cases):
        """逐操作比较所有字段、速度位模式及外部消费者的调用顺序。"""
        result=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=30)
        self.assertEqual(result.returncode,0,result.stderr.decode())
        for at,(case,actual) in enumerate(zip(cases,json.loads(result.stdout))):
            expected=self.original.run_movement(case)
            if actual!=expected:(ROOT/'artifacts/character-actions/movement-control-mismatch.json').write_text(json.dumps(dict(source=case,actual=actual,expected=expected),indent=2),encoding='utf-8')
            self.assertEqual(actual,expected,f'case {at}; see movement-control-mismatch.json')

    def test_complete_helpers_baseline_and_repeated_rates(self):
        """安装参数、倍率、方向、输入及定期刷新在同一实例上运行，不以独立快照掩盖生命周期。"""
        case=source();case['operations']=[dict(kind='directions',directions=['Right','Up'],force=False),
            dict(kind='rates',sources=[1,2],fixed_rates=[1000,1000],multipliers=[.87,1.05]),
            dict(kind='refresh'),dict(kind='refresh'),dict(kind='movement_rate',value=16777217),
            dict(kind='animation_rate',value=16777217),dict(kind='input',directions=['Left','Stopped'])]
        self.compare([case])

    def test_blocked_explicit_request_still_runs_real_common_input_update(self):
        """虚表 +794 实际运行 4DAFB0，不能用空职业通知让显式异常门误挡全部输入。"""
        case=source();case['movement']['direction_request_blocked']=True;case['input_directions']=['Right','Up']
        case['operations']=[dict(kind='directions',directions=['Stopped','Stopped'],force=False)]
        expected=self.original.run_movement(case)
        self.assertEqual(expected[-1]['movement']['directions'],['Right','Up'])
        self.assertEqual(expected[-1]['calls'],[['input',0],['input',1]])
        self.compare([case])

    def test_direction_gates_repeated_acceleration_and_input_flags(self):
        """显式设置检查异常门，输入更新不检查；同方向非零加速度不重启截止时间。"""
        cases=[]
        for attached in (False,True):
            for controlled in (False,True):
                for pause in (0,1,2):
                    for blocked in (False,True):
                        for mask in range(4):
                            case=source();case['physics'].update(owner_attached=attached,locally_controlled=controlled)
                            case['movement'].update(pause_kind=pause,direction_request_blocked=blocked,preserved_axis=mask%3-1)
                            for axis in range(2):
                                case['movement']['axes'][axis].update(accept_direction_input=bool(mask&(1<<axis)),stop_at_zero_velocity=True)
                                case['movement']['axes'][axis]['parameters']['acceleration']=100 if axis==0 else -100
                            case['operations']=[dict(kind='directions',directions=['Right','Up'],force=False),
                                dict(kind='directions',directions=['Right','Up'],force=False),
                                dict(kind='directions',directions=['Left','Down'],force=True),
                                dict(kind='input',directions=['Stopped','Stopped']),dict(kind='input',directions=['Right','Up'])]
                            cases.append(case)
        self.compare(cases)

    def test_full_random_sequences_parameters_forced_motion_and_speed_sources(self):
        """多步交错更新覆盖倍率溢出、强制与普通写入、输入保留轴、负加速度和已变化的物理记录。"""
        rng=random.Random(0x4c8f20);cases=[]
        for _ in range(384):
            case=source();movement=case['movement'];physics=case['physics']
            case['external_vector']=bool(rng.getrandbits(1));physics.update(owner_attached=bool(rng.getrandbits(1)),locally_controlled=bool(rng.getrandbits(1)))
            case['input_directions']=[rng.choice(DIRECTIONS),rng.choice(DIRECTIONS)]
            movement.update(pause_kind=rng.choice([0,0,1]),direction_request_blocked=rng.random()<.15,
                            directions=[rng.choice(DIRECTIONS),rng.choice(DIRECTIONS)],preserved_axis=rng.choice([-1,0,1]),preserved_direction=rng.choice(DIRECTIONS))
            for axis in range(2):
                movement['axes'][axis].update(accept_direction_input=bool(rng.getrandbits(1)),stop_at_zero_velocity=bool(rng.getrandbits(1)))
                physics['axes'][axis].update(velocity=rng.choice([-143,-1,0,1,286]),acceleration=rng.choice([-1000,0,1000]),acceleration_remaining_ms=rng.choice([-1,0,33]))
            for _ in range(14):
                kind=rng.choice(['parameters','directions','rates','movement_rate','animation_rate','input','refresh'])
                if kind=='parameters':
                    setting=dict(parameters=dict(straight_speed=rng.choice([-2147483648,-143,0,286,2147483647]),diagonal_speed=rng.choice([-119,0,238]),acceleration=rng.choice([-1000,0,1000])),
                                 accept_direction_input=bool(rng.getrandbits(1)),stop_at_zero_velocity=bool(rng.getrandbits(1)))
                    operation=dict(kind=kind,axis=rng.randrange(3),setting=setting)
                elif kind in ('directions','input'):
                    operation=dict(kind=kind,directions=[rng.choice(DIRECTIONS),rng.choice(DIRECTIONS)])
                    if kind=='directions':operation['force']=bool(rng.getrandbits(1))
                elif kind=='rates':operation=dict(kind=kind,sources=[rng.randrange(6),rng.randrange(6)],fixed_rates=[rng.randrange(-2000,3000),rng.randrange(-2000,3000)],multipliers=[rng.choice([0,.1,.87,1,1.05,-1]),rng.choice([0,.1,1,1.05,-1])])
                elif kind in ('movement_rate','animation_rate'):operation=dict(kind=kind,value=rng.choice([-2147483648,-1,0,1000,16777217,2147483647]))
                else:operation=dict(kind=kind)
                case['operations'].append(operation)
            cases.append(case)
        self.compare(cases)
