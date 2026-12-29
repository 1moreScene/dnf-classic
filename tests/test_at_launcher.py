"""远古粒子炮原程序、双席实包、触控及宽屏绘制回归。"""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import unittest
import tempfile

ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'tools'))
from at_launcher_evidence import collect
from at_launcher_frames import verify


def rust(crate, filters, **env):
    """显式验证命中用例数，已有 Cargo 测试产物可直接复跑。"""
    exe=os.environ.get('DNF_AT_LAUNCHER_'+crate.upper()+'_TEST')
    cmd=[exe] if exe else ['cargo','test','--offline','-p','dnf-'+crate,'--lib','--']
    result=subprocess.run(cmd+['--test-threads=1',*filters],cwd=ROOT,text=True,
                          env={**os.environ,**env},stdout=subprocess.PIPE,stderr=subprocess.STDOUT)
    if result.returncode or not re.search(r'test result: ok\. [1-9]\d* passed;',result.stdout):
        raise AssertionError(result.stdout)
    return result.stdout


class AncientTrigger(unittest.TestCase):
    """以固定客户端和正式角色接口验证技能 97。"""

    def test_original(self):
        """同版原脚本、可执行文件、服务器转发原文和执行样本均需与冻结证据相同。"""
        original=json.loads((ROOT/'docs/pvf-script/evidence/at_launcher.json').read_text())
        self.assertEqual(original,json.loads(json.dumps(collect())))
        self.assertEqual(set(original['boxes']),{'appear','sub','main'})
        self.assertTrue(all(sum(map(len,frames))==1 for frames in original['boxes'].values()))
        self.assertEqual(sum(original['aic']['jobs'].values()),202)
        female={row[0]:row[4] for row in original['aic']['matches'] if row[2]==5}
        self.assertEqual(len(female),8)
        for obj,profile in female.items():
            self.assertNotIn(97,[i for pairs in profile.values() for i,_ in pairs],obj)
        self.assertEqual([i for i,d in female.items() if [75,1] in d['quick skill']],[25619,25620,25621])
        for right in [0,1]:
            self.assertEqual([offset for d,_,_,_,offset in original['camera'] if d==right],
                             [(1 if right else -1)*x for x in [50,50,150,250,250,250,400,400]])
        for stage, categories, calls in original["dragon"]:
            self.assertEqual(calls, [
                ["0x4ae1f0", "0x3f0", "0x8ac"],
                ["0x5151a0", "0x3f0", "0x8ac"]
            ] if stage == 5 and 10 in categories else [])
        self.assertEqual(len(original['arms']),72)
        offsets=original['body_offsets']
        for i,frame,x,y in original['arms']:
            scale=0.5 if frame==8 else 1 if 9<=frame<=13 else 0
            self.assertEqual([x,y],[offsets[i*2+k]+int(offsets[16+i*2+k]*scale) for k in (0,1)])
        for case in original['samples']:
            duration,count,limit=case['inputs']
            self.assertEqual(len(case['reset']),count-1)
            self.assertEqual(case['effects'],[[(i*limit+2)//3,i,0] for i in [1,2,3]])
            self.assertEqual(case['final'],400+(duration//count)*(count-1)+200)

    def test_controls(self):
        """控制者与观察者使用各自的角色时钟，比较阶段、计数及打断清理。"""
        report=rust('game',['jobs::at_gunner::at_launcher::tests::','at_launcher_controller_and_target'])
        for name in ('seats_and_skill_columns','interrupted_or_room_change','additional_data','pvp_damage_and_sub_pull','at_launcher_controller_and_target'):
            self.assertIn(name+' ... ok',report)

    def test_wide(self):
        """比较局部绘制和完整绘制。所有截图均按实际宽度读 PNG 头。"""
        with tempfile.TemporaryDirectory() as path:
            result=rust('client',['at_launcher_party_render','at_launcher_touch_repeat','at_launcher_apc_delivery'],
                        DNF_AT_LAUNCHER_FRAMES=path)
            for name in ('at_launcher_party_render','at_launcher_touch_repeat','at_launcher_apc_delivery'):
                self.assertIn(name+' ... ok',result)
            self.assertEqual(verify(Path(path))['frames'],64)


if __name__=='__main__':
    unittest.main()
