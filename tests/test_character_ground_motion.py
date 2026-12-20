"""原版步行保持在站立状态内切换，独立检查资源身份、倍率、声音和暂停边界。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_ground_motion_exe import OriginalGroundMotion
from test_character_action_entry import source
from test_pvf import ROOT
PROBE=Path(os.environ.get('GAME_ACTION_ENTRY_PROBE',ROOT/'target/town-review/debug/examples/action_entry_probe.exe'))


def fixture():
    """各资源身份独立，移动资源不能偷用坐下或 Waiting，实际初始等待标志保持输入值。"""
    case=source();case['environment']['motions']['Moving']=dict(body=0x20a4900,compound=None,attack=None);case['environment']['surface']=dict(dungeon_index=0,map_index=0,shadow_type='Normal')
    case['ground_operations']=[['Right','Stopped'],['Right','Stopped'],['Right','Down'],['Stopped','Stopped'],['Stopped','Stopped']]
    return case


class GroundMotionTests(unittest.TestCase):
    """原资源选择本体与真实公共倍率/物理写入链共同比较，不只检查输出动画名称。"""
    def compare(self,cases):
        """每个原步骤保留实际保护等待位、所有移动/物理记录及有序调用。"""
        result=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=60)
        self.assertEqual(result.returncode,0,result.stderr.decode());original=OriginalGroundMotion()
        for at,(case,actual) in enumerate(zip(cases,json.loads(result.stdout))):
            expected=original.run_ground(case)
            if actual!=expected:(ROOT/'artifacts/character-actions/ground-motion-mismatch.json').write_text(json.dumps(dict(source=case,actual=actual,expected=expected),indent=2),encoding='utf-8')
            self.assertEqual(actual,expected,f'case {at}; see ground-motion-mismatch.json')

    def test_original_start_stop_repeated_input_compound_and_missing_resource(self):
        """复合优先、空资源、同主体身份、旧复合身份和暂停都保持原分支。"""
        cases=[]
        for waiting in (False,True):
            for pause in (0,1,2):
                for mode in range(7):
                    case=fixture();case['actor']['waiting']=waiting;case['movement']['pause_kind']=pause
                    if mode==1:case['environment']['motions']['Moving']['compound']=0x20a5500
                    if mode==2:case['environment']['motions']['Waiting']['compound']=0x20a5600
                    if mode==3:case['environment']['motions']['Moving']['body']=None
                    if mode==4:case['environment']['motions']['Waiting']['body']=None
                    if mode==5:case['environment']['motions']['Moving']['body']=case['environment']['motions']['Waiting']['body']
                    if mode==6:case['environment']['compound']=0x20a5700
                    cases.append(case)
        self.compare(cases)

    def test_original_all_terrain_branches_and_movement_rate_input_side_effects(self):
        """地形范围和雪地区域优先级来自原分支；倍率应用后方向改变不能回头重选本帧分支。"""
        cases=[];rng=random.Random(0x4cc235)
        for terrain in range(-1,54):
            for special,area in [(0,0),(1,0),(2,0),(0,50019),(1,50019)]:
                case=fixture();case['environment']['surface']=dict(dungeon_index=terrain,map_index=area,shadow_type=('Normal','Mirror','MoreDarker')[special])
                case['actor']['object_flags']=rng.choice([0,0x11,0x111]);case['environment']['rates']['1']=rng.choice([0,850,1000,1100]);case['rates']=case['environment']['rates']
                case['environment']['input_directions']=rng.choice([['Right','Stopped'],['Stopped','Stopped'],['Left','Down']]);case['input_directions']=case['environment']['input_directions'];cases.append(case)
        self.compare(cases)
