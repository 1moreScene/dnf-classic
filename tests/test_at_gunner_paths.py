"""复核女神枪手各分支的整条前置学习路径，包含赠送、跨职和觉醒。"""
import csv
import unittest

from test_at_mechanic_learning import ROOT, numbers, originals


def pairs(values):
    """按脚本顺序保留技能编号和等级，末尾缺等级应直接报错。"""
    return zip(values[::2], values[1::2], strict=True)


class AtGunnerPaths(unittest.TestCase):
    """用同版原档检查上游技能能否取得，避免直接给角色塞入不可学的前置。"""

    def test_paths(self):
        """按 60 级无契约、已开放偷学分别检查四条职业路径，不假定 SP 足够全满。"""
        rows, character, teachers = originals()
        kiri = set(numbers(teachers['kiri'], 'at gunner'))
        albert = set(numbers(teachers['albert'], 'at gunner'))
        common = set(numbers(teachers['seria'], 'common'))
        base = dict(pairs(numbers(character.split('[growtype 1]')[0], 'skill')))
        required = {k: list(pairs(numbers(src, 'pre required skill'))) for k, (_, src) in rows.items()}
        evidence = ROOT / 'docs/pvf-script/evidence/at_launcher_roster.tsv'
        with evidence.open(encoding='utf8') as f:
            recorded = {int(r['id']): r for r in csv.DictReader(f, delimiter='\t')}
        self.assertEqual(rows.keys(), recorded.keys())
        for k, (name, _) in rows.items():
            self.assertEqual(recorded[k]['name'], name)
            self.assertEqual(required[k], list(pairs(list(map(int, recorded[k]['prereqs'].split())))), k)

        checked, unlocked = set(), set()
        for branch in range(1, 5):
            section = character.split(f'[growtype {branch + 1}]')[1].split('[growtype ')[0]
            gifted = dict(base)
            for label in ('skill', 'awakening skill'):
                for k, lv in pairs(numbers(section, label)):
                    gifted[k] = max(gifted.get(k, 0), lv)
            limit, targets = {}, set()
            for k, (_, src) in rows.items():
                cap = numbers(src, 'growtype maximum level')[branch]
                advanced = numbers(src, 'second growtype maximum level')
                if advanced and 1 in numbers(src, 'skill fitness second growtype'):
                    cap = max(cap, advanced[2 * branch])
                if not cap:
                    continue
                if k in kiri:
                    targets.add(k)
                start, = numbers(src, 'required level')
                interval, = numbers(src, 'required level range') or [0]
                steal = numbers(src, 'steel learning skill')
                if branch not in numbers(src, 'skill fitness growtype') and steal[:1] == [1]:
                    self.assertIn(k, albert)
                    start += steal[3]
                elif k not in kiri | common:
                    continue
                if start <= 60:
                    limit[k] = min(cap, 1 + (60 - start) // interval) if interval else cap

            def walk(skill, path):
                """逐层检查每个父项可达且不成环，同一路径中的节点不能重复。"""
                self.assertNotIn(skill, path, (branch, path, skill))
                unlocked.add(skill)
                for dep, need in required[skill]:
                    self.assertGreaterEqual(max(gifted.get(dep, 0), limit.get(dep, 0)), need,
                                            (branch, path, skill, dep, need))
                    checked.add((skill, dep, need))
                    walk(dep, (*path, skill))

            available = set(gifted) | {k for k, n in limit.items() if n > 0}
            self.assertTrue(targets <= available, (branch, targets - available))
            for skill in available:
                walk(skill, ())
        self.assertEqual(checked, {(k, dep, lv) for k, gate in required.items() for dep, lv in gate})
        self.assertTrue(kiri | albert <= unlocked)
