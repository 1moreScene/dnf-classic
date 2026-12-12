"""独立正则读取原 PVF，检查 ATK/SKL 全体标签、模式与原数值读取语义。"""
from __future__ import annotations
import collections
import json
import tempfile
import unittest
from pathlib import Path

from reference_pvf import Archive, fixture
from test_pvf import ROOT, TOKEN_RE, call


class CombatScriptTests(unittest.TestCase):
    """语义 AST 必须保留原声明和模式；不能只靠鬼剑士几个文件验收整个解析器。"""
    @classmethod
    def setUpClass(cls):
        """直接读取完整来源 PVF，测试不会提取并修改运行资源。"""
        cls.pvf = ROOT / 'dnf-client/Script.pvf'
        cls.archive = Archive.open(cls.pvf)

    def inspect(self, command, body, ok=True):
        """用独立 Python 生成临时归档驱动真正 Rust 读取器。"""
        with tempfile.TemporaryDirectory(prefix='combat-script-') as directory:
            path = Path(directory) / 'test.pvf'
            path.write_bytes(fixture([(f'test.{command}', body.encode('ascii'))]))
            result = call(command, path, f'test.{command}', ok=ok)
            return json.loads(result.stdout) if ok else result.stderr.decode()

    def test_all_source_tags_are_consumed_or_explicitly_diagnosed(self):
        """对全职业及怪物、被动对象清点根标签，未知或畸形来源不得静默当作解析成功。"""
        for extension in ('atk', 'skl'):
            report = json.loads(call(f'{extension}-verify', self.pvf).stdout)
            if extension == 'atk':
                baseline = json.loads((ROOT / 'docs/pvf-script/evidence/atk-script-diagnostics.json').read_text(encoding='utf-8'))
                self.assertEqual({key: report[key] for key in baseline}, baseline)
            names = [name for name in self.archive.by_path if name.endswith('.' + extension)]
            self.assertEqual(report['count'], len(names))
            failed = {row['path'] for row in report['diagnostics']}
            expected = collections.Counter()
            for name in names:
                if name in failed:
                    continue
                text = self.archive.read(name).decode('cp949')
                tags = [m[0].lower() for m in TOKEN_RE.finditer(text) if m.lastgroup == 'tag']
                expected.update(tag for tag in tags if not tag.startswith('[/') and tag not in ('[dungeon]', '[pvp]', '[death tower]', '[warroom]'))
            self.assertEqual(report['tags'], expected)
            self.assertEqual(report['declarations'], sum(expected.values()))
            self.assertLess(len(failed), len(names) // 20)

    def test_attack_main_tags_repeats_and_native_integer_conversion(self):
        """覆盖原主解析器全部字段；重复标签按顺序保留，整数转换沿用原公共辅助函数。"""
        integers = ['absolute damage', 'damage bonus', 'weapon damage apply', 'attack myself', 'attack friend',
                    'attack enemy', 'push aside', 'lift up', 'stuck prob increase', 'knuck back', 'bounce',
                    'ignore defense', 'hp drain', 'mp drain', 'ignore super armor', 'ignore weight', 'is hit number increasing']
        floats = ['damage', 'critical hit', 'stuck', 'human damage rate', 'fort damage rate', 'monster damage rate', 'human active status rate']
        texts = ['attack type', 'elemental property', 'damage reaction', 'attack direction', 'hit direction', 'hit wav']
        body = ' '.join(f'[{tag.replace("hp drain", "HP drain").replace("mp drain", "MP drain")}] -2.9' for tag in integers)
        body += ' ' + ' '.join(f'[{tag}] 0.5' for tag in floats)
        body += ' ' + ' '.join(f'[{tag}] `unchanged`' for tag in texts)
        body += ' [weakness] 1.5 -2.5 [hit info] `[cut]` `[blood]` 0xFFFFFFFF 0.25 [damage bonus] 2.9'
        doc = self.inspect('atk', body)['declarations']
        for row in doc[:len(integers)]:
            self.assertEqual(row['value'], dict(kind='integer', value=-2))
        self.assertEqual(doc[-1]['value'], dict(kind='integer', value=2))
        self.assertEqual(doc[-2]['value']['value'], dict(attack='[cut]', blood='[blood]', integer=-1, scale=0.25))
        self.assertEqual(len(doc), len(integers) + len(floats) + len(texts) + 3)
        self.assertEqual(self.inspect('atk', '[damage] 0xFFFFFFFF')['declarations'][0]['value'], dict(kind='float', value=-1))

    def test_active_status_parameter_shapes(self):
        """核对异常状态分支的持续时间例外与专有参数数量，不能统一当作三项记录。"""
        groups = {0: ['freeze', 'stun', 'sleep', 'hold'], 1: ['stone', 'confuse', 'weakness', 'armor break', 'weapon break', 'poison', 'lightning', 'bleeding'], 2: ['blind', 'slow', 'haste'], 4: ['burn', 'bless', 'curse']}
        for size, statuses in groups.items():
            for name in statuses:
                parameters = list(range(10, 10 + size))
                body = f'[active status] `[{name}]` 0.5 3 ' + ('' if name == 'weakness' else '2000 ') + ' '.join(map(str, parameters))
                value = self.inspect('atk', body)['declarations'][0]['value']['value']
                self.assertEqual(value['duration'], None if name == 'weakness' else 2000)
                self.assertEqual(value['parameters'], parameters)

    def test_real_skill_modes_and_empty_level_table(self):
        """原上挑四模式均保留，扫把技能零列空表合法，鞭挞小数等级参数由原整数读取器截断。"""
        upper = json.loads(call('skl', self.pvf, 'skill/swordman/upperslash.skl').stdout)
        self.assertEqual(upper['sections'], ['[dungeon]', '[pvp]', '[death tower]', '[warroom]'])
        level = next(v['value']['value'] for v in upper['declarations'] if v['tag'] == '[level info]')
        self.assertEqual(level['width'], 4)
        self.assertEqual(level['rows'][0], [100, 350, 100, 9])
        broom = json.loads(call('skl', self.pvf, 'skill/mage/equipbroom.skl').stdout)
        table = next(v['value'] for v in broom['declarations'] if v['tag'] == '[level info]')
        self.assertEqual(table, dict(kind='level_info', value=dict(width=0, rows=[])))
        whip = json.loads(call('skl', self.pvf, 'skill/mage/whip.skl').stdout)
        table = next(v['value'] for v in whip['declarations'] if v['tag'] == '[level info]')
        self.assertEqual(table['value']['rows'][0][-1], 0)

    def test_all_skill_fields_and_ownership(self):
        """覆盖现资源未用字段和重复属性，模式关闭后根声明不得归到前一个模式。"""
        one = ['maximum level', 'required level', 'required level range', 'required guild level', 'required guild level range',
               'skill class', 'durability decrease rate', 'auto limit count reduce', 'league ban', 'auto cooltime apply',
               'seal enable', 'is linked blast', 'linked blast add point', 'linked blast dec point']
        two = ['casting time', 'cool time', 'start cool time', 'shake screen', 'skill command advantage']
        lists = ['purchase cost', 'skill fitness growtype', 'skill fitness second growtype', 'limit count',
                 'skill under cooltime effect', 'static data', 'purchase gsp', 'purchase gold']
        body = ' '.join(f'[{tag}] 1' for tag in one) + ' ' + ' '.join(f'[{tag}] 1 2' for tag in two)
        body += ' ' + ' '.join(f'[{tag}] 1 2 [/{tag}]' for tag in lists)
        for tag, width in [('steel learning skill', 4), ('growtype fitness', 5), ('growtype maximum level', 5), ('second growtype fitness', 10), ('second growtype maximum level', 10)]:
            body += f' [{tag}] ' + ' '.join(map(str, range(width)))
        for tag in ('name', 'name2', 'explain', 'basic explain', 'command key explain', 'type', 'weapon effect type'):
            body += f' [{tag}] <12::{tag.replace(" ", "_")}>'
        body += ' [consume MP] 0.5 1.5 [maintain MP] 0 1 [pre required skill] 46 1 [/pre required skill]'
        body += ' [consume item] 0 100 1 [/consume item] [icon] `a.img` 0 `b.img` 1'
        body += ' [skill preloading image] `x.img` `y.img` [/skill preloading image]'
        body += ' [command] (RIGHT) & (SKILL) [/command] [dungeon] [level info] 2 1 2 3 4 [/level info] [/dungeon]'
        body += ' [pvp] [/pvp] [basic property] 1 99 `text` 0 1 0.5 [/basic property] [level property] 1 99 `text` -1 2 1 [/level property]'
        doc = self.inspect('skl', body)
        self.assertEqual(doc['sections'], ['[dungeon]', '[pvp]'])
        self.assertIsNone(doc['declarations'][-1]['mode'])
        self.assertEqual(doc['declarations'][-3]['mode'], '[dungeon]')

    def test_malformed_rows_modes_and_unknown_tags_fail(self):
        """不完整行、错误模式、未知标签与非有限值须返回诊断，不能补零或丢弃剩余参数。"""
        for extension, bodies in [('atk', ['[future tag] 1', '[damage] nan', '[hit info] `x`', '[push aside] 1 2']),
                                  ('skl', ['[future tag] 1', '[level info] 2 1 [/level info]', '[level info] 0 1 [/level info]', '[pvp] [dungeon] [/dungeon] [/pvp]', '[pvp] [/dungeon]', '[consume MP] inf 1'])]:
            for body in bodies:
                self.inspect(extension, body, ok=False)
