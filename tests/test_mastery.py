"""按职业和装备类型逐项比较本地 Script.pvf、Rust 和隔离执行的同版 EXE。"""
from contextlib import closing
import mysql_database
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import unittest

import test_equipment as equipment
from reference_mastery_exe import OriginalMastery

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from equipment_effect_evidence import Archive, decode, registry
from equipment_fields_evidence import fields


class Mastery(unittest.TestCase):
    """独立读取客户端普通地下城列，属性浮点按实际写出的 32 位比较。"""

    def test_original(self):
        """原防具、武器精通的构造和两个消费者均使用原程序指令。"""
        result = subprocess.run(
            ['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game', '--lib',
             'equipment_mastery', '--', '--nocapture', '--test-threads=1'],
            cwd=ROOT, env=dict(os.environ, DNF_MASTERY_COMPARE='1'),
            stdout=subprocess.PIPE, text=True, encoding='utf8', check=True)
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        jobs = registry(pvf, 'skill/skilllist.lst')
        machine = OriginalMastery()
        armor = []
        skills = []
        for job in range(6):
            rows = registry(pvf, jobs[job]['path'])
            skills.append({r['id']: r['path'] for r in rows})
            armor.append({r['id']: [int(x) for t, v, _ in fields(pvf.read(r['path']))
                                    if t == '[static data]' for x in v]
                          for r in rows if 'armormastery' in r['path'] or 'fightleather' in r['path']})
        counts = dict(armor=0, weapon=0)
        for mode, data in re.findall(r'(armor|weapon) (\[.*\])', result.stdout):
            counts[mode] += 1
            args = json.loads(data)
            job = args[0]
            if mode == 'armor':
                _, learned, worn, actual = args
                with self.subTest(job=job, learned=learned, worn=worn):
                    self.assertEqual(actual, machine.evaluate(job, armor[job], learned, worn))
            else:
                _, kind, skill, level, actual, status = args
                text = decode(pvf.read(skills[job][skill]))[1]
                values = text.split('[level info]', 1)[1].split('[/level info]', 1)[0].split()
                width = int(values[0])
                row = list(map(int, values[1+(level-1)*width:1+level*width]))
                with self.subTest(job=job, kind=kind, skill=skill, level=level):
                    self.assertEqual((actual, status), machine.weapon(job, kind, skill, level, row))
        self.assertEqual(counts, dict(armor=345, weapon=24))


class MasterySession(unittest.TestCase):
    """用独立账号穿上重甲，并从相同的装备记录重进角色。"""
    setUp = equipment.EquipmentSession.setUp
    tearDown = equipment.EquipmentSession.tearDown
    start = equipment.EquipmentSession.start
    stop = equipment.EquipmentSession.stop
    peer = equipment.EquipmentSession.peer
    ui = equipment.EquipmentSession.ui
    seed = equipment.EquipmentSession.seed

    def test_wear(self):
        """同一件下装在有、无初始重甲精通时的面板防御和攻击速度。"""
        from test_skill_quickslot import ENTER
        from test_skill_info import checkpoint
        self.seed([(0, 9, 13200, 0, 34, b'', 0)])
        report, _ = self.ui(ENTER + [dict(type='key', key='I'), checkpoint('before')]
                            + equipment.right_click(348, 220) + [checkpoint('worn')], 'mastery')
        before, worn = [report['checkpoints'][key]['active_character']['status']['attributes']
                        for key in ('before', 'worn')]
        with closing(mysql_database.Session(self.root / 'characters.json')) as db, db:
            self.assertEqual(db.execute('SELECT space,slot FROM character_items WHERE item_id=13200').fetchone(),
                             (3, 13))
            self.assertEqual(db.execute('DELETE FROM character_skills WHERE skill_id=173').rowcount, 1)
        report, _ = self.ui(ENTER + [checkpoint('again')], 'unlearned')
        plain = report['checkpoints']['again']['active_character']['status']['attributes']
        self.assertEqual(worn['equipment_defense'][0]['base'] - plain['equipment_defense'][0]['base'], 5)
        self.assertEqual(worn['values']['[attack speed]'], before['values']['[attack speed]'])
        self.assertLess(plain['values']['[attack speed]']['multiplier'],
                        worn['values']['[attack speed]']['multiplier'])


if __name__ == '__main__':
    unittest.main()
