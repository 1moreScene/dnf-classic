"""直接执行原完整公共伤害链，比较返回、暴击、追加记录和外部消费者顺序。"""
from __future__ import annotations
import copy
import itertools
import json
import os
from pathlib import Path
import random
import struct
import subprocess
import unittest
from reference_attack_info_exe import OriginalAttackInfo
from reference_damage_exe import OriginalDamage
from test_pvf import ROOT

PROBE=Path(os.environ.get('GAME_DAMAGE_PROBE',ROOT/'target/town-review/debug/examples/damage_probe.exe'))


def double_bits(value):
    """避免十进制 JSON 解码的最后一位差异，外部双精度接口按实际位模式传输。"""
    return struct.unpack('<Q',struct.pack('<d',value))[0]


def fixture(attack):
    """每项游戏规则显式给出测试值，不把测试数值当作运行时默认配置。"""
    attack=copy.deepcopy(attack);attack.update(damage=123.456,weapon_damage_apply=True)
    attacker=dict(object_flags=0x111,attribute_source_flags=0x111,level=23,weapon_attack=[173.5,193.25],
                  attack_bonus_percent=[0,0],strength=151.75,intelligence=177.125,appendage_damage_addition=0,
                  critical_hit=[0,0],back_critical_hit=[0,0],passive_critical_hit=0,armor_ignore_attack=[17,23],
                  damage_multiplier=1,critical_damage_multiplier=1,attribute_damage_multiplier=1,
                  final_damage_multiplier=1,final_damage_bonus_percent=0,final_damage_addition=0)
    defender=dict(object_flags=0x111,attribute_source_flags=0x111,level=19,elemental_resistance=[11,13,17,19],
                  elemental_resistance_multiplier=1,defense=[521,577],defense_bonus_percent=[0,0],flat_reduction=[0,0],
                  vitality=101.25,spirit=103.75,armor_ignore_defense=[2,3],additional_armor_ignore_defense=[1,2],
                  critical_resistance=0,normal_appendage_multipliers=[1]*23,critical_appendage_multipliers=[1]*23)
    event=dict(mode=0,mode6_level=25,mode7_level=35,elemental_affinity=4,target_rate_categories=[False]*3,
               defense_application_multiplier=1,armor_ignore_attack_multiplier=1,damage_percent=100,seed=1,
               back_attack=False,counter_attack=False,additional_hit_bonus=False,recorded_additional_damage=0,
               hp_damage_addition=None,independent=dict(parent_present=False,independent_source=False,
               source_level=20,parent_level=12,additional_power=0,multiplier=1),defender_has_appendage_6=False,
               attacker_passive_template=0,stage_damage_multiplier=None,double_defense_level_term=False)
    rules=dict(physical_strength_divisor=250,magical_intelligence_divisor=250,strength_addition_divisor=8,intelligence_addition_divisor=9,
               vitality_subtraction_divisor=12,spirit_subtraction_divisor=13,physical_defense_level_coefficient=200,magical_defense_level_coefficient=200,
               base_critical_multiplier=1.5,elemental_base=100,physical_variance_base=4,physical_variance_per_level=0.25,
               magical_variance_base=3,magical_variance_per_level=0.5,disable_variance=False,
               independent_power=[500,3,7,2,11,13,17],pvp_aerial_reduction=0.3,
               pvp_hp_thresholds=[100,80,60,40,20],pvp_hp_reductions=[0.1,0.2,0.3,0.4,0.5])
    target=dict(object_flags=0x111,active=dict(state=0,height=0),character=dict(hp=100,maximum_hp=100))
    environment=dict(source_scaling_bits=[double_bits(1)]*11,target_scaling_bits=[double_bits(1)]*11,
                     live_mode=0,mode_after_callback=None,target=target,target_after_callback=None)
    return dict(input=dict(attack=attack,attacker=attacker,defender=defender,event=event,rules=rules),
                environment=environment,additional_power_bits=double_bits(0))


