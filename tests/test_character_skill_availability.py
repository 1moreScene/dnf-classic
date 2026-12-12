"""独立执行原完整公共与职业状态刷新，覆盖源测试没有包含的允许状态边界。"""
from __future__ import annotations
import copy
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_skill_availability_exe import OriginalSkillAvailability
from test_character_skills import skill_case
from test_pvf import ROOT
PROBE=Path(os.environ.get('GAME_SKILL_AVAILABILITY_PROBE',ROOT/'target/town-review/debug/examples/skill_availability_probe.exe'))


def run(cases):
    """运行真实 Rust 技能、公共指令及职业规则。"""
    result=subprocess.run([str(PROBE)],input=json.dumps([skill_case()['data'],cases]).encode(),capture_output=True,timeout=60)
    if result.returncode:raise RuntimeError(result.stderr.decode())
    return json.loads(result.stdout)


def context(rng,state,job=True):
    """仅生成原对象有效输入，不在 Python 中重写技能启用规则。"""
    return dict(state=dict(controlling=True,skill_input_allowed=True,state=state,damage_phase=rng.randrange(4),jump_phase=rng.randrange(3),jump_attack_count=rng.randrange(-1,4),jump_attack_limit=rng.randrange(-1,4),jump_mode=rng.randrange(3),casting_phase=rng.randrange(4),casting_style=rng.randrange(2),casting_skill=rng.choice([0,46,74]),cancel_requested=bool(rng.getrandbits(1))),
                job=None if not job else dict(weapon_kind=rng.randrange(6),skill_62_ready=bool(rng.getrandbits(1)),air_attack_override_active=bool(rng.getrandbits(1)),momentary_slash_phase=rng.randrange(3),stand_alone_wave_phase=rng.randrange(3),illusion_slash_phase=rng.randrange(3),moonlight_slash_phase=rng.randrange(3)),
                skills=[dict(index=index,enabled=bool(rng.getrandbits(1)),blocked=bool(rng.getrandbits(1)),command_enabled=bool(rng.getrandbits(1)),level=rng.randrange(-1,4),static_data=[rng.randrange(-1,4) for _ in range(3)]) for index in range(222)],
                entries=[rng.choice([None,*range(222)]) for _ in range(rng.randrange(20))],basic=[bool(rng.getrandbits(1)) for _ in range(7)],cancel=None)


class SkillAvailabilityTests(unittest.TestCase):
    """预期输出来自原状态消费者，原 781ED0/77D710 效果查询结果单独作为外部输入。"""
    @classmethod
    def setUpClass(cls):
        """隔离原映像的技能实例、保护池和管理器记录。"""
        cls.original=OriginalSkillAvailability()

    def compare(self,cases):
        """逐组比较全部技能、全部实际命令和取消请求字节。"""
        for index,(case,actual) in enumerate(zip(cases,run(cases))):
            expected=self.original.run_availability(case)
            if actual!=expected:(ROOT/'artifacts/character-actions/skill-availability-mismatch.json').write_text(json.dumps(dict(source=case,actual=actual,expected=expected),indent=2),encoding='utf-8')
            self.assertEqual(actual,expected,f'case {index}; see skill-availability-mismatch.json')

    def test_original_complete_common_and_swordman_state_refresh(self):
        """所有有效和相邻状态；非控制端、门控关闭、空管理器及重复引用。"""
        rng=random.Random(0x782170);cases=[]
        for job in (False,True):
            for state in range(-1,45):
                for gate in (False,True):
                    case=context(rng,state,job);case['state']['skill_input_allowed']=gate;cases.append(case)
        for _ in range(160):
            case=context(rng,rng.choice([0,4,6,8,10,11,23,34,37,40,42]));case['state']['controlling']=bool(rng.getrandbits(1));cases.append(case)
        self.compare(cases)

    def test_original_complete_cancel_rules_and_noncontrolling_no_write(self):
        """取消请求与被动等级分别门控；原先陈旧的命令允许位只在状态改变时更新。"""
        rng=random.Random(0x77d0d0);cases=[]
        for job in (False,True):
            for controlling in (False,True):
                for gate in (False,True):
                    for requested in (False,True):
                        for _ in range(6):
                            case=context(rng,8,job);case['state'].update(controlling=controlling,skill_input_allowed=gate);case['cancel']=requested;cases.append(case)
        self.compare(cases)

    def test_upper_slash_requires_cancel_passive_only_during_normal_attack(self):
        """同一技能在站立可用，普攻中由强制上挑等级决定，关闭输入后不可用。"""
        rng=random.Random(46);cases=[]
        for state,level in ((0,0),(11,0),(8,0),(8,1)):
            case=context(rng,state);case['entries']=list(range(222));case['skills'][48]['level']=level;cases.append(case)
        actual=run(cases)
        self.assertEqual([next(skill[1] for skill in item['skills'] if skill[0]==46) for item in actual],[True,True,False,True])
        self.compare(cases)

    def test_original_casting_allows_missing_optional_skill_lookup(self):
        """只有此公共分支允许查找为空：未知编号不伪造技能，也不使整个状态刷新失败。"""
        rng=random.Random(0x4dca18);cases=[]
        for index in (-1,222,999):
            case=context(rng,10);case['state'].update(casting_phase=2,casting_style=0,casting_skill=index);cases.append(case)
        self.compare(cases)
