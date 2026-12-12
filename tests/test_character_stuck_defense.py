"""独立原机器码核对目标属性、PvP 累计、背击和怪物加成的完整公共修正。"""
from __future__ import annotations
import itertools
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_stuck_defense_exe import OriginalStuckDefense
from test_character_damage_motion import source
from test_pvf import ROOT
PROBE=Path(os.environ.get('GAME_STUCK_DEFENSE_PROBE',ROOT/'target/town-review/debug/examples/stuck_defense_probe.exe'))


class StuckDefenseTests(unittest.TestCase):
    """点数先单精度、整数截断、角色与怪物双重上下文和最后保留精度的整数追加。"""
    def test_original_full_target_modifier_attributes_back_and_monster(self):
        """组合来源独立生成，期待值只来自原全函数及真实数值/方向辅助函数。"""
        rng=random.Random(0x4bd0e0);cases=[]
        for character,flags,attacker,kind,mode in itertools.product((False,True),(0,0x11,0x211),(0,0x11),(0,1,-1),(None,0,4)):
            case=source();case.pop('operations');case.update(character=character,target_flags=flags,points=rng.choice([-2147483648,-1000,-1,0,1,1000,16777217,2147483647]),multiplier=rng.choice([-1.125,0,.1,1,1.333,1000]),back_bonus=rng.choice([-16777217,-.1,0,.1,16777217]),attack_type=kind,monster_bonuses=[rng.choice([-2147483648,-1,0,1,16777217,2147483647]) for _ in range(2)],context=dict(mode=mode,mode_override=rng.choice([0,1,2])),direction=dict(hit_direction=rng.randrange(5),attacker_flags=attacker,attacker_x=rng.randrange(-151,152),target_x=rng.randrange(-151,152),attacker_facing=rng.choice(['Left','Right']),attacker_horizontal_motion=rng.choice([-100,0,100])),target_facing=rng.choice(['Left','Right']),weapon=bool(rng.getrandbits(1)),damage_bits=rng.choice([0,0x3f800000,0xbf800000,0x7fc00000]),absolute=rng.choice([-1,0,1]));case['state']['weighted_time_ms']=[rng.uniform(-1e5,1e5),0];cases.append(case)
        result=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=60)
        self.assertEqual(result.returncode,0,result.stderr.decode());original=OriginalStuckDefense()
        for index,(case,actual) in enumerate(zip(cases,json.loads(result.stdout))):
            expected=original.run_defense(case)
            self.assertEqual(actual,expected,f'case {index}: {case}')
