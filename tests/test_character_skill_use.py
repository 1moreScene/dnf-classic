"""直接比较原完整技能使用入口，覆盖失败组合、重复查询、MP 保护和两个消息路径。"""
from __future__ import annotations
import copy
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_skill_use_exe import OriginalSkillUse
from test_character_skills import skill_case
from test_pvf import ROOT

PROBE = Path(os.environ.get('GAME_SKILL_USE_PROBE', ROOT / 'target/town-review/debug/examples/skill_use_probe.exe'))


def source():
    """明确给出全部测试环境，数值仅用于探索边界，不是实现的游戏缺省值。"""
    return dict(index=46, skill=dict(data=skill_case()['data'], level=1, command_advantage=True),
                state=dict(mp=dict(value=100, synchronization_started_ms=777, decrease_block_limit_ms=500),
                           pause_kind=0, use_counts={}, has_inventory=True, item_decrease_block_limit_ms=200,
                           skill_hooks_active=False, counted_skill_uses=9, skill_use_mark=0, skill_use_followup_count=3),
                options=dict(show_alerts=True, consume_mp=True, consume_items=True),
                environment=dict(controlled=True, league=False, ai=False, mode=0, submode=0, local=True,
                                 job=0, cooling=False, costs=[6, 7], mp_timer_active=False, mp_timer_elapsed=0,
                                 item_timer_started=False, item_timer_elapsed=0, requirements=[[3037, 1], [9999, 0]],
                                 inventory={'3037':dict(slot=3, quantity=20)}, transaction=True,
                                 guide_stage=0, event_slots=[0, 10, 22], event_mp_delta=1,
                                 cool_times=[2000, 2001], channel_time=123456))


def run(cases):
    """调用实际 Rust 入口，期待值由隔离原机器码另行产生。"""
    result = subprocess.run([str(PROBE)], input=json.dumps(cases).encode(), capture_output=True, timeout=30)
    if result.returncode: raise RuntimeError(result.stderr.decode())
    return json.loads(result.stdout)


class SkillUseTests(unittest.TestCase):
    """入口本体不替换，环境接口和数值消费者各自单独说明证据范围。"""
    @classmethod
    def setUpClass(cls):
        """加载同版本原完整函数和原 MP 写入函数。"""
        cls.original = OriginalSkillUse()

    def compare(self, cases):
        """比较原返回、全部状态字段及环境调用顺序，不只比较最终 MP。"""
        for at, (case, actual) in enumerate(zip(cases, run(cases))):
            expected = self.original.run_use(case)
            if actual != expected:
                (ROOT / 'artifacts/character-actions/skill-use-mismatch.json').write_text(json.dumps(dict(at=at, source=case, actual=actual, expected=expected), indent=2), encoding='utf-8')
            self.assertEqual(actual, expected, f'case {at}; see artifacts/character-actions/skill-use-mismatch.json')

    def test_original_complete_entry_baseline(self):
        """正常入口包含库存、二次成本计算、原 MP 写入、23 槽事件和两路消息。"""
        self.compare([source()])

    def test_combined_failures_continue_checks_and_success_keeps_native_mp_order(self):
        """次数/冷却/MP 失败不会跳过后续物品检查；实际扣除用第二次成本，允许原回绕。"""
        cases = []
        for mask in range(16):
            for alerts in (False, True):
                case = source()
                case['options']['show_alerts'] = alerts
                case['skill']['data']['limit_count'] = [1]
                case['state']['use_counts'] = {'46':int(bool(mask & 1))}
                case['environment']['cooling'] = bool(mask & 2)
                case['state']['mp']['value'] = 5 if mask & 4 else 100
                if mask & 8: case['environment']['inventory'] = {}
                cases.append(case)
        for job, index in ((0,67),(0,77),(1,77),(1,67),(2,169),(3,46)):
            for costs in ([0,2147483647],[-1,-2147483648],[0,-1]):
                case = source(); case['index'] = index; case['environment']['job'] = job
                case['environment']['costs'] = costs; case['state']['mp']['value'] = 0
                case['state']['counted_skill_uses'] = 2147483647
                cases.append(case)
        self.compare(cases)

    def test_all_failure_gates_and_success_side_effects(self):
        """组合探索所有外部门、负数/溢出、空表、技能类型及数据变更后的实时读取。"""
        rng = random.Random(0x4ee9e0)
        cases = []
        for count in range(1536):
            case = source(); state = case['state']; env = case['environment']; skill = case['skill']
            case['index'] = rng.choice([0, 46, 67, 77, 169, 255, 256, -1])
            for key in case['options']: case['options'][key] = bool(rng.getrandbits(1))
            env.update(controlled=rng.random() > .03, local=rng.random() > .12, league=bool(rng.getrandbits(1)),
                       ai=rng.random() < .2, job=rng.randrange(6), mode=rng.choice([0,1,3,4,6,9]), submode=rng.choice([0,8]),
                       cooling=rng.random() < .23, mp_timer_active=bool(rng.getrandbits(1)),
                       mp_timer_elapsed=rng.choice([499,500,501]), item_timer_started=rng.random() < .2,
                       item_timer_elapsed=rng.choice([199,200,201]), transaction=rng.random() > .2,
                       event_mp_delta=rng.choice([-99,0,9]), event_slots=rng.choice([[],[0],[22],[0,10,22]]),
                       guide_stage=rng.randrange(2), channel_time=rng.choice([-1,65535,65536,2147483647]))
            state.update(pause_kind=rng.choice([0,0,0,2]), has_inventory=bool(rng.getrandbits(1)), skill_hooks_active=bool(rng.getrandbits(1)),
                         counted_skill_uses=rng.choice([0,-1,2147483647]), skill_use_followup_count=rng.randrange(5))
            state['mp']['value'] = rng.choice([-2147483648,-1,0,5,6,100,2147483647])
            env['costs'] = [rng.choice([-2147483648,-1,0,6,100,2147483647]) for _ in range(2)]
            env['cool_times'] = [rng.choice([-1,0,100,65535,65536]) for _ in range(2)]
            skill['command_advantage'] = bool(rng.getrandbits(1)); skill['level'] = rng.choice([0,1,2,256])
            skill['data'].update(league_ban=rng.choice([0,1,2,-1]), auto_limit_count_reduce=rng.choice([-1,0,1]),
                                 skill_type=rng.choice(['Active','Passive']))
            if skill['level'] in (1,2) and rng.random() < .7:
                skill['data']['limit_count'] = [rng.choice([-1,0,1,2,2147483647])] * 2
            state['use_counts'] = {str(case['index']):rng.choice([-2147483648,-1,0,1,2,2147483647])}
            env['requirements'] = rng.choice([[],[[3037,0]],[[3037,1]],[[3037,-1]],[[3037,1],[3037,2]],[[3037,1],[9999,1]]])
            env['inventory'] = rng.choice([{}, {'3037':dict(slot=3,quantity=0)}, {'3037':dict(slot=3,quantity=1)},
                                          {'3037':dict(slot=3,quantity=4294967295),'9999':dict(slot=8,quantity=2)}])
            if rng.random() < .015: case['skill'] = None
            cases.append(case)
        self.compare(cases)
