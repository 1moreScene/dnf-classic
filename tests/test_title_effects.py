"""按第十装备槽核对称号的常驻加成、事件、聊天表情和气球登记。"""
from collections import Counter
import os
from pathlib import Path
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from equipment_fields_evidence import Archive, fields, registry, walk


def verify_rust(package, *names):
    """运行生产解析器和战斗回放，核对每个测试名以防过滤器空跑。"""
    binary = os.environ.get(package.upper().replace('-', '_') + '_TEST_BINARY')
    if binary:
        args = [binary]
    else:
        args = ['cargo']
        if package == 'dnf-game':
            args += ['--config', 'profile.dev.package.dnf-game.opt-level=0']
        args += ['test', '--offline', '--locked', '-p', package, '--lib', '--']
    args += ['--test-threads=1', *names]
    proc = subprocess.run(args, cwd=ROOT, stdout=subprocess.PIPE, text=True,
                          env={**os.environ, 'RUST_MIN_STACK': '33554432'})
    if proc.returncode:
        raise AssertionError(proc.stdout)
    for name in names:
        if f'::{name} ... ok' not in proc.stdout:
            raise AssertionError(proc.stdout)


class TitleEffects(unittest.TestCase):
    """脚本统计保留嵌套作用域，独立于运行时目录的字段裁剪。"""

    def test_title_declarations(self):
        """找出所有登记称号，覆盖同件多条件、共用触发词及同一行的第二个称号。"""
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        titles = {}
        for record in registry(pvf, 'equipment/equipment.lst'):
            raw = pvf.read(record['path'])
            if b'[title name]' not in raw.lower():
                continue
            tree = fields(raw)
            if any(k == '[equipment type]' and v[0] == '[title name]' for k, v, _ in tree):
                titles[record['id']] = tree
        self.assertEqual(len(titles), 201)
        counts = Counter(tag for tree in titles.values() for tag, _ in walk(tree))
        self.assertEqual((counts['[if]'], counts['[then]']), (149, 149))
        self.assertEqual(sum(any(k == '[if]' for k, _, _ in t) for t in titles.values()), 87)
        self.assertEqual({k: counts[f'[if][{k}]'] for k in
                          ('attack success', 'hit', 'casting', 'my state', 'time')},
                         {'attack success': 62, 'hit': 30, 'casting': 43, 'my state': 10, 'time': 4})
        self.assertEqual((counts['[skill levelup]'], counts['[room list move speed rate]']), (57, 10))
        # 依据 skill/skilllist.lst 逐职业核对，公共技能在六个职业表里都应有登记。
        jobs = ('[swordman]', '[fighter]', '[gunner]', '[mage]', '[priest]', '[at gunner]')
        skills = {jobs[row['id']]: {s['id'] for s in registry(pvf, row['path'])}
                  for row in registry(pvf, 'skill/skilllist.lst')}
        self.assertEqual(set(skills), set(jobs))
        skills['[common]'] = set.intersection(*skills.values())
        changes = []
        for item, tree in titles.items():
            for key, args, _ in tree:
                if key != '[skill levelup]':
                    continue
                self.assertEqual(len(args) % 3, 0, item)
                for job, skill in zip(args[::3], args[1::3]):
                    self.assertIn(int(skill), skills[job], (item, job, skill))
                    changes.append((job, skill))
        self.assertEqual((len(changes), len(set(changes))), (201, 75))
        self.assertEqual((counts['[item aura]'], counts['[then][aura active]'],
                          counts['[then][stat]']), (5, 4, 136))
        self.assertEqual((counts['[special ability]'], counts['[chat emoticon index]'],
                          counts['[required full set for chatting emoticon]']), (11, 11, 0))
        balloons, = fields(pvf.read('etc/titleballooninfo.etc'))
        values = balloons[1]
        self.assertEqual(len(values), 47 * 6)
        ids = [int(value) for col in (0, 1) for value in values[col::6] if value != '-1']
        self.assertEqual((len(ids), len(set(ids))), (54, 54))
        self.assertEqual(len(set(ids) & titles.keys()), 50)
        self.assertEqual(set(ids) - titles.keys(), {26096, 26097, 26098, 26099})
        groups, info = fields(pvf.read('etc/emoticontypetags.etc'))
        self.assertEqual((groups[1].count('$END'), len(info[1])), (43, 43 * 3))
        for tree in titles.values():
            for tag, args, _ in tree:
                if tag == '[chat emoticon index]':
                    index = int(args[0])
                    self.assertIn(index, range(30, 40))
                    self.assertTrue(info[1][3 * index + 2])

    def test_tables(self):
        """核对原表、缺列及空下标，验证运行目录释放装备正文后的共用接口。"""
        verify_rust('dnf-pvf', 'title_balloon_catalog', 'title_balloon_structure',
                    'title_emoticon_catalog', 'title_emoticon_structure')

    def test_title_runtime(self):
        """使用完整装备顺序验证 2D 声明查回、临时属性到期和三个原生攻击回调。"""
        verify_rust('dnf-game', 'title_effects_catalog', 'title_effects_native_attack')


if __name__ == '__main__':
    unittest.main()
