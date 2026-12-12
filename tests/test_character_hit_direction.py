"""独立原机器码检查命中方向与背击，不能仅以两个角色的站位判断。"""
from __future__ import annotations
import itertools
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_hit_direction_exe import OriginalHitDirection
from test_pvf import ROOT
PROBE=Path(os.environ.get('GAME_HIT_DIRECTION_PROBE',ROOT/'target/town-review/debug/examples/hit_direction_probe.exe'))


class HitDirectionTests(unittest.TestCase):
    """零伤害、武器伤害、命中方向标签和边界运动共同决定原背击资格。"""
    def test_original_direction_all_modes_positions_motion_and_overflow(self):
        """近距离非角色自动方向、150 边界及相同坐标的前后分支均执行原函数。"""
        rng=random.Random(0x4f8b90);cases=[]
        for mode,flags,x,motion,facing,target_facing in itertools.product(range(-1,6),(0,0x11),(-151,-150,-149,0,149,150,151),(-100,0,100),('Left','Right'),('Left','Right')):
            cases.append(dict(direction=dict(hit_direction=mode,attacker_flags=flags,attacker_x=0,target_x=x,attacker_facing=facing,attacker_horizontal_motion=motion),target_facing=target_facing,weapon=False,damage_bits=0x3f800000,absolute=0,bonus=0))
        for _ in range(256):
            cases.append(dict(direction=dict(hit_direction=rng.randrange(-1,6),attacker_flags=rng.choice([0,0x11]),attacker_x=rng.choice([-2147483648,2147483647,0]),target_x=rng.choice([-2147483648,2147483647,0]),attacker_facing=rng.choice(['Left','Right']),attacker_horizontal_motion=rng.choice([-2147483648,2147483647,0])),target_facing=rng.choice(['Left','Right']),weapon=bool(rng.getrandbits(1)),damage_bits=rng.choice([0,0x80000000,0x3f800000,0xbf800000,0x7f800000,0xff800000,0x7fc00000]),absolute=rng.choice([-1,0,1]),bonus=100))
        result=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=30)
        if result.returncode:raise RuntimeError(result.stderr.decode())
        original=OriginalHitDirection()
        for index,(case,actual) in enumerate(zip(cases,json.loads(result.stdout))):self.assertEqual(actual,original.run_direction(case),f'case {index}: {case}')
