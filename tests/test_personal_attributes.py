"""直接比较原面板数值消费者，角色值覆盖只存在于显式探针输入，不修改真实存档。"""
import json
import random
import subprocess
import unittest
from pathlib import Path
from reference_personal_attributes_exe import OriginalPersonalAttributes
from reference_pvf import Archive

ROOT=Path(__file__).resolve().parents[1]
PROBE=ROOT/'target/game-ui/debug/examples/personal_attributes.exe'


class PersonalAttributes(unittest.TestCase):
    """期待值由原 A07430 生成，检查遗漏项与单位精度，不在 Python 复制生产格式分支。"""
    @classmethod
    def setUpClass(cls):
        """只构建个人属性探针，规则除数从同一 PVF 读取。"""
        subprocess.run(['cargo','build','-q','-p','dnf-client','--example','personal_attributes','--locked','--target-dir','target/game-ui'],cwd=ROOT,check=True)
        import re
        text=Archive.open(ROOT/'dnf-client/Script.pvf').read('etc/etcparameter.etc').decode('cp949')
        block=re.search(r'\[damage fomula constant\](.*?)(?=\[|$)',text,re.S)[1]
        values=[float(value) for value in re.findall(r'-?\d+(?:\.\d+)?',block)]
        cls.divisors=[values[0],values[6]]
        cls.defense_coefficients=[values[2],values[8]]

    def probe(self,cases):
        """一行一角色，经实际公共 getter 和本地中文词条生成结果。"""
        result=subprocess.run([str(PROBE)],cwd=ROOT,input=''.join(json.dumps(case)+'\n' for case in cases),capture_output=True,text=True,encoding='utf-8',timeout=60)
        self.assertEqual(result.returncode,0,result.stderr)
        return [json.loads(line) for line in result.stdout.splitlines()]

    def test_thirty_value_consumers_and_nonzero_negative_units(self):
        """各等级的真实 CHR 基值与原 getter 比较，并覆盖速度倍率、恢复、暴击和命中正负值。"""
        rng=random.Random(60030)
        cases=[dict(level=level) for level in [1,2,18,19,60,100]]
        for _ in range(36):
            cases.append(dict(level=1,bases={
                '[hp regen speed]':rng.randrange(-30,1000),'[mp regen speed]':rng.randrange(-30,1000),
                '[stuck resistance]':rng.randrange(-100,100),'[fire resistance]':rng.randrange(-100,100),
                '[water resistance]':rng.randrange(-100,100),'[dark resistance]':rng.randrange(-100,100),'[light resistance]':rng.randrange(-100,100),
                '[hit recovery]':rng.randrange(0,3000)},
                multipliers={tag:rng.choice([0.5,0.85,1.0,1.25,1.5]) for tag in ['[attack speed]','[cast speed]','[move speed]']},
                critical_hit=[rng.uniform(-12,25),rng.uniform(-12,25)],hit_rate=rng.uniform(-10,10),weapon_attack=[rng.randrange(0,100),rng.randrange(0,100)]))
        native=OriginalPersonalAttributes()
        for case,actual in zip(cases,self.probe(cases),strict=True):
            source=dict(actual['attributes']);source.update({key:case[key] for key in ['multipliers','critical_hit','hit_rate','weapon_attack'] if key in case})
            if 'weapon_attack' not in case:source['weapon_attack']=[value['base'] for value in actual['attributes']['weapon_attack']]
            expected=native.values(source,self.divisors)
            self.assertEqual(actual['values'][2:],expected[2:],case)
            self.assertEqual(len(actual['descriptions']),30)
            self.assertTrue(all(actual['descriptions']))
            self.assertTrue(all('%d' not in text and '%3.1f' not in text and '%%' not in text for text in actual['descriptions']))

    def test_description_signs_and_every_real_attribute(self):
        """相同属性的数值和说明同步切换正负号，角色四维、抗性及每分钟恢复都来自所属 getter。"""
        positive,negative=self.probe([dict(critical_hit=[2.5,3.5],hit_rate=5.0,multipliers={'[move speed]':1.5}),dict(critical_hit=[-2.5,-3.5],hit_rate=-5.0,multipliers={'[move speed]':0.5},bases={'[stuck resistance]':-10,'[hp regen speed]':100,'[mp regen speed]':20})])
        self.assertIn('更高',positive['descriptions'][10]);self.assertIn('更低',negative['descriptions'][10])
        self.assertIn('更快',positive['descriptions'][14]);self.assertIn('更慢',negative['descriptions'][14])
        self.assertIn('失败几率减少',positive['descriptions'][16]);self.assertIn('失败几率增加',negative['descriptions'][16])
        self.assertIn('躲避几率减少',negative['descriptions'][17])
        self.assertEqual(negative['descriptions'][18],'每分钟恢复60的HP')
        self.assertEqual(negative['descriptions'][19],'每分钟恢复60的MP')

    def test_nonzero_panel_defense_uses_native_reduction_and_rounding(self):
        """非零及负防御经原 936960 → 4BBFE0 比较，不能把空装备零值比较冒充完整公式。"""
        from test_character_defense import OriginalDefense,fixture
        original=OriginalDefense();panel=OriginalPersonalAttributes()
        cases=[dict(level=level,equipment_defense=[amount,amount+10]) for level in [1,9,10,60] for amount in [-1500,-1,0,100,12345,1000000]]
        for case,actual in zip(cases,self.probe(cases),strict=True):
            for kind in range(2):
                context=fixture();context.update(mode=0,defender_level=case['level'],attack_type=kind,
                    physical_defense=case['equipment_defense'][0],magical_defense=case['equipment_defense'][1],
                    physical_level_coefficient=self.defense_coefficients[0],magical_level_coefficient=self.defense_coefficients[1])
                expected=panel.panel_defense(case['level'],kind,original.defense(context),self.defense_coefficients[kind])
                self.assertEqual(int(actual['values'][8+kind]),expected,case)


if __name__=='__main__':unittest.main()
