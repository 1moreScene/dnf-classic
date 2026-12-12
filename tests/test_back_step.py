"""公共后跳指令、失败、优先级及真实原参数比较。"""
import copy
import itertools
import json
import os
from pathlib import Path
import subprocess
import unittest
from reference_back_step_exe import OriginalBackStep
from test_character_action_control import fixture
from test_pvf import ROOT

PROBE=Path(os.environ.get('GAME_BACK_STEP_PROBE',ROOT/'target/debug/examples/back_step_probe.exe'))


class BackStepTests(unittest.TestCase):
    """覆盖原块和已有队列，不只检查新增动作存在。"""
    def test_native_state_gates_failure_and_request_priority(self):
        """全部公共状态、暂停、控制、匹配失败、消耗失败及参数边界逐项比较原指令。"""
        original=OriginalBackStep();cases=[]
        for state,pause,controlled,direction,allowed in itertools.product([0,6,7,8,11,12],range(3),[False,True],[None,'Left','Right'],[False,True]):
            source=fixture();source['control'].update(state=state,pause_kind=pause,controlling=controlled)
            cases.append(dict(control=source['control'],queue=source['queue'],direction=direction,allowed=allowed,power=200))
        for power,enabled,priority in itertools.product([-2147483648,0,1,200,2147483647],[False,True],[0,1,2]):
            case=copy.deepcopy(cases[0]);case['control'].update(state=11,pause_kind=0,controlling=True);case.update(direction='Left',allowed=True,power=power)
            case['queue'].update(enabled=enabled,pending=dict(state=8,arguments=[2,46],priority=priority,sent=True));cases.append(case)
        result=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=30)
        self.assertEqual(result.returncode,0,result.stderr.decode('utf-8'))
        actual=json.loads(result.stdout)
        for index,(source,observed) in enumerate(zip(cases,actual)):
            self.assertEqual(observed,original.process_back_step(source),f'case {index}: {source}')
