"""原控制端请求与接收端实际 MP 写入全函数、保护时钟和通知顺序比较。"""
from __future__ import annotations
import itertools
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_mp_exe import OriginalMp
from test_pvf import ROOT

PROBE=Path(os.environ.get('GAME_MP_PROBE',ROOT/'target/town-review/debug/examples/mp_probe.exe'))


def fixture():
    """显式提供原对象值与外部时钟，不用测试常量作为运行游戏的 MP 默认属性。"""
    return dict(state=dict(value=100,synchronization_started_ms=-1,decrease_block_limit_ms=20),
                environment=dict(controlled=True,dead=False,maximum_mp=[200],timer_active=False,timer_elapsed_ms=[0],actor_elapsed_ms=17,timer_active_after_send=None),operations=[])


class CharacterMpTests(unittest.TestCase):
    """本地请求与远程写入的不同门和取值范围保留在公共层，不由技能分别实现。"""
    def compare(self,cases):
        """逐步核对原实际保护字段、同步标记、时钟读取和真实发包参数检查轨迹。"""
        process=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=60)
        self.assertEqual(process.returncode,0,process.stderr.decode());output=json.loads(process.stdout)
        self.assertEqual(len(output),len(cases));original=OriginalMp()
        for index,(case,actual) in enumerate(zip(cases,output)):
            expected=original.run(case)
            if actual!=expected:
                (ROOT/'artifacts/character-actions/mp-failure.json').write_text(json.dumps(dict(case=case,actual=actual,expected=expected),indent=2),encoding='utf-8')
                self.fail(f'case {index}: original MP differs; see artifacts/character-actions/mp-failure.json')

    def test_request_gates_clamping_timer_boundary_and_direct_assign(self):
        """请求先比较原值再钳制；边界等于限制时允许减少，直接写入不执行请求端钳制。"""
        cases=[]
        for controlled,dead,value,immediate,active,elapsed in itertools.product((False,True),(False,True),(-2147483648,-1,0,99,100,200,201,2147483647),(False,True),(False,True),(19,20,21)):
            case=fixture();case['environment'].update(controlled=controlled,dead=dead,timer_active=active,timer_elapsed_ms=[elapsed])
            case['operations']=[dict(kind='request',value=value,immediate=immediate),dict(kind='assign',value=value,reset_synchronization=True)]
            cases.append(case)
        self.compare(cases)

    def test_sequential_changes_repeated_reads_and_send_before_assignment(self):
        """同步起点只保存首次修改，最大值与计时器按原位置重复读取，通知后再执行实际写入门。"""
        cases=[];rng=random.Random(0x4bec30)
        for _ in range(700):
            case=fixture();case['state'].update(value=rng.randrange(-1000,1001),synchronization_started_ms=rng.choice([-1,0,1,2147483647,-2147483648]),decrease_block_limit_ms=rng.randrange(-20,100))
            case['environment'].update(controlled=rng.choice([False,True]),dead=rng.choice([False,True]),maximum_mp=[rng.randrange(-20,200) for _ in range(12)],
                timer_active=rng.choice([False,True]),timer_elapsed_ms=[rng.randrange(-100,200) for _ in range(12)],actor_elapsed_ms=rng.randrange(-2147483648,2147483648),
                timer_active_after_send=rng.choice([None,False,True]))
            for _ in range(6):
                value=rng.choice([-2147483648,2147483647,rng.randrange(-300,300)])
                if rng.choice([False,True]):case['operations'].append(dict(kind='request',value=value,immediate=rng.choice([False,True])))
                else:case['operations'].append(dict(kind='assign',value=value,reset_synchronization=rng.choice([False,True])))
            cases.append(case)
        self.compare(cases)

    def test_delayed_flush_native_block_boundary_control_death_and_wrap(self):
        """执行原 4CC05C..4CC0A0，等于一千毫秒不发送，失败请求保留原待同步起点。"""
        cases=[]
        for controlled,dead,started in itertools.product((False,True),(False,True),(-1,0,17,2147483000,-2147483648)):
            case=fixture();case['environment'].update(controlled=controlled,dead=dead)
            case['state']['synchronization_started_ms']=started
            times=[started+999,started+1000,started+1001]
            case['operations']=[dict(kind='flush',now_ms=(time+2147483648)%4294967296-2147483648) for time in times]
            cases.append(case)
        # 连续修改不能推迟首次同步起点；发送完成后不会无修改重复发送。
        case=fixture();case['environment']['actor_elapsed_ms']=17
        case['operations']=[dict(kind='request',value=101,immediate=False),
                            dict(kind='flush',now_ms=1017),
                            dict(kind='request',value=102,immediate=False),
                            dict(kind='flush',now_ms=1018),dict(kind='flush',now_ms=9999)]
        cases.append(case)
        self.compare(cases)
