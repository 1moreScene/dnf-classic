"""用原始女枪表、两位 NPC、原程序分支及项目内 Rust 学习入口交叉复核。"""
import json
from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from at_spitfire_evidence import REPORT, collect


class AtSpitfireCatalog(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        """每组仅加载一次两份 PVF 和原程序映像。"""
        cls.report = collect()
        cls.skills = {row['id']: row for row in cls.report['skills']}

    def test_catalog(self):
        """按女枪原表检查本职、共享、觉醒和阿尔伯特实际列出的技能。"""
        self.assertEqual(self.report, json.loads(REPORT.read_bytes()))
        self.assertEqual((self.report['name'], self.report['awakening']), ('弹药专家', '战争女神'))
        self.assertEqual(len(self.skills), 65)
        self.assertEqual(len(self.skills) + len(self.report['outside']), len(
            set(self.skills) | set(self.report['outside'])))
        for group, keys in (
            ('本职', [1, 2, 31, 38, 48, 49, 53, 57, 58, 61, 76, 77, 78, 82, 87, 90]),
            ('觉醒', [98, 99]),
            ('共享', [3, 4, 6, 7, 8, 12, 13, 14, 16, 18, 19, 25, 27, 30, 33, 37, 47, 56, 84, 85, 86]),
            ('偷学', [11, 40, 42]),
        ):
            self.assertEqual([i for i, r in self.skills.items() if r['group'] == group], keys)
        self.assertEqual(self.report['teachers']['27'], [2, 11, 40, 42])
        self.assertEqual([self.skills[i]['cap'] for i in [2, 11, 40, 42]], [20, 5, 10, 5])
        self.assertEqual(self.report['grants']['career'], [[i, 1] for i in (61, 38, 82, 7, 12, 27, 56)])
        self.assertEqual(self.report['grants']['awakening'], [[99, 1]])

    def test_awake(self):
        """普通上限全零，只有第四种转职在第一次觉醒时的对应格非零。"""
        for i, cap in [(98, 20), (99, 10)]:
            skill = self.skills[i]
            self.assertEqual(skill['ordinary_limits'], [0] * 5)
            self.assertEqual(skill['second_limits'], [[0, 0]] * 4 + [[cap, 0]])
            self.assertEqual(skill['fitness'], [])
            self.assertEqual(skill['second_fitness'], [1])
        self.assertEqual(self.skills[98]['prerequisites'], [[57, 5]])
        self.assertEqual(self.skills[78]['prerequisites'], [[48, 5], [77, 5]])
        self.assertEqual(self.skills[57]['prerequisites'], [[30, 5], [56, 1]])
        self.assertEqual(self.skills[58]['prerequisites'], [[2, 5], [56, 1]])

    def test_cancel(self):
        """检查 6FD550 的每个单独取消来源和无来源时的关闭状态。"""
        self.assertEqual(self.report['cancel'], {
            '0': [], '16': [12], '18': [7], '19': [6], '25': [14], '84': [4],
            '85': [47], '86': [3], '87': [56, 58, 57], '90': [48],
        })

    def test_supply(self):
        """实际执行 561320 的封印与解封，空投与支援各取自己的开关。"""
        self.assertEqual(self.skills[82]['seal'], [1])
        samples = self.report['supply']
        self.assertEqual([s['support_parameter'] for s in samples], [[], [450], [], [450]])
        self.assertEqual(samples[1]['air'], samples[2]['air'])
        for sample in samples:
            self.assertEqual(sample['received_ranges'], [0xFFFFFFFF, 453])
            for case in sample['air']:
                expected = []
                if sample['level'] and case['female'] and case['quota']:
                    expected = [skill for bit, skill in enumerate((56, 57, 58))
                                if case['stock_mask'] & (1 << bit)]
                self.assertEqual(case['enabled'], expected)


if __name__ == '__main__':
    unittest.main()
