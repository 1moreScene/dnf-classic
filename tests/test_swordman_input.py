"""上挑与公共指令请求共享队列；重复输入、方向和优先级边界直接对照原指令。"""
from __future__ import annotations
import itertools
import json
import os
from pathlib import Path
import subprocess
import unittest
from reference_swordman_input_exe import OriginalSwordmanInput
from test_character_action_control import fixture
from test_pvf import ROOT
PROBE=Path(os.environ.get('GAME_SWORDMAN_INPUT_PROBE',ROOT/'target/town-review/debug/examples/swordman_input_probe.exe'))


class SwordmanInputTests(unittest.TestCase):
    """不以职业组件本身的返回值推导期待结果。"""
    def test_original_upper_slash_input_gates_and_request_priority(self):
        """状态、暂停、控制、职业子状态和输入是否命中分别遍历；公共技能记录故意设为相反值。"""
        cases=[]
        for state,attack,pause,direction,allowed in itertools.product((0,6,7,8,11,12),(-1,46,67,255),(0,1,2),(None,'Left','Right','Stopped'),(False,True)):
            case=fixture();case['control'].update(state=state,pause_kind=pause)
            case.update(attack_state=attack,direction=direction,allowed=allowed);cases.append(case)
        for controlling,enabled,flags,priority,previous in itertools.product((False,True),(False,True),(0x111,0x211),(-1,0,1,2),(0,5,8)):
            case=fixture();case['control']['controlling']=controlling
            case['queue'].update(enabled=enabled,object_flags=flags,pending=dict(state=previous,arguments=[3],priority=priority,sent=True))
            case.update(attack_state=-1,direction='Right',allowed=True);cases.append(case)
        result=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=30)
        self.assertEqual(result.returncode,0,result.stderr.decode());actual=json.loads(result.stdout);self.assertEqual(len(actual),len(cases))
        original=OriginalSwordmanInput()
        for index,(case,value) in enumerate(zip(cases,actual)):
            self.assertEqual(value,original.process_upper(case),f'case {index}: {case}')
