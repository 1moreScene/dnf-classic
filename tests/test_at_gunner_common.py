"""复核女神枪手未转职列、语音、附层与两种角色的原枪口坐标。"""
import json
from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from at_gunner_common_evidence import collect


class AtGunnerCommon(unittest.TestCase):
    def test_evidence(self):
        """外部虚调用只提供输入，职业和武器分支由 EXE 执行。"""
        report = collect()
        self.assertEqual(report, json.loads((ROOT / 'docs/pvf-script/evidence/at-gunner-common.json').read_bytes()))
        skills = {s['id']: s['name'] for s in report['skills']}
        self.assertEqual(len(skills), 44)
        self.assertEqual({i for i in skills if i < 169},
                         {3, 4, 6, 7, 8, 12, 13, 14, 16, 18, 19, 25, 27, 30, 33, 37, 47, 56, 84, 85, 86})
        self.assertEqual([skills[i] for i in (3, 4, 6, 7, 8)], ['上旋踢', '后撩踢', '钉刺射', '刺踢', '起身上旋踢'])
        male, female = report['samples']
        self.assertEqual(female['resources'], dict(silver='FG_SSHOT', jump='FG_SKYSHOT',
                         slide='FG_HIGH_SLIDING', layer='Effect/Animation/StayOnJumpShootAT.ani',
                         slide_offset=[-7, -5]))
        self.assertEqual(male['resources']['slide_offset'], [0, 0])
        for sample in (male, female):
            self.assertEqual(len(sample['weapons']), 5)
            for mode in range(3):
                rows = [gun[mode] for gun in sample['weapons']]
                self.assertEqual(len({tuple(r['bullet']) for r in rows}), 1)
                self.assertGreater(len({tuple(r['flash']) for r in rows}), 1)
                for row in rows:
                    self.assertEqual(row['offsets'][1], row['flash'])
                    for left, right in zip(row['offsets'][::2], row['offsets'][1::2]):
                        self.assertEqual(left, [-right[0], right[1], right[2]])


if __name__ == '__main__':
    unittest.main()