class CharacterDamageTests(unittest.TestCase):
    """原 EXE 负责所有算术和分支；Python 只装入对象接口及规则，并读取实际输出。"""
    @classmethod
    def setUpClass(cls):
        """原攻击信息缺省由原构造/安装器提供，整链使用独立的原 CPU 映像。"""
        info=OriginalAttackInfo();info.install([]);cls.attack=info.snapshot();cls.original=OriginalDamage()

    def compare(self,cases):
        """同时核对真实接口调用顺序，失败只输出首个用例，防止大量重复诊断淹没证据。"""
        process=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=60)
        self.assertEqual(process.returncode,0,process.stderr.decode());output=json.loads(process.stdout)
        self.assertEqual(len(output),len(cases))
        for index,(case,actual) in enumerate(zip(cases,output)):
            expected=self.original.calculate(case)
            if actual!=expected:
                (ROOT/'artifacts/character-actions/damage-failure.json').write_text(json.dumps(dict(index=index,case=case,actual=actual,expected=expected),indent=2),encoding='utf-8')
                self.fail(f'case {index}: {actual} != {expected}; see artifacts/character-actions/damage-failure.json')

    def test_types_modes_object_flags_and_random_consumption(self):
        """包括未知攻击类型、普通/独立来源、模式等级、无防御、普通和属性角色资料。"""
        cases=[]
        for kind,mode,flags,independent in itertools.product(range(4),(0,4,6,7),(0,0x11,0x21,0x81,0x111),(False,True)):
            case=fixture(self.attack);data=case['input'];data['attack']['attack_type']=kind
            data['attacker']['object_flags']=flags;data['event']['mode']=mode
            data['event']['independent'].update(parent_present=independent,independent_source=independent)
            case['environment']['live_mode']=mode;cases.append(case)
        self.compare(cases)

    def test_elements_rates_appendages_and_late_context(self):
        """验证元素最大值、23 槽普通/暴击倍率、回调后的模式与 HP 以及所有百分比顺序。"""
        cases=[]
        for kind,elements,critical,late in itertools.product(range(3),([], [0], [1,2,3], [0,1,2,3]),(False,True),(False,True)):
            case=fixture(self.attack);data=case['input'];attack=data['attack'];attacker=data['attacker'];defender=data['defender'];event=data['event']
            attack.update(attack_type=kind,elemental_properties=elements,critical_hit=100 if critical else -100,
                          human_damage_rate=83.25,fort_damage_rate=117.75,monster_damage_rate=123.125,damage_rate_percent=111.125)
            attacker.update(damage_multiplier=1.13,attribute_damage_multiplier=0.91,final_damage_multiplier=1.21,
                            final_damage_bonus_percent=17.25,final_damage_addition=-7.75)
            defender.update(normal_appendage_multipliers=[1.001+i*0.0001 for i in range(23)],
                            critical_appendage_multipliers=[0.997+i*0.0001 for i in range(23)])
            event.update(elemental_affinity=1,target_rate_categories=[True]*3,additional_hit_bonus=True,
                         counter_attack=True,hp_damage_addition=13,stage_damage_multiplier=1.07)
            case['environment'].update(live_mode=4 if not late else 0,mode_after_callback=4 if late else 0,
                target_after_callback=dict(object_flags=0x111,active=dict(state=4,height=1),character=dict(hp=40,maximum_hp=100)) if late else None)
            cases.append(case)
        self.compare(cases)

    def test_hp_boundaries_and_integer_precision(self):
        """HP 阈值开闭、空 RTTI、计数溢出与大整数防御都执行原全函数而非辅助公式。"""
        cases=[]
        for hp,height,flags in itertools.product((-1,0,1,19,20,21,39,40,41,59,60,61,79,80,81,99,100,101),(0,1),(0,0x11,0x111)):
            case=fixture(self.attack);case['environment'].update(live_mode=4)
            case['environment']['target']=dict(object_flags=flags,active=dict(state=4,height=height),character=dict(hp=hp,maximum_hp=100))
            cases.append(case)
        for number in (16777215,16777217,2147483647,-2147483648):
            for kind in (0,1):
                case=fixture(self.attack);data=case['input'];data['attack']['attack_type']=kind
                data['attacker']['armor_ignore_attack'][kind]=number;data['defender']['armor_ignore_defense'][kind]=number
                data['defender']['additional_armor_ignore_defense'][kind]=-17;data['event']['defense_application_multiplier']=0.013
                data['event']['armor_ignore_attack_multiplier']=0.0131;cases.append(case)
        self.compare(cases)

    def test_varied_full_chain_inputs(self):
        """以固定种子探索负倍率、百分比、对象类型、规则和真实双精度上下文组合。"""
        cases=[];rng=random.Random(0x9373f0)
        for _ in range(1600):
            case=fixture(self.attack);data=case['input'];attack=data['attack'];attacker=data['attacker'];defender=data['defender'];event=data['event'];rules=data['rules'];env=case['environment']
            attack.update(damage=rng.uniform(-1000,10000),damage_bonus=rng.randrange(-150,200),absolute_damage=rng.randrange(-100,500),
                          attack_type=rng.randrange(4),critical_hit=rng.uniform(-20,120),additional_back_critical_hit=rng.uniform(-10,50),
                          damage_rate_percent=rng.uniform(-10,200),weapon_damage_apply=rng.choice([False,True]),ignore_defense=rng.choice([False,True]),
                          elemental_properties=[i for i in range(4) if rng.choice([False,True])])
            for key in ('object_flags','attribute_source_flags'):
                attacker[key]=rng.choice([0,0x11,0x21,0x81,0x111]);defender[key]=rng.choice([0,0x11,0x111])
            for key in ('strength','intelligence','passive_critical_hit','final_damage_addition'):attacker[key]=rng.uniform(-100,1000)
            for key in ('damage_multiplier','critical_damage_multiplier','attribute_damage_multiplier','final_damage_multiplier'):attacker[key]=rng.uniform(-0.25,2)
            attacker['attack_bonus_percent']=[rng.uniform(-110,150) for _ in range(2)]
            attacker['armor_ignore_attack']=[rng.randrange(-1000,1000) for _ in range(2)]
            defender.update(defense=[rng.randrange(-500,10000) for _ in range(2)],defense_bonus_percent=[rng.randrange(-100,100) for _ in range(2)],
                            elemental_resistance=[rng.randrange(-100,200) for _ in range(4)],critical_resistance=rng.uniform(-10,25))
            for key in ('normal_appendage_multipliers','critical_appendage_multipliers'):defender[key]=[rng.uniform(0.98,1.02) for _ in range(23)]
            event.update(mode=rng.choice([0,4,6,7]),seed=rng.getrandbits(32),elemental_affinity=rng.randrange(5),damage_percent=rng.randrange(-10,200),
                         back_attack=rng.choice([False,True]),counter_attack=rng.choice([False,True]),additional_hit_bonus=rng.choice([False,True]),
                         hp_damage_addition=rng.choice([None,-10,0,13]),stage_damage_multiplier=rng.choice([None,0,0.9,1.333]),
                         target_rate_categories=[rng.choice([False,True]) for _ in range(3)],double_defense_level_term=rng.choice([False,True]))
            event['independent'].update(parent_present=rng.choice([False,True]),independent_source=rng.choice([False,True]),source_level=rng.randrange(-128,128),parent_level=rng.randrange(-128,128))
            rules['disable_variance']=rng.choice([False,True]);case['additional_power_bits']=double_bits(rng.uniform(-100,2000))
            env.update(live_mode=rng.choice([0,4]),mode_after_callback=rng.choice([None,0,4]),
                       source_scaling_bits=[double_bits(rng.uniform(0.5,1.5)) for _ in range(11)],target_scaling_bits=[double_bits(rng.uniform(0.5,1.5)) for _ in range(11)])
            env['target']['active']=rng.choice([None,dict(state=4,height=1),dict(state=0,height=0)])
            env['target']['character']['hp']=rng.randrange(-1,102);cases.append(case)
        self.compare(cases)
