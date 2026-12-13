"""原接收分支的种子、碰撞归属、六回调、STUCK 与后续效果顺序比较。"""
from __future__ import annotations
import itertools,json,os,random,struct,subprocess,unittest
from pathlib import Path
from reference_hit_receive_exe import OriginalHitReceive
from test_pvf import ROOT
PROBE=Path(os.environ.get('GAME_HIT_RECEIVE_PROBE',ROOT/'target/debug/examples/hit_receive_probe.exe'))


class HitReceiveTests(unittest.TestCase):
    """同时覆盖缺失对象、归属转发、STUCK 和回调修改同一接触框。"""
    def test_original_notification_branch(self):
        """原随机种子按接触坐标形成，不把报文短种子直接当成全局种子。"""
        cases=[];rng=random.Random(0x944608)
        for stuck,present,active,character in itertools.product([False,True],[[False,False],[True,False],[False,True],[True,True]],[False,True],[None,5]):
            for x in [-100.25,0,1.5,16777216]:
                cases.append(dict(packet=dict(attacker=[rng.choice([0,65535]),1],target=[7,65535],contact_x_bits=struct.unpack('<I',struct.pack('<f',x))[0],contact_remaining=[rng.randrange(-32768,32768),2,3,4,5],stuck=stuck,random_seed=rng.choice([0,1,65535])),present=present,owners=[3,4],target_active=active,character=character,deltas=[1,-2,3,-4,5,-6]))
        result=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,cwd=ROOT,timeout=60)
        self.assertEqual(result.returncode,0,result.stderr.decode());actual=json.loads(result.stdout);original=OriginalHitReceive()
        for index,(case,output) in enumerate(zip(cases,actual)):self.assertEqual(output,original.run(case),f'case {index}')


if __name__=='__main__':unittest.main()
