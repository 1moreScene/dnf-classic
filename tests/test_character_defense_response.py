"""原防御响应完整公共链与职业覆盖比较。"""
import json
import random
import subprocess
import unittest
from reference_defense_response_exe import OriginalDefenseResponse
from test_pvf import ROOT


class CharacterDefenseResponseTests(unittest.TestCase):
    """比较原附加效果调用次序、百分比传递、防御和霸体优先级。"""
    def test_original_defense_chain(self):
        """空槽、非活动、负响应、类型三、职业防御和两个霸体门交错。"""
        rng=random.Random(0x77d060);cases=[]
        for _ in range(384):
            cases.append(dict(protected=rng.random()<.15,armor=bool(rng.getrandbits(1)),state=rng.choice([0,8,21]),
                swordman=dict(guard_damage_percent=rng.choice([None,None,-10,0,50,100,120]),super_armor=[bool(rng.getrandbits(1)) for _ in range(2)]),
                effects=[None if rng.random()<.2 else dict(active=bool(rng.getrandbits(1)),kind=rng.choice([-3,0,1,2,3,4]),addition=rng.randrange(-150,151)) for _ in range(rng.randrange(7))]))
        result=subprocess.run([str(ROOT/'target/debug/examples/defense_response_probe.exe')],input=json.dumps(cases).encode(),capture_output=True,cwd=ROOT,timeout=30)
        self.assertEqual(result.returncode,0,result.stderr.decode());original=OriginalDefenseResponse()
        for index,(case,actual) in enumerate(zip(cases,json.loads(result.stdout))):self.assertEqual(actual,original.run(case),f'case {index}: {case}')


if __name__=='__main__':unittest.main()
