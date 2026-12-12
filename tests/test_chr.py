"""独立比对全部现用 CHR 的每项声明，并验证当前 EXE 格式和动作索引边界。"""
from __future__ import annotations

import json
from pathlib import Path
import tempfile
import unittest

from reference_pvf import Archive, fixture
from test_pvf import ROOT, TOKEN_RE, call

BASE = '[job] `[swordman]` [growtype name] `a` `b` `c` `d` `e` [width] 40 10 '


def text_token(value):
    """将结构化文本恢复为原声明的字面串或字符串表引用。"""
    if value['kind'] == 'literal':
        return '`' + value['text'] + '`'
    return '<' + str(value['table']) + '::' + value['key'] + '>'


def normalized(values):
    """只归一化数值拼写，保留字符串内容、引用和列表顺序。"""
    result = []
    for value in values:
        try:
            result.append(float(value))
        except (TypeError, ValueError):
            result.append(value)
    return result


def source_declarations(text):
    """使用公共独立正则按源码顺序抽取记录，仅给同名字段附上其段位置。"""
    tokens = [(m.lastgroup, m[0]) for m in TOKEN_RE.finditer(text) if m.lastgroup in ('tag', 'atom', 'quoted')]
    records = []
    for kind, value in tokens:
        if kind == 'tag':
            records.append([value.lower(), []])
        else:
            records[-1][1].append(value)
    result = {}
    scope = ()
    grow = None
    wav = 0
    for tag, values in records:
        if tag.startswith('[/'):
            continue
        if tag == '[initial value]':
            scope = ('initial',)
            grow = None
        elif tag.startswith('[growtype ') and tag != '[growtype name]':
            grow = int(tag[-2])
            scope = ('growtype', grow)
        elif tag in ('[awakening 1]', '[awakening 2]'):
            scope = ('growtype', grow, 'awakening', int(tag[-2]))
        key_scope = scope
        if tag == '[awakening name]':
            key_scope = ('growtype', grow)
        elif tag in ('[job]', '[growtype name]', '[width]', '[jump speed]', '[body image path]') or 'motion]' in tag or 'motion ' in tag or tag.endswith(' info]') or tag in ('[weapon wav]', '[upgrade weapon attack power rate]'):
            key_scope = ()
        if tag == '[weapon wav]':
            key_scope = ('weapon wav', wav)
            wav += 1
        key = (*key_scope, tag)
        if key in result:
            raise AssertionError(f'duplicate independent source record: {key}')
        result[key] = normalized(values)
    return result


def document_declarations(doc):
    """把 Rust 的完整结构还原为声明集合，逐项比较以检查遗漏、层级和数值。"""
    result = {('[job]',): [text_token(doc['job'])],
              ('[growtype name]',): list(map(text_token, doc['growtype_names'])), ('[width]',): doc['width']}

    def attributes(scope, values):
        """展开一段属性，区分缺省字段、显式空列表及重复技能编号。"""
        for tag, value in values['values'].items():
            result[(*scope, tag)] = [value]
        for key, tag in [('skills', '[skill]'), ('awakening_skills', '[awakening skill]')]:
            if values[key] is not None:
                result[(*scope, tag)] = [item for row in values[key] for item in (row['skill'], row['level'])]
        if values['categories'] is not None:
            result[(*scope, '[category]')] = list(map(text_token, values['categories']))
        if values['module_damage_rate'] is not None:
            result[(*scope, '[module damage rate]')] = values['module_damage_rate']

    if doc['jump_speed'] is not None:
        result[('[jump speed]',)] = [doc['jump_speed']]
    if doc['body_image_path'] is not None:
        result[('[body image path]',)] = [text_token(doc['body_image_path'])]
    if doc['initial'] is not None:
        result[('initial', '[initial value]')] = []
        attributes(('initial',), doc['initial'])
    for grow, values in doc['growtypes'].items():
        scope = ('growtype', int(grow))
        result[(*scope, f'[growtype {grow}]')] = []
        attributes(scope, values['attributes'])
        if values['awakening_names'] is not None:
            result[(*scope, '[awakening name]')] = list(map(text_token, values['awakening_names']))
        for awakening, block in values['awakenings'].items():
            child = (*scope, 'awakening', int(awakening))
            result[(*child, f'[awakening {awakening}]')] = []
            attributes(child, block)
    for paths in (doc['motions'], doc['attack_info']):
        for tag, declaration in paths.items():
            result[(tag,)] = list(map(text_token, declaration['paths'] if declaration['kind'] == 'list' else [declaration['path']]))
    for index, values in enumerate(doc['weapon_wav']):
        result[('weapon wav', index, '[weapon wav]')] = list(map(text_token, values))
    if doc['weapon_hit_info'] is not None:
        result[('[weapon hit info]',)] = [item for row in doc['weapon_hit_info'] for item in
            (text_token(row['attack_type']), text_token(row['blood']), row['integer_parameter'], *row['float_parameters'])]
    if doc['weapon_skill_info'] is not None:
        result[('[weapon skill info]',)] = [value for row in doc['weapon_skill_info'] for value in row['parameters']]
    if doc['upgrade_weapon_attack_power_rate'] is not None:
        result[('[upgrade weapon attack power rate]',)] = [value for pair in doc['upgrade_weapon_attack_power_rate'] for value in pair]
    return {key: normalized(values) for key, values in result.items()}


