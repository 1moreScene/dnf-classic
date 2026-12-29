"""从原始登记逐项对照四转职的成长表、觉醒表、前置、公共证据与当前工作区。"""
import csv
import hashlib
import json
import os
from pathlib import Path
import re
import sys
import unittest
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / 'tests'), str(ROOT / 'tools')]
from exe_disasm import load_pe
from gunner_spitfire_evidence import values
from item_script_research import decode, registry
from passive_lifecycle_evidence import load_sources
from reference_pvf import Archive

EVIDENCE = ROOT / 'docs/pvf-script/evidence'
BRANCHES = ('ranger', 'launcher', 'mechanic', 'spitfire')


def digest(raw):
    """比较登记文件和原函数区间，避免混用不同版脚本和 EXE。"""
    return hashlib.sha256(raw).hexdigest()


def record(name):
    """读取各职业已有的原版取证结果。"""
    return json.loads((EVIDENCE / f'gunner-{name}.json').read_bytes())


def original_rows():
    """独立按原始男枪 LST 遍历，使用原版字符串；整包有其他项目改动，只逐项对照相关条目。"""
    source = Path(os.environ.get('CITRIS60') or load_sources()['client'])
    src = Archive.open(source / 'Script.pvf')
    local = Archive.open(ROOT / 'dnf-client/Script.pvf')
    names = dict(line.split('>', 1) for line in (source / 'Strings/skill.txt').read_text(encoding='gbk').splitlines()
                 if '>' in line)
    index = next(r['path'] for r in registry(src, 'skill/skilllist.lst') if r['id'] == 2)
    for path in ('skill/skilllist.lst', index, 'character/gunner/gunner.chr', 'npc/npc.lst'):
        if src.read(path) != local.read(path):
            raise AssertionError(path)
    albert = next(r['path'] for r in registry(src, 'npc/npc.lst') if r['id'] == 27)
    assert src.read(albert) == local.read(albert)
    teacher = ' '.join(decode(src.read(albert))[1].split()).split('[skill] `[gunner]`')[1].split('[/skill]')[0]
    offered = set(map(int, teacher.split()))
    rows = {}
    for item in registry(src, index):
        number, path = item['id'], item['path']
        raw = src.read(path)
        if raw != local.read(path) or number in rows:
            raise AssertionError((number, path))
        text = ' '.join(decode(raw)[1].split())
        name = names[re.search(r'\[name\]\s*<12::([^>]+)>', text)[1]]
        normal = values(text, 'growtype maximum level')
        advanced = values(text, 'second growtype maximum level')
        pre = values(text, 'pre required skill')
        fit = values(text, 'skill fitness growtype')
        fit2 = values(text, 'skill fitness second growtype')
        steel = values(text, 'steel learning skill')
        assert len(normal) == 5 and len(advanced) in (0, 10) and not len(pre) % 2
        roles = {}
        for i, title in enumerate(BRANCHES, 1):
            second = advanced[i * 2] if advanced else 0
            if second:
                assert 1 in fit2 and not normal[i]
                roles[title] = ('觉醒', second)
            elif normal[i] and i in fit:
                roles[title] = ('通用' if normal[0] else '转职', normal[i])
            elif normal[i]:
                assert steel[:1] == [1] and number in offered, (number, title)
                roles[title] = ('偷学', normal[i])
        rows[number] = dict(name=name, path=path, sha256=digest(raw), roles=roles, pre=pre, maximum=normal,
                            second=advanced, fit=fit, awakening=fit2, steel=steel)
    return rows


class GunnerJoint(unittest.TestCase):
    """比较各交付清单与同一版原档，分别核实能力和实际代码，登记数量不作为战斗验收。"""

    def test_rosters(self):
        """所有分支按自身列与前置关系检查，包含跨职业和转职上限为零的觉醒。"""
        rows = original_rows()
        with (EVIDENCE / 'gunner-launcher.tsv').open(encoding='utf-8') as stream:
            table = {int(r['id']): r for r in csv.DictReader(stream, delimiter='\t')}
        self.assertEqual(set(rows), set(table))
        for number, row in rows.items():
            item = table[number]
            for key in ('name', 'path', 'sha256'):
                self.assertEqual(item[key], row[key], (number, key))
            for key in ('maximum', 'second', 'fit', 'awakening', 'steel', 'prereqs'):
                self.assertEqual(list(map(int, item[key].split())), row['pre' if key == 'prereqs' else key], (number, key))
        self.assertEqual({k for k, r in rows.items() if not r['roles']}, {172, 174})
        for branch in BRANCHES:
            actual = {k for k, r in rows.items() if branch in r['roles']}
            if branch == 'launcher':
                old = {k for k, r in table.items() if r['group'] != '其他转职或未开放'}
            else:
                old = {r['id'] for r in record(branch)['skills']}
            self.assertEqual(actual, old, branch)
            for number in actual:
                pre = rows[number]['pre']
                for dep, need in zip(pre[::2], pre[1::2]):
                    self.assertIn(dep, actual, (branch, number, dep))
                    self.assertGreaterEqual(rows[dep]['roles'][branch][1], need, (branch, number, dep))
        self.assertEqual({k for k, r in rows.items() if r['maximum'][0]}, {r['id'] for r in record('common')['skills']})

    def test_original_ranges(self):
        """按原 EXE 的 VA 重新散列全部职业证据区间，并核对服务端来源压缩包。"""
        raw, _, _, at = load_pe(ROOT / 'raw-exe/DNF.exe')
        source = Path.home() / 'Downloads/源码/Citris60-Server-src-20261206.zip'
        with ZipFile(source) as archive:
            for branch in BRANCHES:
                d = record(branch)
                self.assertEqual(d['exe'], digest(raw), branch)
                for label, span in d['ranges'].items():
                    lo, hi, sha = (*label.split('..'), span) if isinstance(span, str) else span
                    start, end = int(lo, 16), int(hi, 16)
                    self.assertEqual(digest(raw[at(start):at(end - 1) + 1]), sha, (branch, label))
                for name, sha in d.get('server', {}).items():
                    path = next(n for n in archive.namelist() if n.endswith('/' + name) or n == name)
                    self.assertEqual(digest(archive.read(path)), sha, name)


if __name__ == '__main__':
    unittest.main()
