"""原命中历史全函数、原哈希容器与跨归属/攻击重置生命周期比较。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_hit_history_exe import OriginalHitHistory
from test_pvf import ROOT

PROBE=Path(os.environ.get('GAME_HIT_HISTORY_PROBE',ROOT/'target/town-review/debug/examples/hit_history_probe.exe'))


class CharacterHitHistoryTests(unittest.TestCase):
    """普通历史、直接目标时钟与攻击重置不混用一个所有者容器。"""
    def compare(self,cases):
        """比较每个操作后原实际容器内容，包含从属目标的双身份记录。"""
        process=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=30)
        self.assertEqual(process.returncode,0,process.stderr.decode());output=json.loads(process.stdout)
        self.assertEqual(len(output),len(cases));original=OriginalHitHistory()
        for index,(case,actual) in enumerate(zip(cases,output)):
            expected=original.run(case)
            if expected!=actual:
                (ROOT/'artifacts/character-actions/hit-history-failure.json').write_text(json.dumps(dict(case=case,actual=actual,expected=expected),indent=2),encoding='utf-8')
                self.fail(f'case {index}: original history differs; see artifacts/character-actions/hit-history-failure.json')

    def test_owner_delegation_repeat_threshold_and_attack_reset(self):
        """1000ms 包含边界、时钟回绕、缺失时间记录与只清当前本体容器均执行原函数。"""
        cases=[]
        for initial in (0,1,2147483640,-2147483648):
            for elapsed in (0,999,1000,1001,2147483647,-1):
                now=((initial+elapsed+2147483648)&0xffffffff)-2147483648
                operations=[dict(kind='contains',attacker=1,target=None),dict(kind='record',attacker=1,target=None),
                    dict(kind='repeat',attacker=1,target=3,already_hit=True,now_ms=initial),
                    dict(kind='record',attacker=1,target=3),dict(kind='contains',attacker=0,target=2),
                    dict(kind='contains',attacker=1,target=3),dict(kind='repeat',attacker=1,target=3,already_hit=False,now_ms=initial),
                    dict(kind='repeat',attacker=1,target=3,already_hit=True,now_ms=now),dict(kind='reset',object=0),
                    dict(kind='contains',attacker=1,target=2),dict(kind='reset',object=1)]
                cases.append(dict(owners={0:0,1:0,2:2,3:2},operations=operations))
        self.compare(cases)

    def test_many_targets_owner_chains_hash_growth_and_repeated_installs(self):
        """原哈希容器真实增长、清空与再插入，结果与 Rust 容器的布局无关。"""
        cases=[];rng=random.Random(0x4fec90)
        for _ in range(36):
            owners={identity:rng.randrange(identity+1) for identity in range(12)};operations=[];now=0
            for _ in range(140):
                now=((now+rng.choice([1,999,1000,1001,2147483647])+2147483648)&0xffffffff)-2147483648
                kind=rng.choice(['contains','record','repeat','repeat','reset']);attacker=rng.randrange(12);target=rng.randrange(12)
                if kind=='reset':operation=dict(kind=kind,object=attacker)
                elif kind=='repeat':operation=dict(kind=kind,attacker=attacker,target=target,already_hit=rng.choice([False,True]),now_ms=now)
                else:operation=dict(kind=kind,attacker=attacker,target=target)
                operations.append(operation)
            cases.append(dict(owners=owners,operations=operations))
        self.compare(cases)