class ChrTests(unittest.TestCase):
    """由独立来源数据和异常档案驱动验证，拒绝过时样例兼容回退。"""

    @classmethod
    def setUpClass(cls):
        """装入完整运行归档，测试不提取或改写来源客户端脚本。"""
        cls.pvf = ROOT / 'dnf-client/Script.pvf'
        cls.archive = Archive(cls.pvf.read_bytes())
        cls.names = sorted(path for path in cls.archive.by_path if path.startswith('character/') and path.endswith('.chr'))

    def test_every_declaration_in_all_six_active_files(self):
        """对六个实际档案的所有值、空占位、引用和成长层级进行完整比较。"""
        self.assertEqual(len(self.names), 6)
        for name in self.names:
            with self.subTest(name=name):
                expected = source_declarations(self.archive.read(name).decode('cp949'))
                actual = document_declarations(json.loads(call('chr', self.pvf, name).stdout))
                self.assertEqual(actual, expected)

    def test_outdated_sample_is_rejected(self):
        """旧样例的四个转职名不满足当前五项布局，明确失败而非补一个名字。"""
        error = call('chr', self.pvf, 'sample/charactersample.chr', ok=False).stderr.decode()
        self.assertIn('[growtype name]', error)
        self.assertIn('expected 5 parameters, found 4', error)

    def test_motion_declarations_preserve_attribute_section(self):
        """按原解析器的段指针生命周期，路径穿插不能丢失初始、成长或觉醒段。"""
        body = '[initial value] [hp max] 180 [rest motion] `rest.ani` [mp max] 140 '
        body += '[growtype 2] [physical attack] 2 [attack info] `a.atk` [/attack info] '
        body += '[magical attack] 3 [awakening 1] [hp max] 4 [jump motion] `jump.ani` '
        body += '[mp max] 5 [awakening name] `one` `two`'
        doc = self.inspect(body)
        self.assertEqual(doc['initial']['values'], {'[hp max]': 180, '[mp max]': 140})
        grow = doc['growtypes']['2']
        self.assertEqual(grow['attributes']['values'], {'[physical attack]': 2, '[magical attack]': 3})
        self.assertEqual(grow['awakenings']['1']['values'], {'[hp max]': 4, '[mp max]': 5})

    def test_native_integer_reader_truncates_float_and_accepts_hex(self):
        """原公共读取器接受浮点并向零截断，十六进制保留有符号位模式。"""
        doc = self.inspect('[jump speed] 95.9')
        self.assertEqual(doc['jump_speed'], 95)
        self.assertEqual(self.inspect('[jump speed] 0xFFFFFFFF')['jump_speed'], -1)
        self.assertEqual(self.inspect('[jump speed] -2.9')['jump_speed'], -2)

    def inspect(self, body, *query, ok=True):
        """在独占临时 PVF 中测试完整解析或路径查询，不修改项目运行归档。"""
        with tempfile.TemporaryDirectory(prefix='chr-test-') as folder:
            path = Path(folder) / 'fixture.pvf'
            path.write_bytes(fixture([('character/test/test.chr', (BASE + body).encode('ascii'))]))
            result = call('chr-path' if query else 'chr', path, 'character/test/test.chr', *query, ok=ok)
            return json.loads(result.stdout) if ok else result.stderr.decode()

    def test_exe_resistance_table_and_source_absent_fields(self):
        """由 EXE 的实际表项构造输入，覆盖当前档案没有使用的抗性、类别和初始修正。"""
        evidence = json.loads((ROOT / 'docs/pvf-script/evidence/chr-exe.json').read_text(encoding='utf-8'))
        tags = [row['tag'] for row in evidence['resistance_table']]
        body = '[initial value] ' + ' '.join(f'{tag} -2.5' for tag in tags)
        body += ' [HP regen speed] 0.5 [category] `[human]` `[human]` [/category] [module damage rate] 1 2 3 4'
        doc = self.inspect(body)
        self.assertEqual({tag.lower(): -2.5 for tag in tags}, {tag: value for tag, value in doc['initial']['values'].items() if tag != '[hp regen speed]'})
        self.assertEqual(doc['initial']['categories'], [{'kind': 'literal', 'text': '[human]'}] * 2)
        self.assertEqual(doc['initial']['module_damage_rate'], [1, 2, 3, 4])

    def test_empty_paths_lists_repeated_wav_and_independent_indexes(self):
        """空字符串不删位，声音空块不删行，动作与攻击信息表独立查询。"""
        body = '[waiting motion] `` [attack motion] `A.ani` `` `A.ani` [/attack motion] [etc motion] `B.ani` [/etc motion] [etc attack info] `C.atk` `D.atk` [/etc attack info] [weapon wav] [/weapon wav] [weapon wav] `WAV` [/weapon wav]'
        doc = self.inspect(body)
        self.assertEqual(len(doc['motions']['[attack motion]']['paths']), 3)
        self.assertEqual(doc['weapon_wav'], [[], [{'kind': 'literal', 'text': 'WAV'}]])
        self.assertIsNone(self.inspect(body, 'motion', '[waiting motion]'))
        self.assertIsNone(self.inspect(body, 'motion', '[attack motion]', 1))
        self.assertEqual(self.inspect(body, 'motion', '[attack motion]', 2), 'character/test/a.ani')
        self.assertEqual(self.inspect(body, 'attack', '[etc attack info]', 1), 'character/test/d.atk')
        for query in [('motion', '[attack motion]'), ('motion', '[attack motion]', 3), ('motion', '[waiting motion]', 0), ('motion', '[etc motion]', 1), ('motion', '[typo]')]:
            with self.subTest(query=query):
                self.inspect(body, *query, ok=False)
        self.assertIsNone(self.inspect('', 'motion', '[jump motion]'))
        self.assertIsNone(self.inspect('', 'attack', '[attack info]', 0))
        self.inspect('', 'motion', '[jump motion]', 0, ok=False)
        self.inspect('', 'attack', '[attack info]', ok=False)

    def test_string_references_are_retained_and_never_used_as_paths(self):
        """字符串引用完整保存表号与键名，未解析引用不能被当作实际 ANI 文件名。"""
        doc = self.inspect('[rest motion] <7::rest> [body image path] <8::skin>')
        self.assertEqual(doc['motions']['[rest motion]']['path'], dict(kind='reference', table=7, key='rest'))
        self.assertIn('unresolved CHR string reference', self.inspect('[rest motion] <7::rest>', 'motion', '[rest motion]', ok=False))

    def test_current_reader_shapes_and_errors(self):
        """拒绝错位分段、重复、未知标签、非有限值和旧版参数形状，并保留错误行。"""
        invalid = [
            '[unknown] 1', '[initial value] [deelement resistance] 1',
            '[initial value] [deadlystrike resistance] 1', '[HP MAX] 1',
            '[initial value] [initial value]', '[growtype 1] [growtype 1]',
            '[awakening 1]', '[awakening name] `a` `b`',
            '[growtype 2] [awakening 1] [awakening 1]',
            '[initial value] [HP MAX]', '[initial value] [HP MAX] 1 2',
            '[initial value] [HP MAX] 1 [HP MAX] 2',
            '[initial value] [HP MAX] nan', '[initial value] [HP MAX] inf',
            '[initial value] [HP MAX] 1e100',
            '[initial value] [skill] 1 [/skill]', '[initial value] [awakening skill] [/awakening skill]',
            '[initial value] [module damage rate] 1 2 3',
            '[attack motion] `a`', '[attack motion] `a` [/etc motion]',
            '[rest motion] `a` `b`', '[rest motion] <x::rest>', '[rest motion] <1::>',
            '[rest motion] `a` [rest motion] `b`', '[/attack motion]',
            '[weapon hit info] `[cut]` `[blood]` 90 1 [/weapon hit info]',
            '[weapon hit info] `[unknown]` `[blood]` 90 1 0 0 [/weapon hit info]',
            '[weapon skill info] 1 2 3 [/weapon skill info]',
            '[upgrade weapon attack power rate] 1 2 [/upgrade weapon attack power rate]',
        ]
        for body in invalid:
            with self.subTest(body=body):
                error = self.inspect('\n' + body, ok=False)
                self.assertIn('line', error)

    def test_duplicate_skill_ids_zero_levels_and_awakening_ownership(self):
        """保留重复技能和零等级，两个转职下的同名觉醒属性不会互相覆盖。"""
        doc = self.inspect('[initial value] [skill] 1 0 1 2 [/skill] [growtype 2] [HP MAX] 3 [awakening 1] [HP MAX] 4 [awakening skill] [/awakening skill] [growtype 3] [awakening 1] [HP MAX] 5')
        self.assertEqual(doc['initial']['skills'], [dict(skill=1, level=0), dict(skill=1, level=2)])
        self.assertEqual(doc['growtypes']['2']['attributes']['values']['[hp max]'], 3)
        self.assertEqual(doc['growtypes']['2']['awakenings']['1']['values']['[hp max]'], 4)
        self.assertEqual(doc['growtypes']['2']['awakenings']['1']['awakening_skills'], [])
        self.assertEqual(doc['growtypes']['3']['awakenings']['1']['values']['[hp max]'], 5)

    def test_real_basic_motion_and_attack_paths(self):
        """核对用户后续需要的站立、移动、奔跑、跳跃和普通攻击引用，不宣称行为实现。"""
        name = 'character/swordman/swordman.chr'
        doc = json.loads(call('chr', self.pvf, name).stdout)
        for tag, index in [('[waiting motion]', None), ('[move motion]', None), ('[dash motion]', None), ('[jump motion]', None), ('[jumpattack motion]', None), ('[attack motion]', 0), ('[attack motion]', 2)]:
            extra = [] if index is None else [index]
            actual = json.loads(call('chr-path', self.pvf, name, 'motion', tag, *extra).stdout)
            declaration = doc['motions'][tag]
            text = declaration['path']['text'] if index is None else declaration['paths'][index]['text']
            self.assertEqual(actual, 'character/swordman/' + text.lower())
            self.assertIn(actual, self.archive.by_path)
        for tag, index in [('[jumpattack info]', None), ('[dashattack info]', None), ('[attack info]', 2)]:
            extra = [] if index is None else [index]
            actual = json.loads(call('chr-path', self.pvf, name, 'attack', tag, *extra).stdout)
            self.assertIn(actual, self.archive.by_path)


if __name__ == '__main__':
    unittest.main()
