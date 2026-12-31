"""控制端 HP 请求与原整函数比较，覆盖致死立即通知和正值合并门。"""
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_hp_request_exe import OriginalHpRequest
from test_pvf import ROOT

PROBE = Path(os.environ.get("GAME_HP_REQUEST_PROBE", ROOT/"target/debug/examples/hp_request_probe.exe"))


class CharacterHpRequestTests(unittest.TestCase):
    """比较结果、标记和完整通知次序；不以单独编码往返代替原指令。"""
    def test_full_native_request(self):
        """包含大整数浮点比较、失去控制、死亡后重复请求、溢出与连续正值修改。"""
        rng=random.Random(0x4be060);cases=[]
        for _ in range(600):
            cases.append(dict(state=dict(value=rng.choice([-2147483648,-1,0,1,180,2147483647]),dead=rng.choice([False,False,True]),synchronization_started_ms=rng.choice([-1,0,83])),
                environment=dict(maximum=[rng.choice([0,1,180,16777217,2147483647]) for _ in range(18)],controlling=rng.choice([False,True,True]),overkill_eligible=rng.choice([False,True]),now_ms=rng.choice([-1,0,97,2147483647])),
                operations=[dict(value=rng.choice([-2147483648,-1,0,1,100,179,180,181,2147483647]),immediate=rng.choice([False,True])) for _ in range(7)]))
        result=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,cwd=ROOT,timeout=90)
        self.assertEqual(result.returncode,0,result.stderr.decode());actual=json.loads(result.stdout);original=OriginalHpRequest()
        for i,(case,value) in enumerate(zip(cases,actual)):self.assertEqual(value,original.request(case),f'case {i}: {case}')

    def test_delayed_flush_boundary_and_control_gate(self):
        """原 4CBD70 的严格大于边界：一千毫秒不刷新，一千零一毫秒刷新且仍受控制/死亡门限制。"""
        cases=[]
        for controlling,dead in [(True,False),(False,False),(True,True)]:
            cases.append(dict(state=dict(value=180,dead=dead,synchronization_started_ms=-1),environment=dict(maximum=[180],controlling=controlling,overkill_eligible=True,now_ms=0),
                operations=[dict(value=150,immediate=False),dict(value=0,immediate=False,now_ms=1000,flush=True),dict(value=0,immediate=False,now_ms=1001,flush=True)]))
        result=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,cwd=ROOT,timeout=30)
        self.assertEqual(result.returncode,0,result.stderr.decode());values=json.loads(result.stdout)
        self.assertFalse(values[0][1]['accepted']);self.assertEqual(values[0][1]['state']['synchronization_started_ms'],0)
        self.assertTrue(values[0][2]['accepted']);self.assertEqual(values[0][2]['calls'][0],['synchronize',37,501,150,0])
        self.assertEqual(values[0][2]['state']['synchronization_started_ms'],-1)
        for value in values[1:]:self.assertTrue(all(not step['accepted'] for step in value))


if __name__=='__main__':unittest.main()
