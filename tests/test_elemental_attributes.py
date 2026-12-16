"""元素属性强化与抗性从 PVF 声明、实例品质、穿脱到实际伤害和 HP 通知的原码回归。"""
import itertools
import json
import random
import struct
import subprocess
import sys
import unittest
from pathlib import Path

from reference_elemental_attributes_exe import FIELDS, OriginalElementalAttributes
from reference_damage_exe import OriginalDamage
from reference_personal_attributes_exe import OriginalPersonalAttributes
from reference_pvf import Archive
from test_character_damage import fixture as damage_fixture
from test_equipment_stats import item
from reference_equipment_stats_exe import section
from test_pvf import decode

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from elemental_attributes_evidence import fields
from item_hover_evidence import variation_machine
from item_script_research import registry

PROBE = ROOT / 'target/game-ui/debug/examples/elemental_attributes_probe.exe'
ELEMENTS = ['[fire element]', '[water element]', '[dark element]', '[light element]']
RESISTANCE = list(FIELDS)[:4]
REINFORCEMENT = list(FIELDS)[5:]
# 顺序取已归档的 44D3AE/466FB0 属性变化证据；数值变化本身仍由原 45B5B0 执行。
GROUPS = [[tag] for tag in ['[hp max]', '[mp max]', '[physical attack]', '[physical defense]', '[magical attack]', '[magical defense]',
                          '[equipment physical attack]', '[equipment physical defense]', '[equipment magical attack]', '[equipment magical defense]']]
GROUPS += [RESISTANCE, ['[all elemental resistance]'],
           [f'[{name} resistance]' for name in ['slow', 'freeze', 'poison', 'stun', 'curse', 'blind', 'lightning', 'stone', 'sleep',
                                               'burn', 'weakness', 'bleeding', 'haste', 'bless', 'element', 'confuse', 'hold']],
           ['[all activestatus resistance]'], REINFORCEMENT]


def script(slot, values, suffix=''):
    """隔离内存注册项不带图像或动作；只用于声明整数边界，不进入游戏素材或账号。"""
    return ('[name] `fixture` [icon] `Item/fixture.img` 0 [usable job] `[all]` [/usable job] '
            f'[equipment type] `{slot}` 0 [attach type] `[free]` [move wav] `CLOTH_TOUCH`\n' +
            '\n'.join(f'{tag} {value}' for tag, value in values.items()) + '\n' + suffix)


def attack(elements, kind='[physic]', weapon=1, damage=300, absolute=0):
    """明确的 ATK 输入覆盖元素组合，不让属性强化反向生成元素声明。"""
    return (f'[attack type] `{kind}` [weapon damage apply] {weapon} [damage] {damage} [absolute damage] {absolute} '
            '[damage reaction] `[none]` ' + ' '.join(f'[elemental property] `{ELEMENTS[i]}`' for i in elements))


def panel_source(attributes):
    """原 A07430 夹具读取实际属性存储，不把 Rust 已格式化的面板数字当期待值。"""
    result = dict(attributes)
    result['weapon_attack'] = [value['base'] for value in attributes['weapon_attack']]
    result['multipliers'] = {tag: value['multiplier'] for tag, value in attributes['values'].items()}
    return result


