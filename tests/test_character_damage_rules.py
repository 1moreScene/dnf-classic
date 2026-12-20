"""规则来源、完整有序声明、原槽位写入及重复/短表边界比较。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import random
import re
import subprocess
import unittest
from reference_damage_rules_exe import OriginalDamageRules
from reference_pvf import Archive
from test_character_attack_info import f32_tree,source_tokens
from test_pvf import ROOT

PROBE=Path(os.environ.get('GAME_DAMAGE_RULES_PROBE',ROOT/'target/town-review/debug/examples/damage_rules_probe.exe'))
FORMULA_KEYS=['physical_strength_divisor','strength_addition_divisor','physical_defense_level_coefficient','vitality_subtraction_divisor',
              'physical_variance_base','physical_variance_per_level','magical_intelligence_divisor','intelligence_addition_divisor',
              'magical_defense_level_coefficient','spirit_subtraction_divisor','magical_variance_base','magical_variance_per_level','elemental_base']


def parameter_tokens(raw):
    """语言表引用是单个词元，不能将其表号和键名中的数字当作多个数值。"""
    return [word for word in re.findall(r'//[^\r\n]*|`[^`]*`|<\d+::[^>]*>|\[[^\]\r\n]*\]|[-+]?(?:0[xX][0-9A-Fa-f]+|(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][-+]?\d+)?)',raw.decode('cp949')) if not word.startswith('//')]


class CharacterDamageRuleTests(unittest.TestCase):
    """不使用 Rust 安装顺序生成期待值；原槽位地址由完整机器码分支决定。"""
    @classmethod
    def setUpClass(cls):
        """复用固定原映像和双保护值池，所有用例在私有对象里运行。"""
        cls.original=OriginalDamageRules()

    def run_probe(self,cases):
        """批量解析并安装独立声明，错误由调用者单独验证。"""
        result=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=30)
        self.assertEqual(result.returncode,0,result.stderr.decode());return json.loads(result.stdout)

    def compare(self,formula,pvp):
        """逐位比较浮点槽位，重复声明覆盖仍由原写入器和原循环处理。"""
        body='\n'.join('[damage fomula constant] '+' '.join(map(str,values)) for values in formula)
        body+='\n'+'\n'.join('[pvp defense bonus] '+' '.join(map(str,values)) for values in pvp)
        actual=self.run_probe([dict(parameters=list(body.encode()),creature=[10])])[0]['rules']
        expected=self.original.parameters(formula,pvp)
        for key,value in zip(FORMULA_KEYS,expected['formula']):self.assertEqual(f32_tree(actual[key]),f32_tree(value),key)
        for key in ('pvp_aerial_reduction','pvp_hp_thresholds','pvp_hp_reductions'):self.assertEqual(f32_tree(actual[key]),f32_tree(expected[key]),key)

    def test_source_documents_and_native_global_slots(self):
        """完整读入原 ETC 与 CRE，保留正文所有标签和语言表引用，公式按原消费者安装。"""
        actual=self.run_probe([dict(archive=str(ROOT/'dnf-client/Script.pvf'))])[0]
        archive=Archive.open(ROOT/'dnf-client/Script.pvf');tokens=source_tokens(archive.read('etc/etcparameter.etc'))
        for key,path in [('parameters','etc/etcparameter.etc'),('creature','creature/common/creaturecommon.cre')]:
            source=parameter_tokens(archive.read(path));declarations=actual[key]['declarations']
            tags=[value for value in source if value.startswith('[')]
            self.assertEqual([value['tag'] for value in declarations],tags)
            self.assertEqual(sum(1+len(value['values']) for value in declarations),len(source))
        self.compare([[float(value) for value in tokens[tokens.index('[damage fomula constant]')+1:tokens.index('[damage fomula constant]')+20]]],
                     [[float(value) for value in tokens[tokens.index('[pvp defense bonus]')+1:tokens.index('[/pvp defense bonus]')]]])
        creature=source_tokens(archive.read('creature/common/creaturecommon.cre'))
        self.assertEqual(actual['rules']['independent_power'],creature[creature.index('[damage]')+1:creature.index('[/damage]')])

    def test_ordered_overrides_partial_tables_and_ignored_tail(self):
        """短声明保留原未覆盖槽位，超过五组后原读取器只读整数；公式重复整体覆盖。"""
        rng=random.Random(0x44c03f)
        for _ in range(24):
            formula=[[rng.uniform(-1000,1000) for _ in range(19)] for _ in range(2)]
            pvp=[[0.15,15,9,80,0.1,60,0.2,40,0.3,20,0.4,10,0.5],
                 [0.17,3,4]+[value for index in range(rng.randrange(6)) for value in [95-index*13,0.07*index]]]
            self.compare(formula,pvp)
        self.compare([[float(index+1) for index in range(19)]],[[0.15,15,9]+[value for index in range(5) for value in [90-index*10,0.1*index]]+[7,8,9]])

    def test_unknown_tags_and_incomplete_formula_are_diagnostics(self):
        """禁止大小写归一化或补常量掩盖未解析/损坏的声明。"""
        for body in ('[damage formula constant] 1','[Damage fomula constant] 1','[damage fomula constant] 1 2','[unknown] 3'):
            result=subprocess.run([str(PROBE)],input=json.dumps([dict(parameters=list(body.encode()),creature=[])]).encode(),capture_output=True,timeout=5)
            self.assertNotEqual(result.returncode,0,body)

    def test_incomplete_equalization_is_rejected(self):
        """普通公式可独立读取，出现平衡声明时必须有完整行、基准等级和技能倍率。"""
        base='[damage fomula constant] '+'1 '*19
        rate='[PVP skill damage equalization rate] 0.75'
        for tail in (rate,'[PVP equalization] '+'1 '*13+'[/PVP equalization]',
                     '[PVP equalization] 1 2 [/PVP equalization] '+rate,
                     '[PVP equalization] '+'2 '*13+'[/PVP equalization] '+rate):
            result=subprocess.run([str(PROBE)],input=json.dumps([
                dict(parameters=list((base+tail).encode()),creature=[10])]).encode(),capture_output=True,timeout=5)
            self.assertNotEqual(result.returncode,0,tail)
            self.assertIn(b'PVP',result.stderr)
