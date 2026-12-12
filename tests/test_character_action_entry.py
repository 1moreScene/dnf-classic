"""原完整公共动作入口与 Rust 状态、移动、物理和有序资源消费者比较。"""
from __future__ import annotations
import copy
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_action_entry_exe import OriginalActionEntry
from test_character_movement_control import source as movement_source
from test_pvf import ROOT

PROBE=Path(os.environ.get('GAME_ACTION_ENTRY_PROBE',ROOT/'target/town-review/debug/examples/action_entry_probe.exe'))


def request(state,arguments=()):
    """原标志作为显式输入，不在探针补造缺省状态参数。"""
    return dict(state=state,arguments=list(arguments),reset_state_timer=True,reset_body_motion=True)


def source():
    """提供稳定资源身份与明确属性；资源安装内部是本测试声明的边界。"""
    case=movement_source();case.pop('operations')
    case['actor']=dict(state=0,waiting=True,jump_phase=0,jump_mode=0,jump_attack_count=3,jump_attack_limit=2,
                       air_turn_lock=1,jump_base_speeds=[[286,238],[136,114]],attack_index=0,current_attack_skill=46,
                       attack_sound='SM_ATTACK_01',gravity_mode=2,gravity_damage_tracking=True,gravity_damage_total=100,
                       damage_state_tracking=True,damage_state_marked=True,damage_state_elapsed_ms=123,damage_state_started_ms=456,
                       damage_phase=2,damage_recovery_effect_enabled=True,object_flags=0x111)
    motions={name:dict(body=0x20a4000+index*0x100,compound=None,attack=0x20a8000+index*0x100) for index,name in enumerate(['Waiting','Sitting','Jump','JumpAttack','NormalAttack','Dash'])}
    case['environment']=dict(body=0x20a6000,compound=None,status_16=False,motions=motions,modifiers=[1,1],jump_frames=dict(start=1,fall=8,landing=15),
                             facing='Right',jump_speed=100,weight=60000,gravity=-1500,fixed_gravity=-1500,height_constraint=0,height_target=0,
                             scene=False,rates=case['rates'],input_directions=case['input_directions'],event_slots=[0,10,22],event_state=None)
    case['requests']=[]
    return case


class ActionEntryTests(unittest.TestCase):
    """公共入口本体、方向门和实际物理写入不替换，资源、时钟重置和场景输出边界单独列明。"""
    @classmethod
    def setUpClass(cls):
        """加载固定原入口及公共移动链。"""
        cls.original=OriginalActionEntry()

    def compare(self,cases):
        """逐请求比较所有状态，失败写入可复核文件并在首个分歧停止。"""
        result=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=30)
        self.assertEqual(result.returncode,0,result.stderr.decode())
        for at,(case,actual) in enumerate(zip(cases,json.loads(result.stdout))):
            expected=self.original.run_entry(case)
            if actual!=expected:(ROOT/'artifacts/character-actions/action-entry-mismatch.json').write_text(json.dumps(dict(source=case,actual=actual,expected=expected),indent=2),encoding='utf-8')
            self.assertEqual(actual,expected,f'case {at}; see action-entry-mismatch.json')

    def test_complete_original_entry_jump_attack_return_and_normal_combo(self):
        """同一对象经历准备、起跳、空攻、恢复、落地及普通连段，验证阶段计数和资源重置顺序。"""
        case=source();case['requests']=[request(0),request(6,[0,0,0]),request(6,[1,0,350]),request(7),request(6,[1,0,0]),
                                      request(6,[2,0,0]),request(0),request(8,[0]),request(8,[1]),request(8,[2]),request(0)]
        self.compare([case])

    def test_ground_height_and_jump_phases_gates_modes_compound_and_locks(self):
        """覆盖受击恢复、站立高度、零浮空力恢复、特殊跳跃、暂停门、次数重置和空资源保留。"""
        cases=[]
        for old in (0,4,6,7,8,11):
            for mode in (0,1):
                for phase in (0,1,2,3):
                    for power in (-1,0,350):
                        case=source();case['actor']['state']=old
                        case['requests']=[request(6,[phase,mode,power])]
                        case['physics']['axes'][2]['velocity']=-10 if phase%2 else 10
                        if power<0:
                            case['environment']['compound']=0x20a7000
                            case['environment']['motions']['Jump']['compound']=0x20a5000
                        cases.append(case)
        for offset in (-50,0,50):
            case=source();case['actor']['state']=4;case['environment'].update(height_constraint=1,height_target=100+offset)
            case['physics']['axes'][2]['position']=100;case['requests']=[request(0),request(1)]
            cases.append(case)
        for facing in ('Left','Right'):
            case=source();case['environment'].update(scene=True,facing=facing);case['requests']=[request(6,[2,0,0])];cases.append(case)
        self.compare(cases)

    def test_random_original_sequences_control_reset_flags_and_state_callbacks(self):
        """随机交错动作检查控制端/远端、原状态回调再次写状态、溢出计数及多个空资源分支。"""
        rng=random.Random(0x4ca0d0);cases=[]
        for _ in range(384):
            case=source();actor=case['actor'];env=case['environment'];physics=case['physics'];movement=case['movement']
            actor.update(state=rng.choice([0,1,4,6,7,8,11]),jump_attack_count=rng.choice([-1,0,1,2147483647]),object_flags=rng.choice([0,0x111,0x211]),
                         gravity_damage_tracking=bool(rng.getrandbits(1)),damage_state_tracking=bool(rng.getrandbits(1)),damage_state_marked=bool(rng.getrandbits(1)),damage_phase=rng.choice([0,1,2]))
            env.update(status_16=rng.random()<.1,modifiers=[rng.choice([.5,.87,1,1.25]),rng.choice([.5,.87,1,1.25])],
                       facing=rng.choice(['Left','Right']),scene=bool(rng.getrandbits(1)),event_slots=rng.choice([[],[0],[0,10,22]]),event_state=rng.choice([None,None,None,4,9,0]))
            movement.update(direction_request_blocked=env['status_16'],pause_kind=rng.choice([0,0,1,2]))
            case['input_directions']=[rng.choice(['Left','Right','Stopped']),rng.choice(['Up','Down','Stopped'])];env['input_directions']=case['input_directions']
            physics.update(owner_attached=bool(rng.getrandbits(1)),locally_controlled=bool(rng.getrandbits(1)))
            physics['axes'][2]['velocity']=rng.choice([-100,0,100]);case['external_vector']=bool(rng.getrandbits(1))
            for index,name in enumerate(['Waiting','Sitting','Jump','JumpAttack','NormalAttack']):
                env['motions'][name]['compound']=None if rng.random()<.6 else 0x20a5000+index*0x100
                if name!='Jump' and rng.random()<.3:env['motions'][name]['body']=None
                if rng.random()<.3:env['motions'][name]['attack']=None
            for _ in range(8):
                state=rng.choice([0,1,6,7,8,11]);arguments=[rng.randrange(4),rng.choice([0,1]),rng.choice([0,1,350])] if state==6 else ([rng.randrange(3)] if state==8 else [])
                if state==6 and arguments[0]==0 and rng.random()<.3:arguments.append(rng.choice([0,1,5]))
                item=request(state,arguments);item.update(reset_state_timer=bool(rng.getrandbits(1)),reset_body_motion=bool(rng.getrandbits(1)));case['requests'].append(item)
            cases.append(case)
        self.compare(cases)
