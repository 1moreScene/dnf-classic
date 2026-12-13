"""六职业成长、全部基础字段及属性联动的原指令比较；不操作桌面。"""
from __future__ import annotations
import copy
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_attribute_growth_exe import OriginalAttributeGrowth
from reference_attributes_exe import FIELDS
from reference_damage_exe import OriginalDamage
from reference_pvf import Archive
from test_character_damage import fixture
from test_pvf import ROOT

PROBE=Path(os.environ.get('GAME_ATTRIBUTES_PROBE',ROOT/'target/debug/examples/attributes_probe.exe'))
DAMAGE=Path(os.environ.get('GAME_DAMAGE_PROBE',ROOT/'target/debug/examples/damage_probe.exe'))
PVF_TOOL=Path(os.environ.get('PVF_TOOL',ROOT/'target/debug/pvf-tool.exe'))


class CharacterAttributesTests(unittest.TestCase):
    """期待值由同版本原机器码产生；Python 只负责输入布局、来源选择和结果比较。"""
    @classmethod
    def setUpClass(cls):
        """直接读取同一完整 PVF 的六职业声明，声明解析另有独立逐条目回归。"""
        archive=Archive((ROOT/'dnf-client/Script.pvf').read_bytes())
        cls.paths=sorted(p for p in archive.by_path if p.startswith('character/') and p.endswith('.chr'))
        cls.documents={p:json.loads(subprocess.check_output([str(PVF_TOOL),'chr','dnf-client/Script.pvf',p],cwd=ROOT)) for p in cls.paths}
        cls.original=OriginalAttributeGrowth()

    def probe(self,**data):
        """执行实际 Rust 属性与活动角色入口，不在探针中复制成长或派生公式。"""
        result=subprocess.run([str(PROBE)],cwd=ROOT,input=json.dumps(data).encode(),capture_output=True,timeout=90)
        self.assertEqual(result.returncode,0,result.stderr.decode());return json.loads(result.stdout)

    def compare_source(self,source,actual):
        """所有三十六项逐项比较原量化、字段回绕、成长选择和最终换算。"""
        expected=self.original.growth(self.documents[source['path']],source['level'],source['grow_type'],self.paths.index(source['path']))
        self.assertEqual({k:v['base'] for k,v in actual['values'].items()},expected,source)
        self.assertEqual(actual['level'],source['level']);self.assertEqual(actual['grow_type'],source['grow_type'])
        return expected

    def test_six_jobs_all_growtypes_and_level_boundaries(self):
        """覆盖前后十八级、转职零至四和高等级；觉醒声明不会被按名字额外叠加。"""
        sources=[dict(path=p,level=level,grow_type=g) for p in self.paths for level in [1,2,17,18,19,48,60,70,127] for g in range(5)]
        actual=self.probe(sources=sources)['sources']
        for source,result in zip(sources,actual):self.compare_source(source,result)

    def test_all_fields_fractional_signed_and_wrapped_growth(self):
        """对每个字段施加小数、负值和跨短整数边界成长，原记录算术不由 Python 模拟。"""
        scripts=[];documents=[]
        header='[job] `[swordman]` [growtype name] `a` `b` `c` `d` `e` [width] 40 10 [jump speed] 100 '
        for tag,_,width,_ in FIELDS:
            for initial,growth in [(17.25,-0.35),(3275.5,99.75),(214748300,0.5)] if width==4 else [(17.25,-0.35),(3275.5,99.75)]:
                for level,grow_type in [(2,0),(18,1),(19,1),(60,1)]:
                    scripts.append(dict(script=header+f'[initial value] {tag} {initial} [growtype 1] {tag} {growth} [growtype 2] {tag} 1.75',level=level,grow_type=grow_type))
                    documents.append(dict(initial=dict(values={tag:initial}),growtypes={'1':dict(attributes=dict(values={tag:growth})),'2':dict(attributes=dict(values={tag:1.75}))}))
        # 原 912020 预先清零六份记录；缺省成长保留零，不能借用另一个转职。
        scripts.append(dict(script=header+'[initial value] [hp max] 180 [growtype 1] [physical attack] 3.3',level=60,grow_type=4))
        documents.append(dict(initial=dict(values={'[hp max]':180}),growtypes={'1':dict(attributes=dict(values={'[physical attack]':3.3}))}))
        results=self.probe(scripts=scripts)['scripts']
        for source,document,result in zip(scripts,documents,results):
            expected=self.original.growth(document,source['level'],source['grow_type'])
            self.assertEqual({k:v['base'] for k,v in result['values'].items()},expected,source)

    def test_attack_power_and_strength_intelligence_precision(self):
        """面板原全入口比较四维缩放、模式四、百分比和最后取整，数值上下文不等于装备系统实现。"""
        rng=random.Random(0x4bccc0);cases=[]
        for _ in range(500):
            cases.append(dict(attack_type=rng.choice([0,1,2]),mode=rng.choice([0,4]),
                base_attack=rng.choice([-1500,-1,0,1,100,173,16777216]),primary_stat=rng.choice([-1500,-1,0,7,250,999,16777216]),
                stat_divisor=rng.choice([3,250,500]),bonus=rng.choice([-99,0,13,150,16777217]),bonus_divisor=rng.choice([100,250]),
                stat_scaling=rng.choice([0.33,1,1.25]),base_scaling=rng.choice([0.71,1,1.53])))
        actual=self.probe(powers=cases)['powers']
        for index,(case,value) in enumerate(zip(cases,actual)):self.assertEqual(value,self.original.attack_power(case),(index,case))

    def test_production_attribute_consumers_and_damage_dependencies(self):
        """四维与元素属性从真实属性所有者封送到现有公共完整伤害链，再与原 9373F0 比较。"""
        source=dict(path='character/swordman/swordman.chr',level=60,grow_type=1)
        changes=[{},*[{tag:value} for tag in ['[physical attack]','[magical attack]','[physical defense]','[magical defense]'] for value in [-2000,0,250,1000]],*[{tag:90} for tag in ['[fire resistance]','[water resistance]','[dark resistance]','[light resistance]']]]
        results=self.probe(consumers=[dict(source=source,overrides=change) for change in changes])['consumers']
        initial=self.original.growth(self.documents[source['path']],60,1);cases=[]
        for changes,result in zip(changes,results):
            expected=initial|changes
            for tag,key in [('[physical attack]','strength'),('[magical attack]','intelligence')]:self.assertEqual(result['attacker'][key],max(-1500,expected[tag]))
            for tag,key in [('[physical defense]','vitality'),('[magical defense]','spirit')]:self.assertEqual(result['defender'][key],max(-1500,expected[tag]))
            for data in result['damage_inputs']:
                for elements in [[],[0],[1],[2],[3],[0,1,2,3]]:
                    case=fixture(data['attack']);case['input']=copy.deepcopy(data);case['input']['attack']['elemental_properties']=elements;cases.append(case)
        actual=subprocess.run([str(DAMAGE)],input=json.dumps(cases).encode(),capture_output=True,timeout=90)
        self.assertEqual(actual.returncode,0,actual.stderr.decode());actual=json.loads(actual.stdout);original=OriginalDamage()
        for index,(case,value) in enumerate(zip(cases,actual)):self.assertEqual(value,original.calculate(case),index)
        # 每个刺激依次包含物理/魔法/其它攻击，各自六种元素组合；直接检查真实生产结算的因果方向。
        damages=[[v['result']['damage'] for v in actual[i:i+18]] for i in range(0,len(actual),18)]
        self.assertGreater(damages[4][0],damages[0][0]);self.assertEqual(damages[4][6],damages[0][6])
        self.assertGreater(damages[8][6],damages[0][6]);self.assertEqual(damages[8][0],damages[0][0])
        self.assertLess(damages[12][0],damages[0][0]);self.assertEqual(damages[12][6],damages[0][6])
        self.assertLess(damages[16][6],damages[0][6]);self.assertEqual(damages[16][0],damages[0][0])

    def test_runtime_recalculation_and_construction(self):
        """等级改变不治疗；初次构造使用新上限，四维修改也实际进入伤害封送。"""
        trace=self.probe(runtime=True)['runtime'];grown=self.original.growth(self.documents['character/swordman/swordman.chr'],60,1)
        self.assertEqual([r['level'] for r in trace],[1,60,60,1,60])
        self.assertEqual([r['hp']['value'] for r in trace],[93,93,93,93,grown['[hp max]']])
        self.assertEqual(trace[1]['maximum_mp'],grown['[mp max]'])
        self.assertEqual(trace[4]['mp']['value'],grown['[mp max]'])
        self.assertEqual([trace[2]['attacker'][k] for k in ['strength','intelligence']],[999,777])
        self.assertEqual([trace[2]['defender'][k] for k in ['vitality','spirit']],[888,666])
        self.assertEqual(trace[2]['move_speed'],1200);self.assertEqual(trace[1]['recovery'],grown['[hit recovery]'])
        self.assertEqual(trace[3]['move_speed'],850)

    def test_invalid_level_and_growtype_rejected(self):
        """无效角色资料明确失败，不回退到一级或另一转职。"""
        for level,grow_type in [(0,0),(-1,0),(60,5)]:
            data=dict(sources=[dict(path=self.paths[0],level=level,grow_type=grow_type)])
            result=subprocess.run([str(PROBE)],input=json.dumps(data).encode(),capture_output=True,timeout=90)
            self.assertNotEqual(result.returncode,0)


if __name__=='__main__':unittest.main()
