"""HP 基础生命周期与原机器码比较，真实声明从同一 PVF 独立读取。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_hp_exe import OriginalHp
from reference_attributes_exe import OriginalAttributes
from reference_pvf import Archive
from test_pvf import ROOT

PROBE=Path(os.environ.get('GAME_HP_PROBE',ROOT/'target/debug/examples/hp_probe.exe'))
PVF_TOOL=Path(os.environ.get('PVF_TOOL',ROOT/'target/debug/pvf-tool.exe'))


class CharacterHpTests(unittest.TestCase):
    """基础 HP 写入不借用伤害探针或另写一套期待公式。"""
    def probe(self,**data):
        """执行生产公共模块的无窗口入口。"""
        result=subprocess.run([str(PROBE)],input=json.dumps(data).encode(),cwd=ROOT,capture_output=True,timeout=90)
        self.assertEqual(result.returncode,0,result.stderr.decode());return json.loads(result.stdout)

    def test_assign_clamp_death_repeated_assignment_and_sync(self):
        """负值、零、溢出、连续写入、死亡后增加和最大值重复查询均由原全函数核对。"""
        cases=[];rng=random.Random(0x4c3a30)
        for _ in range(500):
            cases.append(dict(state=dict(value=rng.choice([-2147483648,-1,0,1,100,2147483647]),dead=rng.choice([False,True]),synchronization_started_ms=rng.choice([-1,0,71])),
                environment=dict(maximum=[rng.choice([-100,0,1,180,2147483647]) for _ in range(12)]),
                operations=[dict(value=rng.choice([-2147483648,-1,0,1,179,180,181,2147483647]),reset_synchronization=rng.choice([False,True])) for _ in range(6)]))
        actual=self.probe(cases=cases)['cases'];original=OriginalHp()
        for index,(case,trace) in enumerate(zip(cases,actual)):
            self.assertEqual(trace,original.run(case),f'case {index}: {case}')

    def test_scalar_storage_and_maximum_hp_precision(self):
        """覆盖半值、负数、i32 单精度边界及倍率，直接执行原转换和最大 HP getter。"""
        scalars=[-3276.85,-1.55,-0.15,-0.05,0,0.05,0.15,1.55,3276.85,180,68000]
        getters=[(base,multiplier) for base in [-2147483648,-16777217,-1,0,1,179,180,16777217,2147483647] for multiplier in [-1,0,0.1,0.3,1,1.5,2]]
        actual=self.probe(scalars=scalars,getters=getters);original=OriginalHp()
        self.assertEqual(actual['constructed'],dict(value=-1,dead=False,synchronization_started_ms=-1))
        self.assertEqual(actual['scalars'],[original.storage(value) for value in scalars])
        self.assertEqual(actual['getters'],[original.getter(*pair) for pair in getters])

    def test_six_real_initial_declarations_and_hp(self):
        """六职业使用完整原 PVF，保留缺省声明与已求值属性的区别。"""
        archive=Archive((ROOT/'dnf-client/Script.pvf').read_bytes())
        paths=sorted(path for path in archive.by_path if path.startswith('character/') and path.endswith('.chr'))
        result=self.probe(paths=paths)['sources'];self.assertEqual(len(result),6)
        original=OriginalAttributes()
        reset=original.reset_values()
        for entry in result:
            document=json.loads(subprocess.check_output([str(PVF_TOOL),'chr',str(ROOT/'dnf-client/Script.pvf'),entry['path']],cwd=ROOT))
            self.assertEqual(entry['attributes']['declarations'],document['initial']['values'])
            expected=original.initial(document['initial']['values'],paths.index(entry['path']))
            self.assertEqual({tag:value['base'] for tag,value in entry['attributes']['values'].items()},expected,entry['path'])
            self.assertEqual(entry['hp']['value'],document['initial']['values']['[hp max]'])
            self.assertFalse(entry['hp']['dead']);self.assertEqual(entry['hp']['synchronization_started_ms'],-1)
            self.assertEqual({tag:value['base'] for tag,value in entry['reset']['values'].items()},reset)
            self.assertTrue(all(value['multiplier']==1 for value in entry['reset']['values'].values()))
            self.assertEqual(entry['attributes'],entry['reloaded'])

    def test_runtime_recompute_reload_and_reconstruction(self):
        """同一活动角色实测增加上限不治疗、降低上限钳制、重装不复活、重建才初始化。"""
        trace=self.probe(runtime=True)['runtime']
        self.assertEqual([(s['hp']['value'],s['maximum_hp'],s['hp']['dead']) for s in trace],[(180,180,False),(93,360,False),(45,45,False),(45,180,True),(180,180,False)])
        # 4BFD60 传原当前 MP 给 4BF320；后者不钳制，不能把 HP 行为套到 MP。
        self.assertEqual([(s['mp'],s['maximum_mp']) for s in trace],[(140,140),(140,140),(140,70),(140,140),(140,140)])
        self.assertEqual([s['dead_gate'] for s in trace],[False,False,False,True,False])
        self.assertTrue(all(s['move_speed']==850 for s in trace))


if __name__=='__main__':
    unittest.main()
