"""只读核对同版枪手共用技能与职业初始授予，逐次执行防具精通原指令。"""
import json
import os
import re
import subprocess
import sys
import unittest
from pathlib import Path

from reference_mastery_exe import OriginalMastery

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from equipment_fields_evidence import fields
from gunner_common_evidence import Archive, original_pvf, registry
from at_ranger_sonic_evidence import mode


def clauses(raw, tag):
    """读取原 CHR 的技能对，忽略数值之间的排版空白。"""
    numbers = [int(s) for s in raw.split(f'[{tag}]', 1)[1].split(f'[/{tag}]', 1)[0].split()]
    return dict(zip(numbers[::2],numbers[1::2],strict=True))


class Shared(unittest.TestCase):
    """隔离 EXE 的武器、等级和受体调用测试另见 test_gunner_ranger.py。"""

    @classmethod
    def setUpClass(cls):
        """所有路径均从本版 LST 查取，按各职业分别建立字典。"""
        cls.pvf = original_pvf()
        cls.live = Archive.open(ROOT / 'dnf-client/Script.pvf')
        cls.tables = {job: {r['id']:r['path'] for r in registry(cls.pvf, f'skill/{name}skill.lst')}
                      for job,name in ((5,'atgunner'),(2,'gunner'))}

    def test_skills(self):
        """同名技能独立读表，女 5 冷却差异不能被男枪数值覆盖。"""
        for skill in (5,11,20,22,23,24,32,55,60):
            f,m = [self.tables[job][skill] for job in (5,2)]
            for path in (f,m):
                self.assertEqual(self.pvf.read(path),self.live.read(path),path)
            female,male = self.live.read(f),self.live.read(m)
            for stage in ('dungeon','pvp'):
                x,y=mode(female,stage),mode(male,stage)
                if skill==5 and stage=='dungeon':
                    self.assertEqual(x.pop('cool time'),[7200]*2)
                    self.assertEqual(y.pop('cool time'),[8000]*2)
                self.assertEqual(x,y,(skill,stage))
            if skill==5:
                self.assertEqual(female.count(b'7200'), 2)
                self.assertEqual(female.replace(b'7200', b'8000'), male)
            elif skill==32:
                self.assertEqual(female.count(b'<12::triple_clutch2_'), 5)
                self.assertEqual(female.replace(b'<12::triple_clutch2_', b'<12::triple_clutch_'), male)
            else:
                self.assertEqual(female,male,skill)
        path='character/gunner/atgunner.chr'
        self.assertEqual(self.live.read(path),self.pvf.read(path))
        doc=self.pvf.read(path).decode('cp949')
        grow=doc.split('[growtype 2]')[1].split('[growtype 3]')[0]
        self.assertEqual(clauses(doc,'skill')[185],1)
        self.assertEqual(clauses(grow,'skill'),{181:3,22:1,23:1,55:1,7:1,12:1,27:1,56:1})
        self.assertEqual(clauses(grow,'awakening skill'),{94:1})

    def test_mastery_and_chain(self):
        """复用已构建测试程序或本机 cargo，拒绝通过空过滤。比较 55 独学和与 61、185 并存。"""
        binary = os.getenv('DNF_AT_RANGER_SHARED_BINARY')
        cmd = [binary] if binary else ['cargo','test','--offline','--locked','-p','dnf-game','--lib','--']
        result = subprocess.run(cmd+['--nocapture','--test-threads=1','equipment_mastery','noirpera_apc_triple_clutch'],
                                cwd=ROOT,env=dict(os.environ,DNF_MASTERY_COMPARE='1'),
                                check=True,stdout=subprocess.PIPE,text=True).stdout
        self.assertIn('noirpera_apc_triple_clutch ... ok',result)
        machine = OriginalMastery()
        static = {i:[int(x) for t,v,_ in fields(self.live.read(path)) if t=='[static data]' for x in v]
                  for i,path in self.tables[5].items() if 'armormastery' in path or 'fightleather' in path}
        values = []
        for row in re.findall(r'armor (\[.*\])',result):
            job,learned,worn,actual = json.loads(row)
            if job!=5 or 55 not in learned:
                continue
            self.assertEqual(actual,machine.evaluate(job,static,learned,worn))
            values.append(actual)
        self.assertEqual(len(values),6)
        self.assertEqual(values[:3],values[3:])


if __name__ == '__main__':
    unittest.main()
