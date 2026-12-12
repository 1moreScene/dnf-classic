"""原公共敌我关系的所有类型/模式分支与活动附加效果覆盖顺序比较。"""
from __future__ import annotations
import itertools
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_relation_exe import OriginalRelation
from test_pvf import ROOT

PROBE=Path(os.environ.get('GAME_RELATION_PROBE',ROOT/'target/town-review/debug/examples/relation_probe.exe'))


class CharacterRelationTests(unittest.TestCase):
    """不把队伍不相同简化为最终敌人；混乱、模式、来源和附加效果都有公共消费位置。"""
    def test_confusion_target_flags_mode6_and_appendage_order(self):
        """缺目标、目标即来源、模式 6 双角色门，以及空/无效/活动效果的顺序覆盖。"""
        cases=[]
        for source,same,confused,flags,mode,char,mode_flag,team in itertools.product((False,True),(False,True),(False,True),(0,0x11,0x111),(0,6),(0,1,2,3),(False,True),(0,1)):
            context=dict(target_present=True,attribute_source_present=source,attribute_source_is_target=same,
                attribute_source_confused=confused,target_flags=flags,mode=mode,attacker_character_present=bool(char&1),
                target_character_present=bool(char&2),mode6_relation_flag=mode_flag,attacker_team=0,target_team=team)
            cases.append(dict(context=context,appendages=[None,dict(active=False,operation=2),dict(active=True,operation=3),dict(active=True,operation=0)]))
        rng=random.Random(0x4fb700)
        for _ in range(500):
            context=dict(target_present=rng.choice([False,True]),attribute_source_present=rng.choice([False,True]),
                attribute_source_is_target=rng.choice([False,True]),attribute_source_confused=rng.choice([False,True]),
                target_flags=rng.choice([0,0x11,0x81,0x111,0x211]),mode=rng.choice([0,3,4,6,7,9]),
                attacker_character_present=rng.choice([False,True]),target_character_present=rng.choice([False,True]),
                mode6_relation_flag=rng.choice([False,True]),attacker_team=rng.randrange(-1,4),target_team=rng.randrange(-1,4))
            appendages=[None if rng.randrange(4)==0 else dict(active=rng.choice([False,True]),operation=rng.randrange(4)) for _ in range(rng.randrange(12))]
            cases.append(dict(context=context,appendages=appendages))
        process=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=30)
        self.assertEqual(process.returncode,0,process.stderr.decode());output=json.loads(process.stdout)
        self.assertEqual(len(output),len(cases));original=OriginalRelation()
        for index,(case,actual) in enumerate(zip(cases,output)):
            expected=original.relation(case)
            if actual!=expected:
                (ROOT/'artifacts/character-actions/relation-failure.json').write_text(json.dumps(dict(case=case,actual=actual,expected=expected),indent=2),encoding='utf-8')
                self.fail(f'case {index}: original relation differs; see artifacts/character-actions/relation-failure.json')
