"""用 Citris-60 原始编译器和归档逐项复查播放诊断及资源引用。"""
import csv
import hashlib
import json
import re
from pathlib import Path
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
EVIDENCE = ROOT / 'docs/pvf-script/evidence'
sys.path.insert(0, str(ROOT / 'tools'))

from audit_monster_references import report
from reference_object_compiler import ActionCompiler
from version_manifest import load_sources


class ActDiagnostics(unittest.TestCase):
    """把编译、原档缺失和受体运行分开验证。"""

    def test_original(self):
        """在同版映像核对原编译器是否提交指令，包括有读取分支但没有提交的记录。"""
        for op, values, expected in [
            ('[CHARACTER COOLTIME RESET]', [0], []),
            ('[CHANGE ACTION FILE]', ['[MOVEBACK]', '[DESTROY]'], []),
            ('[SET ACTION]', ['[PATTERN]', 0, '[NOW]', '[DESTROY]'], []),
            ('[SET ACTION]', ['[ATTACK]', 1, 5, '[NOW]'], [(18, 6, 0, 1, 11)]),
            ('[TRIGGER]', [3, '[OFf]', '[DESTROY]'], []),
            ('[SET ACTION]', ['[DAMAGE]', '[NOW]'], [(18, 3, 11)]),
            ('[CURSE APPENDAGE]', [100, 300, 10000, 50000], [(36, 100, 300, 10000, 50000)]),
            ('[SET RANDOM TARGET]', [], [(69,)]),
            ('[APPENDAGE]', [5000, 1, '[/APPENDAGE]'], [(29, 5000)]),
            ('[CHANGE DIRECTION BY TARGET]', [0], [(39, 0)]),
            ('[SET DAMAGE CHECK]', [1, 2000], [(58, 1, 2000)]),
        ]:
            with self.subTest(op=op, values=values):
                self.assertEqual(ActionCompiler().compile('[BEHAVIOR]', op, *values,
                                                         '[/BEHAVIOR]'), [(96, expected)])
        for values, expected in [
            (['[CHECK AREA]', 100, 0, 0, 0], []),
            (['[DO BEHAVIOR]', 0], []),
            (['[IS INDEX]', 59001, '[IS INDEX]', '[/CHECKUP]'], [(21, 59001), (26,)]),
            (['[GET TARGET]', 1, '[LAST ATTACKSUCCESS]', '[LOW]'], [(34, 1, 11)]),
        ]:
            with self.subTest(values=values):
                self.assertEqual(ActionCompiler().compile('[TRIGGER]', *values,
                                                         '[/TRIGGER]'), [(80, expected)])

    def test_missing(self):
        """原包和交付归档须一致，重复槽和仅在其他目录同名的项分别计数。"""
        with (load_sources()['client'] / 'Script.pvf').open('rb') as source, \
                (ROOT / 'dnf-client/Script.pvf').open('rb') as mounted:
            self.assertEqual(hashlib.file_digest(source, 'sha256').digest(),
                             hashlib.file_digest(mounted, 'sha256').digest())
        text = report()
        self.assertEqual(text, (EVIDENCE / 'monster-missing-references.tsv').read_text(encoding='utf8'))
        rows = list(csv.DictReader(text.splitlines(), delimiter='\t'))
        self.assertEqual(len(rows), 49)
        self.assertEqual(len({r['缺失路径'] for r in rows}), 36)
        self.assertEqual(len({r['缺失路径'] for r in rows if r['其他目录同名数量'] == '0'}), 5)

    def test_archive(self):
        """逐个动作进入正式编译器，确保新增文件也不会被历史清单过滤。"""
        with (EVIDENCE / 'act-playback.tsv').open(encoding='utf8') as source:
            self.assertEqual(len({r['ACT'] for r in csv.DictReader(source, delimiter='\t')}), 61)
        data = json.loads(subprocess.check_output([
            'cargo', 'run', '--offline', '--locked', '-q', '-p', 'dnf-game', '--example',
            'act_diagnostics', '--', 'dnf-client/Script.pvf'], cwd=ROOT))
        self.assertEqual(data['total'], 7568)
        self.assertEqual(data['errors'], {})

    def test_strict(self):
        """全库独立编译，核对逐组记录及前后集合，历史表不参与选择文件。"""
        data = json.loads(subprocess.check_output([
            'cargo', 'run', '--offline', '--locked', '-q', '-p', 'dnf-game', '--example',
            'act_diagnostics', '--', 'dnf-client/Script.pvf', '--strict'], cwd=ROOT))
        self.assertEqual(data['total'], 7568)
        with (EVIDENCE / 'act-strict.tsv').open(encoding='utf8') as source:
            rows = list(csv.DictReader(source, delimiter='\t'))
        old = {r['ACT'] for r in rows if r['原首诊断'] != '-'}
        current = {r['ACT']: r for r in rows if r['当前首诊断'] != '-'}
        self.assertEqual((len(old), len(old - current.keys()), len(current.keys() - old)), (409, 2, 138))
        self.assertEqual(data['errors'].keys(), current.keys())
        for path, result in data['errors'].items():
            self.assertEqual(result['first'], current[path]['当前首诊断'], path)
            groups = '；'.join(f'{kind} {i} {m}' for kind, i, m in result['groups'])
            self.assertEqual(groups, current[path]['当前组号与诊断'], path)

    def test_dispatch_tables(self):
        """逐个将历史和当前诊断中的标签送入同版分派器，用下一条指令判断退出位置。"""
        with (EVIDENCE / 'act-strict.tsv').open(encoding='utf8') as source:
            tags = set(re.findall(r'unsupported ACT (behavior|selector|check|outer|motion) (\[[^\]]+\])', source.read()))
        tags.add(('check', '[ON END OF ANIMATION]'))
        for kind, tag in sorted(tags):
            if tag in ('[CHECK AREA]', '[CHARACTER COOLTIME RESET]'):
                continue  # 已知参数与提交点见 test_original
            with self.subTest(kind=kind, tag=tag):
                if kind == 'behavior':
                    tokens, result = ['[BEHAVIOR]', tag, '[DESTROY]', '[/BEHAVIOR]'], [(96, [])]
                elif kind in ('check', 'selector'):
                    first = ['[TRIGGER]', '[WHICH]'] if kind == 'selector' else ['[TRIGGER]']
                    tokens, result = first + [tag, '[FRAME]', 7, 7, '[/TRIGGER]'], [(80, [])]
                else:
                    first = [tag] if kind == 'outer' else ['[MOTION]', tag, '[/MOTION]']
                    tokens, result = first + ['[BEHAVIOR]', '[DESTROY]', '[/BEHAVIOR]'], [(96, [(14,)])]
                self.assertEqual(ActionCompiler().compile(*tokens), result)

    def test_nested_boundaries(self):
        """用原版扫描器检查未闭合子段及错误指令后重新进入外层的触发器。"""
        tail = ['[/BEHAVIOR]', '[BEHAVIOR]', '[DESTROY]', '[/BEHAVIOR]']
        for body in [
            ['[FALL]', '[MOTION]', '[DOWN]'],
            ['[SET SPEED]', '[X AXIS]', 1],
            ['[SUMMON MONSTER]', '[INDEX]', 61136, '[LEVEL]', 60, '[POS]', 0, 0, 0,
             '[NO EFFECT]', '[/SUMMON MONSETER]'],
        ]:
            groups = ActionCompiler().compile('[BEHAVIOR]', *body, *tail)
            self.assertEqual([k for k, _ in groups], [96])
            self.assertNotIn((14,), groups[0][1])
        groups = ActionCompiler().compile('[BEHAVIOR]', '[SET SAVED TARGET]', 0,
                                          '[MOVE TO TARGET]', 500, '[TRIGGER]', 1, '[ON]', *tail)
        self.assertEqual(groups, [(96, []), (80, []), (96, [(14,)])])

    def test_runtime(self):
        """核对原档触发、附层、两端控制以及 42005 的实际参数。"""
        subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game', '--lib', '--',
                        'playback_tests::', 'act_runtime::', 'monster_entrance_', 'mob_act_flags',
                        'mob_damage_trigger_archive', 'fireman_shoot', 'act_archive'],
                       cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
