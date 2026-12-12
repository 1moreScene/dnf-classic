"""原完整命中资格入口与设备无关的公共执行链比较，不以几何相交代替命中结算。"""
from __future__ import annotations
import itertools
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_hit_attempt_exe import OriginalHitAttempt
from test_character_attack_info import f32_tree
from test_pvf import ROOT

PROBE=Path(os.environ.get('GAME_HIT_ATTEMPT_PROBE',ROOT/'target/town-review/debug/examples/hit_attempt_probe.exe'))


def fixture():
    """仅提供外部对象关系、当前几何与防御响应；过滤和副作用都留给原函数。"""
    return dict(owners={0:0,1:0,2:2,3:2},permissions=dict(attack_myself=False,attack_friend=False,attack_enemy=True),
                environment=dict(controlled=[0],attack_owners={str(i):i//2*2 for i in range(4)},bypass_friend_filter=[],
                    enemy_results=[True],contact=dict(origin=[1.25,-2.5,3.75],size=[4.5,5.25,6.125]),defense_type=0),requests=[])


class CharacterHitAttemptTests(unittest.TestCase):
    """查询与执行、重复时钟与历史记录、关系回调与通知都按原实际顺序比较。"""
    def compare(self,cases):
        """核对原返回/输出和每步实际历史及有序接口；记录首个完整差异。"""
        process=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=60)
        self.assertEqual(process.returncode,0,process.stderr.decode());output=json.loads(process.stdout)
        self.assertEqual(len(output),len(cases));original=OriginalHitAttempt()
        for index,(case,actual) in enumerate(zip(cases,output)):
            expected=original.run(case)
            if f32_tree(actual)!=f32_tree(expected):
                (ROOT/'artifacts/character-actions/hit-attempt-failure.json').write_text(json.dumps(dict(index=index,case=case,actual=actual,expected=expected),indent=2),encoding='utf-8')
                self.fail(f'case {index}: original hit attempt differs; see artifacts/character-actions/hit-attempt-failure.json')

    def test_permissions_control_geometry_defense_and_repeat_mode(self):
        """命中后才检查特殊重复时钟，防御返回 3 时仍可能更新时钟，但不记普通命中/发通知。"""
        cases=[]
        for permissions,controlled,mode,execute,geometry,defense in itertools.product(itertools.product([False,True],repeat=3),([], [0], [2], [0,2]),(0,1,2),(False,True),(False,True),(-1,0,3)):
            case=fixture();case['permissions']=dict(zip(['attack_myself','attack_friend','attack_enemy'],permissions))
            case['environment'].update(controlled=controlled,defense_type=defense)
            if not geometry:case['environment']['contact']=None
            case['requests']=[dict(attacker=0,target=2,execute=execute,copy_contact=True,collision_mode=mode,now_ms=now) for now in (0,999,1000)]
            cases.append(case)
        self.compare(cases)

    def test_owner_alias_queries_and_changing_relation_callbacks(self):
        """不缓存两次敌我查询，查询型尝试也会动类型 2 时钟；目标别名与历史归属分别处理。"""
        cases=[];rng=random.Random(0x4fed50)
        for _ in range(420):
            case=fixture();case['permissions']={key:rng.choice([False,True]) for key in case['permissions']}
            case['environment'].update(controlled=rng.sample(range(4),rng.randrange(5)),
                attack_owners={str(i):rng.randrange(3) for i in range(4)},bypass_friend_filter=rng.sample(range(4),rng.randrange(5)),
                enemy_results=[rng.choice([False,True]) for _ in range(10)],defense_type=rng.randrange(-1,5))
            if rng.choice([False,True]):case['environment']['contact']=None
            case['requests']=[dict(attacker=rng.randrange(2),target=rng.choice([0,2,3]),execute=rng.choice([False,True]),copy_contact=rng.choice([False,True]),
                collision_mode=rng.randrange(4),now_ms=rng.choice([0,1,999,1000,1001,2147483647,-2147483648])) for _ in range(8)]
            cases.append(case)
        self.compare(cases)