class ElementalAttributes(unittest.TestCase):
    """原读取器、安装循环、封送循环和完整伤害函数分别闭合，正式会话另验来源及恢复。"""

    @classmethod
    def setUpClass(cls):
        """构建无窗口探针并复用固定版本的原 CPU、PVF、品质及个人属性消费者。"""
        subprocess.run(['cargo', 'build', '--offline', '--locked', '-q', '-p', 'dnf-client', '--features', 'probe',
                        '--example', 'elemental_attributes_probe', '--target-dir', 'target/game-ui'], cwd=ROOT, check=True)
        cls.native = OriginalElementalAttributes()
        cls.damage = OriginalDamage()
        cls.panel = OriginalPersonalAttributes()
        cls.variation = variation_machine()
        cls.archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        cls.evidence = json.loads((ROOT / 'docs/pvf-script/evidence/elemental-attributes-exe.json').read_text('utf8'))
        numbers = list(map(int, cls.archive.read('equipment/oldequipmentstatinfolist.dat').split()))
        cls.old = {numbers[i]: numbers[i + 1:i + 34] for i in range(0, len(numbers), 34)}
        etc = decode(cls.archive.read('etc/etcparameter.etc'))[1]
        variation = section(etc, 'stat random variation')
        cls.rates = [tuple(map(int, variation[i:i + 2])) for i in range(0, 30, 2)]
        formula = list(map(float, section(etc, 'damage fomula constant')))
        cls.divisors = [formula[0], formula[6]]
        cls.paths = {row['id']: row['path'] for row in registry(cls.archive, 'equipment/equipment.lst')}

    def probe(self, cases):
        """一进程多快照只读原归档，声明夹具仅替换进程内注册项并在一行后恢复。"""
        result = subprocess.run([PROBE], input=''.join(json.dumps(case) + '\n' for case in cases),
                                capture_output=True, encoding='utf8', cwd=ROOT, timeout=180)
        self.assertEqual(result.returncode, 0, result.stderr)
        output = list(map(json.loads, result.stdout.splitlines()))
        self.assertEqual(len(output), len(cases))
        return output

    def check_panel(self, projection):
        """显示次序中的光/暗与战斗次序分开，八项数字由原 A07430 直接生成。"""
        expected = self.panel.values(panel_source(projection['attributes']), self.divisors)
        self.assertEqual(projection['panel'], expected[22:30])

    def varied(self, instance):
        """消费顺序来自同版本旧表和十五组参数，随机、插值和舍入都调用原 45B5B0。"""
        records = fields(decode(self.archive.read(self.paths[instance['id']]))[1])
        root = {field['tag']: field['values'] for field in records if not field['scope']}
        return self.varied_values(instance, root)

    def varied_values(self, instance, root):
        """显式词元作为输入，品质的乘法、抽样、插值、舍入和末尾回绕全部执行原码。"""
        values = {tag: int(float(root[tag][0])) for group in GROUPS for tag in group if tag in root}
        original = self.old.get(instance['id'])
        self.variation.write(self.variation.manager, instance['additional'])
        for deferred in (False, True):
            if deferred and original is None:
                break
            index = 0
            for group, (rate, cap) in zip(GROUPS, self.rates):
                for tag in group:
                    later = original is not None and index < len(original) and original[index] == 0
                    index += 1
                    if later == deferred and tag in values:
                        result = self.variation.call(0x45B5B0, 0, values[tag], self.variation.manager, rate, cap, instance['slot'])
                        values[tag] = result if result < 2**31 else result - 2**32
        return {tag: values[tag] for tag in FIELDS if tag in values}

    def test_quality_integer_boundaries_use_original_floating_product(self):
        """品质范围的 FILD/FIMUL 及末尾 ADD 在整数极限不发生 Rust 调试溢出或提前截断。"""
        cases, declared = [], []
        for value, seed in [(16777217, 0), (2147483647, 1), (-2147483648, 2), (2147483646, 0xFFFFFFFF)]:
            values = {tag: value for tag in FIELDS}
            raw = script('[title name]', values)
            worn = item(9000010, 10)
            worn['additional'] = seed
            cases.append(dict(attributes_only=True, fixtures=[dict(id=9000010, script=raw)],
                              steps=[dict(equipment=[], target_equipment=[]), dict(equipment=[worn], target_equipment=[worn])]))
            declared.append((worn, {tag: [str(number)] for tag, number in values.items()}))
        for steps, (instance, root) in zip(self.probe(cases), declared):
            additions = self.varied_values(instance, root)
            for role in ('source', 'target'):
                base = steps[0][role]['attributes']
                expected = self.native.install([base['values'][tag]['base'] for tag in RESISTANCE],
                                               [value['base'] for value in base['elemental_damage']], [additions])
                actual = steps[1][role]['attributes']
                self.assertEqual([actual['values'][tag]['base'] for tag in RESISTANCE], expected['resistance'])
                self.assertEqual([value['base'] for value in actual['elemental_damage']], expected['reinforcement'])

    def test_original_parser_integer_install_and_scope(self):
        """九标签、单精度精度边界及 i32 回绕均保留；条件子段不会进入本人常驻数值。"""
        cases, additions = [], []
        for first, second in [(16777217, -16777216), (2147483647, 1), (-2147483648, -1), (31, -75)]:
            a = {tag: first for tag in FIELDS}
            b = {tag: second for tag in FIELDS}
            fixtures = [dict(id=9000001, script=script('[hat avatar]', a)),
                        dict(id=9000002, script=script('[hair avatar]', b)),
                        dict(id=9000005, script=script('[title name]', {}, '[if] [attack success] 1 [/if] [then] [fire attack] 99999 [/then]'))]
            worn = [item(9000001, 0, durability=0), item(9000002, 1, durability=0)]
            conditional = item(9000005, 10)
            stages = [[], [conditional], worn[:1] + [conditional], worn + [conditional], worn[::-1] + [conditional], []]
            cases.append(dict(attributes_only=True, fixtures=fixtures,
                              steps=[dict(equipment=stage, target_equipment=stage) for stage in stages]))
            additions.append([[], [], [a], [a, b], [a, b], []])
            for tag in FIELDS:
                self.assertEqual(self.native.parse_field(tag, first), first)
        for steps, rows in zip(self.probe(cases), additions):
            for role in ('source', 'target'):
                base = steps[0][role]['attributes']
                resistance = [base['values'][tag]['base'] for tag in RESISTANCE]
                reinforcement = [value['base'] for value in base['elemental_damage']]
                for step, additions in zip(steps, rows):
                    expected = self.native.install(resistance, reinforcement, additions)
                    values = step[role]['attributes']
                    self.assertEqual([values['values'][tag]['base'] for tag in RESISTANCE], expected['resistance'])
                    self.assertEqual([value['base'] for value in values['elemental_damage']], expected['reinforcement'])
                    self.check_panel(step[role])
            self.assertEqual(steps[0], steps[-1])
            self.assertEqual(steps[0], steps[1])
            self.assertEqual(steps[3], steps[4])

    def test_original_dispatch_all_elements_rates_and_boundaries(self):
        """原封送完整四元素循环对照所有掩码、正负倍率、f32 写回和 CRT 越界，不改变属性对象。"""
        cases = []
        values = [0, 1, -1, 16777217, -16777217, 2147483647, -2147483648]
        for mask, value in itertools.product(range(16), values):
            cases.append(dict(dispatch=True, elements=[index for index in range(4) if mask & (1 << index)],
                              source=dict(reinforcement=[value, 17, -31, -value if value != -2147483648 else 0], attack_rates=[1.25, 0.1, -0.5, 2.]),
                              target=dict(resistance=[100, value, -50, 29], resistance_rates=[0.75, 1.1, 1.25, -2.])))
        rng = random.Random(604)
        for _ in range(128):
            cases.append(dict(dispatch=True, elements=[i for i in range(4) if rng.randrange(2)],
                              source=dict(reinforcement=[rng.randrange(-500, 1000) for _ in range(4)], attack_rates=[rng.uniform(-2, 2) for _ in range(4)]),
                              target=dict(resistance=[rng.randrange(-500, 1000) for _ in range(4)], resistance_rates=[rng.uniform(-2, 2) for _ in range(4)])))
        for case, result in zip(cases, self.probe(cases)):
            expected = self.native.dispatch(case['target']['resistance'], case['source']['reinforcement'], case['elements'],
                                            case['target']['resistance_rates'], case['source']['attack_rates'])
            self.assertEqual(result['resistance'], expected, case)

    def test_real_equipment_quality_all_tags_and_snapshot_restore(self):
        """九种真实 EQU 数值经过原品质随机后进入源/目标，损坏与重复详情不会残留或累计。"""
        slots = {'[weapon]': 9, '[title name]': 10, '[coat]': 11, '[shoulder]': 12, '[pants]': 13,
                 '[shoes]': 14, '[waist]': 15, '[amulet]': 16, '[wrist]': 17, '[ring]': 18}
        selected = []
        for tag in FIELDS:
            record = next(row for row in self.evidence['scripts'] if row['family'] == 'equ' and row['equipment_type'] in slots
                          and ('[all]' in row['jobs'] or '[swordman]' in row['jobs'])
                          and any(field['tag'] == tag and not field['scope'] for field in row['fields']))
            selected.append(item(record['id'], slots[record['equipment_type']]))
        cases = []
        for instance in selected:
            stages = [[], [instance], [instance], [dict(instance, durability=0)], [], [dict(instance, additional=0x12345678)]]
            cases.append(dict(steps=[dict(equipment=stage, target_equipment=stage, attack_script=attack(range(4))) for stage in stages]))
        for instance, steps in zip(selected, self.probe(cases)):
            raw = {field['tag']: field['values'] for field in fields(decode(self.archive.read(self.paths[instance['id']]))[1]) if not field['scope']}
            broken = int(raw.get('[durability]', ['0'])[0]) != 0
            for role in ('source', 'target'):
                base = steps[0][role]['attributes']
                for index, step in enumerate(steps):
                    additions = [] if index in (0, 4) or (index == 3 and broken) else [self.varied(dict(instance, additional=0x12345678 if index == 5 else 0))]
                    expected = self.native.install([base['values'][tag]['base'] for tag in RESISTANCE],
                                                   [value['base'] for value in base['elemental_damage']], additions)
                    actual = step[role]['attributes']
                    self.assertEqual([actual['values'][tag]['base'] for tag in RESISTANCE], expected['resistance'], instance)
                    self.assertEqual([value['base'] for value in actual['elemental_damage']], expected['reinforcement'], instance)
                    self.check_panel(step[role])
            self.assertEqual(steps[1]['source'], steps[2]['source'])
            self.assertEqual(steps[1]['target'], steps[2]['target'])
            self.assertEqual(steps[0]['source'], steps[4]['source'])

    def check_damage(self, step):
        """独立运行原封送后再接原 9373F0，期待值不使用 Rust 的有效抗性或计算结果。"""
        data = step['input']
        source = step['source']['attributes']
        target = step['target']['attributes']
        expected = self.native.dispatch([target['values'][tag]['base'] for tag in RESISTANCE],
                                        [value['base'] for value in source['elemental_damage']], data['attack']['elemental_properties'],
                                        [target['values'][tag]['multiplier'] for tag in RESISTANCE],
                                        [value['multiplier'] for value in source['elemental_damage']])
        self.assertEqual(data['defender']['elemental_resistance'], expected)
        case = damage_fixture(data['attack'])
        case['input'] = data
        case['input']['defender']['elemental_resistance'] = expected
        case['environment']['target']['character'].update(hp=step['hp_before'], maximum_hp=step['hp_before'])
        self.assertEqual(step['damage'], self.damage.calculate(case)['result'])
        self.assertEqual(step['hp_after'], max(0, step['hp_before'] - step['damage']['damage']))

    def test_set_and_jewel_resistance_join_actual_damage(self):
        """真实完整套装和已镶嵌徽章共用抗性安装，缺件、拔下来源和重穿都进入实际伤害封送。"""
        master = fields(decode(self.archive.read(self.paths[10020]))[1])
        members = next(row['values'] for row in master if row['tag'] == '[set item]' and not row['scope'])
        slots = {'[coat]': 11, '[shoulder]': 12, '[pants]': 13, '[shoes]': 14, '[waist]': 15}
        worn = []
        for number in map(int, members):
            body = fields(decode(self.archive.read(self.paths[number]))[1])
            kind = next(row['values'][0] for row in body if row['tag'] == '[equipment type]')
            worn.append(item(number, slots[kind]))
        set_values = {row['tag']: int(row['values'][0]) for row in master
                      if row['tag'] in FIELDS and row['scope'] == ['[set ability]']}
        avatar = item(41400, 7, durability=0)
        inlaid = dict(avatar, avatar_sockets=list(struct.pack('<HIHI', 8, 2053, 8, 0) + bytes(18)))
        stages = [[avatar], [inlaid], worn + [inlaid], worn + [inlaid], worn[1:] + [inlaid], [avatar]]
        result, = self.probe([dict(steps=[dict(equipment=[], target_equipment=stage, attack_script=attack(range(4))) for stage in stages])])
        baseline = result[0]['target']['attributes']
        jewel = {'[water resistance]': 10}
        additions = [[], [jewel], [self.varied(instance) for instance in worn] + [set_values, jewel],
                     [self.varied(instance) for instance in worn] + [set_values, jewel],
                     [self.varied(instance) for instance in worn[1:]] + [jewel], []]
        for step, rows in zip(result, additions):
            expected = self.native.install([baseline['values'][tag]['base'] for tag in RESISTANCE],
                                           [value['base'] for value in baseline['elemental_damage']], rows)
            actual = step['target']['attributes']
            self.assertEqual([actual['values'][tag]['base'] for tag in RESISTANCE], expected['resistance'])
            self.check_panel(step['target'])
            self.check_damage(step)
        self.assertEqual(result[2]['target'], result[3]['target'])
        self.assertEqual(result[0]['target'], result[-1]['target'])

    def test_damage_all_masks_physical_magic_and_fixed_attack(self):
        """全部元素组合连接完整原伤害函数；武器应用与固定伤害均消耗已有元素对应的强化/抗性。"""
        fixture = dict(id=9000003, script=script('[hat avatar]', dict(zip(REINFORCEMENT, [60, 20, -10, 5]))))
        target = dict(id=9000004, script=script('[hair avatar]', {'[all elemental resistance]': 30, '[fire resistance]': -70, '[water resistance]': 80}))
        stages = []
        for mask, kind, weapon in itertools.product(range(16), ['[physic]', '[magic]'], [0, 1]):
            stages.append(dict(equipment=[item(fixture['id'], 0, durability=0)], target_equipment=[item(target['id'], 1, durability=0)],
                               attack_script=attack([i for i in range(4) if mask & (1 << i)], kind, weapon)))
        result, = self.probe([dict(fixtures=[fixture, target], steps=stages)])
        for step in result:
            self.check_damage(step)
        for step in result[:4]:
            self.assertEqual(step['input']['attack']['elemental_properties'], [])

    def test_control_stuck_and_hp_packet_boundaries(self):
        """普通直接命中按原码清同步标记，致死即时发原十二字节 HP 正文，非控制端和 STUCK 不扣血。"""
        stages = [dict(equipment=[], target_equipment=[], attack_script=attack([0])),
                  dict(equipment=[], target_equipment=[], attack_script=attack([0]), controlling=False),
                  dict(equipment=[], target_equipment=[], attack_script=attack([0]), stuck=True),
                  dict(equipment=[], target_equipment=[], attack_script=attack([0], absolute=1000000))]
        result, = self.probe([dict(steps=stages)])
        ordinary, remote, stuck, fatal = result
        self.check_damage(ordinary)
        self.assertEqual(ordinary['wire'], [])
        self.assertEqual(ordinary['boundary'], 0)
        self.assertEqual(ordinary['remote_hp'], ordinary['hp_before'])
        for step in (remote, stuck):
            self.assertIsNone(step['damage'])
            self.assertEqual(step['hp_before'], step['hp_after'])
            self.assertEqual(step['wire'], [])
        self.check_damage(fatal)
        self.assertEqual(fatal['hp_after'], 0)
        self.assertEqual(fatal['immediate'], 1)
        self.assertEqual(len(fatal['wire']), 1)
        message, = fatal['wire']
        self.assertEqual(message['opcode'], 0x0C)
        self.assertTrue(message['accepted'])
        self.assertEqual(len(message['body']), 12)
        network, object_id, requested, decrease = struct.unpack('<HHii', bytes(message['body']))
        self.assertEqual((network, object_id), (0x111, 10))
        self.assertEqual(requested, fatal['hp_before'] - fatal['damage']['damage'])
        self.assertEqual(decrease, fatal['damage']['damage'])
        self.assertEqual(fatal['remote_hp'], 0)
        self.assertEqual(fatal['returned'], 0)

    def test_evidence_rebuild(self):
        """声明审计、九字段原地址及完整消费区间必须由同一原文件重建。"""
        subprocess.run([ROOT / '.venv/Scripts/python.exe', '-X', 'utf8', ROOT / 'tools/elemental_attributes_evidence.py', '--check'], cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
