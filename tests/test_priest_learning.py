"""原档、实际 Rust 学习器及隔离频道对照圣职者三条路线的学习和赠送。"""
from contextlib import closing
import os
import re
import struct
import subprocess
import sys
import unittest

import mysql_database
import test_chat_gm
from test_characters import ROOT

sys.path.insert(0,str(ROOT/'tools'))
from priest_learning import DOC, PROFILES, purchase, rows, source


class PriestLearning(unittest.TestCase):
    """普通购买和导师过滤均按实际 SKL 与 CHR 逐项对照。"""

    def test_all_profiles(self):
        """逐级校验 Rust 学习器的输出，表中的每一行均可由原档重建。"""
        gifts, skills = source()
        self.assertEqual(set(skills), {*range(1,103),*range(169,195),200,201})
        self.assertEqual(set(gifts),set(PROFILES))
        self.assertIn('\n'.join(rows()),DOC.read_text())
        expected = {(g,i):purchase(g,i) for g in PROFILES for i in skills if i<191}
        binary = os.environ.get('DNF_PRIEST_LEARNING_BINARY')
        command = [binary] if binary else ['cargo','test','--locked','--offline','-p','dnf-game',
                                           '--test','priest_learning','--']
        result = subprocess.run([*command,'--nocapture','--test-threads=1'],cwd=ROOT,
                                text=True,capture_output=True)
        self.assertEqual(result.returncode,0,result.stderr[-2000:]+result.stdout[-1600:])
        actual = {}
        for line in result.stdout.splitlines():
            match = re.search(r'priest_purchase (\d+) (\d+) (\d+) (\d+) (\d+) (\d+)',line)
            if match:
                growth, key, *values = map(int, match.groups())
                actual[growth,key] = tuple(values)
        self.assertEqual(expected.keys(),actual.keys())
        for k,v in expected.items():
            self.assertEqual(v,actual[k],k)


class PriestChannel(unittest.TestCase):
    """临时数据库与本机 TLS 频道。只通过协议创建、升到满级、转换身份及学习。"""
    for method in ('start','stop','setUp','tearDown','peer','query','send_gm','sync','select','read','command'):
        locals()[method] = getattr(test_chat_gm.ChatGM,method)

    def test_priest_channel(self):
        """转职重算整级 SP，第四列不得授予。检查一次学习一级、前置、转职专属强制和技能槽。"""
        gifts, skills = source()
        points = sum(int(s.split()[1]) for s in (ROOT/'config/sp_table.etc').read_text().splitlines()
                     if s[:1].isdigit() and 1 < int(s.split()[0]) <= 60)
        p = self.peer()
        p.roster()
        self.assertEqual(p.create('路线甲',4)[0],b'\1')
        self.select(p,0)

        def learned():
            """从独立连接读取已提交的技能和所在技能槽。"""
            with closing(mysql_database.Session(self.root/'characters.json')) as db:
                data = db.execute('SELECT s.skill_id, s.level, p.slot_index FROM character_skills s '
                                  'LEFT JOIN character_skill_slots p USING(character_id,skill_id)').fetchall()
            self.assertNotIn(None,[slot for _,_,slot in data])
            self.assertEqual(len(data),len({slot for _,_,slot in data}))
            return {i:k for i,k,_ in data}

        def progress():
            """以数据库中的余额和成长位校验频道通知。"""
            return self.query('SELECT level,grow_type,skill_points FROM characters JOIN character_progress USING(character_id)')

        def buy(key, count=1, reject=False):
            """逐次校验 BUY_SKILL 的技能编号、新等级、原位续买及扣点。"""
            old = learned().get(key,0)
            left = progress()[2]
            slot = None
            for step in range(count):
                p.send(31,bytes([key]))
                k,op,data = p.receive()
                self.assertEqual((k,op),(1,31))
                if reject:
                    self.assertEqual(data,bytes([0,0x12]))
                else:
                    result,sp,position,i,rank = struct.unpack('<BHBBB',data)
                    costs=skills[key]['cost']
                    left -= costs[min(old+step,len(costs)-1)]
                    self.assertEqual((result,sp,i,rank),(1,left,key,old+step+1))
                    if slot is not None:
                        self.assertEqual(position,slot)
                    slot=position
            self.assertEqual(progress()[2],left)
            self.assertEqual(learned().get(key,0),old if reject else old+count)

        self.assertEqual(learned(),gifts[0])
        buy(10,reject=True)
        self.sync(p,'//level 60')
        self.assertEqual(progress(),(60,0,points))
        for growth in PROFILES:
            grow,stage = growth & 15,growth >> 4
            self.sync(p,f'//career {grow} {stage}')
            self.assertEqual(progress(),(60,growth,points))
            self.assertEqual(learned(),gifts[growth])
            self.sync(p,'//career 4 0','//skill 65 1')
            self.assertEqual(progress(),(60,growth,points))
            self.assertEqual(learned(),gifts[growth])
            buy(10)
            buy(64,skills[65]['pre'][0][1] - gifts[growth].get(64,0))
            buy(65,reject=True)
            for prerequisite,cancel,allowed in [(61,62,2),(99,102,3),(11,12,3)]:
                buy(cancel,reject=True)
                buy(prerequisite,skills[cancel]['pre'][0][1] - gifts[growth].get(prerequisite,0))
                buy(cancel,reject=grow!=allowed)
            if grow:
                buy({1:86,2:87,3:89}[grow],reject=stage==0)


if __name__=='__main__':
    unittest.main()
