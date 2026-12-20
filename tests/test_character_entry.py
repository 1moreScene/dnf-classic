"""原角色入口完整调用公共入口，对比位移、状态、资源事件和临时技能等级生命周期。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_character_entry_exe import OriginalCharacterEntry
from test_character_action_entry import source as common_source,request
from test_pvf import ROOT
PROBE=Path(os.environ.get('GAME_ACTION_ENTRY_PROBE',ROOT/'target/town-review/debug/examples/action_entry_probe.exe'))


def source():
    """以已验证公共对象为基础，显式提供原职业构造确认的攻击位移参数。"""
    case=common_source();case['character']=dict(running_loop_enabled=False,attack_release_motion=[100,-300],attack_forward_motion=[200,-300],temporary_skill_levels=[])
    case['environment'].update(local=True,surface=dict(dungeon_index=0,map_index=0,shadow_type='Normal'),scene_kind=1,scene_waiting_body=0x20a9000,refresh_state=None,character_event_state=None,dash_deceleration_time=100)
    case['environment']['motions']['DashAttack']=dict(body=0x20a9800,compound=None,attack=0x20a9900)
    return case


class CharacterEntryTests(unittest.TestCase):
    """角色层不会因公共入口拒绝进入而跳过原有后处理；回调状态变更在原顺序点比较。"""
    @classmethod
    def setUpClass(cls):
        """使用固定 EXE 和真实公共移动、物理、动作入口。"""
        cls.original=OriginalCharacterEntry()

    def compare(self,cases):
        """逐请求完整比较，不仅检查动作资源名。"""
        result=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=60)
        if result.returncode:raise RuntimeError(result.stderr.decode())
        for at,(case,actual) in enumerate(zip(cases,json.loads(result.stdout))):
            expected=self.original.run_entry(case)
            if actual!=expected:(ROOT/'artifacts/character-actions/character-entry-mismatch.json').write_text(json.dumps(dict(source=case,actual=actual,expected=expected),indent=2),encoding='utf-8')
            self.assertEqual(actual,expected,f'case {at}; see character-entry-mismatch.json')

    def test_original_running_jump_and_normal_combo_sequence(self):
        """同一活动对象执行奔跑、准备跳跃、起跳、落地和连段后的位移参数刷新。"""
        case=source();case['requests']=[request(11),request(6,[0,0,0]),request(6,[1,0,350]),request(7),request(6,[2,0,0]),request(0),request(8,[0]),request(8,[1]),request(8,[2]),request(0)]
        self.compare([case])

    def test_original_dash_attack_uses_absolute_velocity_and_frame_time(self):
        """奔跑中按攻击产生的状态十二读取实时速度，并在原移动/物理消费者中逐项比较。"""
        cases=[]
        for velocity in (-400.75,-0.25,0,0.25,400.75,2147484):
            for duration in (1,100,333,-100):
                for controlling in (False,True):
                    for facing in ('Left','Right'):
                        case=source();case['actor']['state']=11
                        case['physics']['locally_controlled']=controlling
                        case['physics']['axes'][0]['velocity']=velocity
                        case['environment'].update(facing=facing,dash_deceleration_time=duration)
                        case['requests']=[request(12),request(0)];cases.append(case)
        self.compare(cases)

    def test_dash_attack_zero_frame_time_is_diagnostic(self):
        """原 IDIV 的零分母不能用任意默认减速代替。"""
        case=source();case['environment']['dash_deceleration_time']=0;case['requests']=[request(12)]
        result=subprocess.run([str(PROBE)],input=json.dumps([case]).encode(),capture_output=True,timeout=10)
        self.assertNotEqual(result.returncode,0);self.assertIn(b'native dash attack division fault',result.stderr)

    def test_original_running_sound_surfaces_weight_boundaries_and_local_identity(self):
        """雪地两个来源、特殊地板、重量边界和本地身份分别控制输出。"""
        cases=[]
        for terrain,area,special in ((40,0,0),(0,50019,0),(0,0,0),(0,0,1),(0,0,2),(41,0,0),(40,0,1),(0,50019,1)):
            for weight in (59999,60000,99999,100000):
                for local in (False,True):
                    case=source();case['character']['running_loop_enabled']=True;case['environment'].update(scene=True,local=local,weight=weight,surface=dict(dungeon_index=terrain,map_index=area,shadow_type=('Normal','Mirror','MoreDarker')[special]));case['requests']=[request(11),request(0)];cases.append(case)
        self.compare(cases)

    def test_original_random_callbacks_controls_cleanup_and_attack_movement(self):
        """覆盖输入反向、非控制端、暂停、十九/二十三槽差别和临时技能等级清理后的通知。"""
        rng=random.Random(0x4e88d0);cases=[]
        for _ in range(256):
            case=source();env=case['environment'];actor=case['actor'];movement=case['movement'];actor['state']=rng.choice([0,1,4,6,7,8,11,12])
            env.update(local=bool(rng.getrandbits(1)),facing=rng.choice(['Left','Right']),refresh_state=rng.choice([None,None,0,6,8]),character_event_state=rng.choice([None,None,0,6,8]),event_slots=rng.choice([[],[0],[0,10,18,19,22]]),event_state=None,modifiers=[rng.choice([.5,1,1.25]),rng.choice([.5,1,1.25])])
            movement.update(pause_kind=rng.choice([0,0,1,2]));case['physics']['locally_controlled']=bool(rng.getrandbits(1));case['physics']['owner_attached']=bool(rng.getrandbits(1))
            case['input_directions']=[rng.choice(['Left','Right','Stopped']),rng.choice(['Up','Down','Stopped'])];env['input_directions']=case['input_directions']
            case['character']['temporary_skill_levels']=[dict(job=0,skill=46,amount=rng.choice([-1,1,4])) for _ in range(rng.randrange(4))]
            for _ in range(6):
                state=rng.choice([0,1,6,7,8,11,12]);item=request(state,[rng.choice([0,1,2]),0,rng.choice([0,350])] if state==6 else [rng.randrange(3)] if state==8 else [])
                item.update(reset_state_timer=bool(rng.getrandbits(1)),reset_body_motion=bool(rng.getrandbits(1)));case['requests'].append(item)
            cases.append(case)
        self.compare(cases)

    def test_original_scene_kind_waiting_callback_and_rejected_jump_postprocess(self):
        """场景类别决定主体，不能以等待标记代替；准备跳跃被拒绝仍执行角色后处理。

        此项特意验证入口之间的顺序，不能把公共入口返回值当作整个角色函数的提前返回。
        """
        cases=[]
        for state in (0,6):
            for local,kind,waiting in ((False,0,False),(True,1,False),(False,0,True),(True,1,True)):
                case=source();case['actor']['state']=11;case['character']['temporary_skill_levels']=[dict(job=0,skill=46,amount=1)]
                case['environment'].update(scene=True,scene_kind=kind,local=local,event_waiting=waiting,status_16=state==6)
                case['movement']['direction_request_blocked']=state==6;case['requests']=[request(state,[0,0,0] if state==6 else [])];cases.append(case)
        self.compare(cases)
