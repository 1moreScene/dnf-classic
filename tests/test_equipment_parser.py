"""用 Python 构造 EQU、核对完整注册表并隔离运行同版本原属性读取分支。"""
import json
import re
import struct
import subprocess
import tempfile
import unittest
from pathlib import Path

from reference_equipment_parser_exe import FIELDS, OriginalEquipmentParser
from reference_pvf import Archive, fixture
from test_pvf import ROOT, call, decode

HEADER = b'''[name] `fixture`
[icon] `Item/test.img` 0
[usable job] `[all]` [/usable job]
[equipment type] `[coat]` 0
[durability] 17
'''


class EquipmentParser(unittest.TestCase):
    """只验证已有机制的直接声明与消费，条件段保留但不执行。"""

    @classmethod
    def setUpClass(cls):
        """构建正式解析工具，全部客户端测试使用无窗口探针。"""
        subprocess.run(['cargo', 'build', '--offline', '--locked', '-q', '-p', 'dnf-tools'], cwd=ROOT, check=True)
        cls.native = OriginalEquipmentParser()

    def document(self, suffix, ok=True):
        """通过真实归档 CRC、词法器和 EQU 入口解析 Python 生成的正文。"""
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'equipment.pvf'
            path.write_bytes(fixture([('test.equ', HEADER + suffix.encode('utf8'))]))
            result = call('equipment', path, 'test.equ', ok=ok)
        return json.loads(result.stdout) if ok else result

    def test_native_parameter_types_and_both_attack_defense_values(self):
        """原分支对照整数、浮点、倍率舍入、负数及攻防两项；数值词法器是明确的夹具边界。"""
        for tag, (_, _, reader, count) in FIELDS.items():
            samples = [[-37, 53][:count], [512, 0][:count]] if reader == 0x899580 else [[1.25], [-2.5]]
            if reader == 0x899E60:
                samples += [[1.5], [-1.25], [5.75]]
            for values in samples:
                with self.subTest(tag=tag, values=values):
                    ability = self.document(tag + ' ' + ' '.join(map(str, values)))['parameters']['ability']
                    if count == 2:
                        actual = ability[tag[1:-1].replace(' ', '_')]
                    elif tag == '[room list move speed rate]':
                        actual = [ability['room_speed']]
                    else:
                        actual = [ability['values' if reader == 0x899580 else 'floats'][tag]]
                    expected = self.native.evaluate(tag, values)
                    self.assertEqual(actual, expected)
                    if reader != 0x899580:
                        self.assertEqual(struct.pack('<f', actual[0]), struct.pack('<f', expected[0]))

    def test_scope_preservation_and_localized_metadata(self):
        """条件、整套和计件数值不能污染常驻属性或工厂耐久，原参数种类和标签拼写保留。"""
        doc = self.document('''[HP MAX] 0x20
[skill levelup] `[common]` 0x2e 1.5 [/skill levelup]
[if] [attack success] 1 [/if]
[then] [HP MAX] 900 [skill levelup] `swordman` 46 7 [/then]
[set ability] [HP MAX] 800 [durability] 0 [/set ability]
[piece set ability] 3 [HP MAX] 700 [/piece set ability]
[skill data up] `[swordman]` 46 `[dungeon]` `[static]` 0 `+` 10 [/skill data up]
[unknown] `42` 42
''')
        ability, fields = doc['parameters']['ability'], doc['parameters']['fields']
        self.assertEqual(ability['values'], {'[hp max]': 32})
        self.assertEqual(ability['skill_levelup'], [['[common]', 46, 1]])
        self.assertEqual(doc['max_durability'], 17)
        hp = next(f for f in fields if f['tag'] == '[hp max]')
        self.assertEqual(hp['spelling'], '[HP MAX]')
        self.assertEqual(hp['values'], ['0x20'])
        unknown = fields[-1]
        self.assertEqual(unknown['values'], ['42', '42'])
        self.assertEqual(unknown['value_kinds'], ['quoted', 'atom'])
        then = next(f for f in fields if f['tag'] == '[then]')
        self.assertEqual(then['children'][-1]['values'], ['swordman', '46', '7'])
        self.assertFalse(then['children'][-1]['closed'])

    def test_attack_and_status_fields(self):
        """区分根段和套装，验证异常尾项宽度、重复记录和两端点的脚本次序。"""
        data = self.document('''[push aside] -30 [lift up] 35
[y move dash speed] 1.25 [hardcoding cooltime] -1
[attack info] `sub/attack.atk`
[int data] -1 12 [/int data]
[custom wav] `A` `B` [/custom wav]
[custom animation] `Title/a.ani` [/custom animation]
[spectrum] 256 -1 2 3 500
[active status control info] `slow` 1 2 3 4 5
[active status control info] `burn` 6 7 8 9 10 11
[change status on change hp]
`[attack speed]` 50 2 10 10
`[move speed]` 70 1 20 3
[/change status on change hp]
[set ability] [push aside] 90 [/set ability]
''')['parameters']
        ability = data['ability']
        self.assertEqual((ability['push_aside'], ability['lift_up']), (-30, 35))
        self.assertEqual(ability['y_move_dash_speed'], 1.25)
        self.assertEqual(data['hardcoding_cooltime'], -1)
        self.assertEqual(data['attack_info'], 'sub/attack.atk')
        self.assertEqual(data['int_data'], [-1, 12])
        self.assertEqual(data['custom_wav'], ['A', 'B'])
        self.assertEqual(data['custom_animation'], ['Title/a.ani'])
        self.assertEqual(data['spectrum'], [[0, 255, 2, 3], 500])
        self.assertEqual(data['set']['abilities']['0']['ability']['push_aside'], 90)
        self.assertEqual(ability['status_controls'], [
            dict(status=0, probability=1, level=2, duration=3, power=None),
            dict(status=9, probability=6, level=7, duration=8, power=9)])
        self.assertEqual(data['hp_changes'], [
            dict(attribute='[attack speed]', points=[[50, 2], [10, 10]]),
            dict(attribute='[move speed]', points=[[70, 1], [20, 3]])])

    def test_malformed_consumed_declarations_fail(self):
        """损坏的已消费字段不能通过跳过标签、丢弃参数或字符串数字悄悄通过。"""
        for suffix in ('[hp max]', '[hp max] `20`', '[hp max] 20 30', '[hp max] NaN',
                       '[push aside] 1 2', '[lift up] `3`', '[y move dash speed] inf',
                       '[attack info] 1', '[attack info] `a` [attack info] `b`',
                       '[hardcoding cooltime] `1`',
                       '[int data] `2` [/int data]', '[spectrum] 1 2 3 4',
                       '[custom animation] 0 [/custom animation]', '[custom wav] `A`',
                       '[active status control info] `burn` 1 2 3 4 5',
                       '[active status control info] `freeze` 1 2 3 4',
                       '[active status control info] `unknown` 1 2 3',
                       '[change status on change hp] `[move speed]` 1 2 3 [/change status on change hp]',
                       '[change status on change hp] `[cast speed]` 1 2 3 4',
                       '[hp max] 2147483648', '[hp max] 20 [hp max] 30',
                       '[equipment physical attack] 20', '[equipment magical defense] 20 30 40',
                       '[stuck] NaN', '[physical critical hit] inf',
                       '[elemental property]', '[elemental property] 0',
                       '[elemental property] `[fire element]` `[water element]`',
                       '[elemental property] `[fire element]` [elemental property] `[water element]`',
                       '[skill levelup] `[swordman]` 46 [/skill levelup]',
                       '[skill levelup] `[unknown]` 46 1 [/skill levelup]',
                       '[skill levelup] `[swordman]` 46 1',
                       '[if] [attack success] 1 [then] [hp max] 900 [/then]',
                       '[set ability] [hp max] 900', '[then] [hp max] 900'):
            with self.subTest(suffix=suffix):
                self.document(suffix, ok=False)

    def test_element_enum_scope_and_shared_helper(self):
        """公共元素枚举严格读取字符串，根、套装和条件来源分开，未知字符串保留原回退四。"""
        for element, text in enumerate(['[fire element]', '[water element]', '[dark element]', '[light element]', 'unknown']):
            doc = self.document(f'''[elemental property] `{text}`
[set ability] [elemental property] `[water element]` [/set ability]
[if] [attack success] 1 [/if]
[then] [elemental property] `[dark element]` [/then]
''')
            self.assertEqual(doc['parameters']['ability']['elemental_property'], element)
            self.assertEqual(doc['parameters']['set']['abilities']['0']['ability']['elemental_property'], 1)

    def test_metadata_types_and_localized_text(self):
        """公共物品说明元数据沿用字符串、图标、整数与本地化引用的实际格式。"""
        doc = self.document('''[name2] <3::name2_fixture>
[weight] 0x100
[price] 12.9
[value] 10
[field image] `Item/FieldImage.img` 9
[extra icon] `Item/mark.img` 2
[extra icon] `Item/mark.img` 3
[attach type] `[sealing]`
[usable period] 0
''')
        fields = doc['parameters']['fields']
        self.assertEqual(next(f for f in fields if f['tag'] == '[name2]')['text'],
                         dict(kind='reference', table=3, key='name2_fixture'))
        self.assertEqual([f['values'][-1] for f in fields if f['tag'] == '[extra icon]'], ['2', '3'])
        for suffix in ('[price] `20`', '[weight] 20 30', '[field image] `Item/FieldImage.img`',
                       '[attach type] 1', '[name2] 20', '[move wav] `A` `B`'):
            with self.subTest(suffix=suffix):
                self.document(suffix, ok=False)

    def test_registered_declarations_and_conditional_skill_form(self):
        """完整注册表进入正式声明校验，真实条件技能形式不误当常驻三元组。"""
        report = json.loads(call('equipment-verify', ROOT / 'dnf-client/Script.pvf').stdout)
        self.assertEqual((report['equipment'], report['avatars'], report['parameters']), (24332, 12513, 11819))
        self.assertEqual(len(report['ability_tags']), 57)
        for tag, count in [('[push aside]', 10), ('[lift up]', 1),
                           ('[active status control info]', 13), ('[y move dash speed]', 1)]:
            self.assertEqual(report['ability_tags'][tag], count)
        self.assertEqual(report['retained_tags']['[then]'], 1109)
        path = 'equipment/character/swordman/weapon/ssword/sswd_sajinchamsa.equ'
        doc = json.loads(call('equipment', ROOT / 'dnf-client/Script.pvf', path).stdout)
        self.assertEqual(doc['parameters']['ability']['skill_levelup'], [])
        clauses = [f for f in doc['parameters']['fields'] if f['tag'] == '[then]']
        self.assertEqual(len(clauses), 4)
        self.assertEqual([f['children'][-1]['values'][0] for f in clauses], ['swordman'] * 4)

    def test_evidence_rebuild(self):
        """重建每个原分支的字符串、读取次数、字段偏移及字节摘要。"""
        subprocess.run([ROOT / '.venv/Scripts/python.exe', '-X', 'utf8',
                        ROOT / 'tools/equipment_parser_evidence.py', '--check'], cwd=ROOT, check=True)

    def test_existing_runtime_consumers(self):
        """真实称号的城镇速度和普通装备技能走公共消费入口，重复装载不累计。"""
        from test_equipment_stats import EquipmentStats, item
        EquipmentStats.setUpClass()
        probe = EquipmentStats()
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        evidence = json.loads((ROOT / 'docs/pvf-script/items/evidence.json').read_text(encoding='utf8'))
        examples = evidence['groups']['equ']['tags']['[room list move speed rate]']['examples']
        title = examples[0]['ids'][0]
        rate = float(examples[0]['arguments'][0])
        skills = evidence['groups']['equ']['tags']['[skill levelup]']['examples'][0]
        neck = skills['ids'][0]
        parameters = skills['arguments']
        case = dict(job=1, level=60, equipment=[item(title, 10), item(neck, 16)])
        first, empty, again = probe.probe([case, dict(job=1, level=60, equipment=[]), case])
        self.assertEqual(first, again)
        self.assertEqual(first['equipment_effects']['room_speed'], struct.unpack('<f', struct.pack('<f', rate))[0])
        self.assertIn([1, int(parameters[1]), int(parameters[2])], first['equipment_effects']['skills'])
        self.assertEqual(empty['equipment_effects'], dict(room_speed=0., skills=[]))
        anti_evil = {}
        for instance, example in [(case['equipment'][0], examples[0]), (case['equipment'][1], skills)]:
            text = decode(archive.read(example['path']))[1]
            match = re.search(r'\[anti evil\]\s*([+-]?\d+)', text, re.I)
            anti_evil[instance['slot']] = int(match[1]) if match else 0
        probe.check_attacks(first, anti_evil)


if __name__ == '__main__':
    unittest.main()
