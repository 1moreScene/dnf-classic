"""完整原 MP 接收分支、实际写入门及同步字段与公共角色消费者比较。"""
from __future__ import annotations

import copy
import itertools
import json
import os
from pathlib import Path
import subprocess
import unittest
from reference_mp_receive_exe import OriginalMpReceive
from test_character_mp import fixture

ROOT=Path(__file__).resolve().parents[1]
PROBE=Path(os.environ.get('GAME_MP_RECEIVE_PROBE',ROOT/'target/debug/examples'/('mp_receive_probe.exe' if os.name=='nt' else 'mp_receive_probe')))


class MpReceiveTests(unittest.TestCase):
    """接收和请求具有不同门；错误对象标识不得写入其它角色。"""

    def test_original_receiver_assignment_lifecycle_and_identity(self):
        """原 case 0D 读入八字节并写 +418(value,1)，死亡、控制权和上限不影响接收门。"""
        cases=[]
        for controlled,dead,value,active,elapsed,matching in itertools.product(
            [False,True],[False,True],[-2147483648,-1,0,99,100,101,201,2147483647],
            [False,True],[19,20,21],[False,True],
        ):
            case=fixture()
            case['identity']=[65535,32768]
            case['packet']=dict(identity=[65535,32768] if matching else [65535,32769],value=value)
            case['state']['synchronization_started_ms']=777
            case['environment'].update(controlled=controlled,dead=dead,timer_active=active,timer_elapsed_ms=[elapsed],maximum_mp=[50])
            del case['operations']
            cases.append(case)
        native=OriginalMpReceive()
        expected=[native.receive(copy.deepcopy(case)) for case in cases]
        result=subprocess.run([str(PROBE)],input=json.dumps(cases),text=True,capture_output=True,cwd=ROOT,check=True)
        actual=json.loads(result.stdout)
        self.assertEqual(len(actual),len(cases))
        for index,(case,left,right) in enumerate(zip(cases,expected,actual,strict=True)):
            self.assertEqual(left,right,f'case {index}: {case}')
            if not right['handled']:
                self.assertEqual(right['state'],case['state'])
            self.assertFalse(any(v[0] in ['controlled','dead','maximum','actor_elapsed','send'] for v in right['calls']))


if __name__=='__main__':
    unittest.main()
