"""普通装备攻击元素与命中修正：原 EXE、正式穿脱、重复安装及真实控制端扣血回归。"""
import itertools
import json
import struct
import subprocess
import unittest
from pathlib import Path

from reference_equipment_attack_exe import OriginalEquipmentAttack
from test_character_attack_info import f32_tree, source_tokens
from test_equipment_stats import item

ROOT = Path(__file__).resolve().parents[1]
PROBE = ROOT / 'target/game-ui/debug/examples/equipment_attack_probe.exe'
ELEMENTS = ['[fire element]', '[water element]', '[dark element]', '[light element]']


class EquipmentAttack(unittest.TestCase):
    """共享入口遵守部位、武器应用门、原元素保留、f32 逐条相加及快照恢复。"""

    @classmethod
    def setUpClass(cls):
        """构建无窗口客户端探针，固定同版本 EXE 与注册表审计。"""
        subprocess.run(['cargo', 'build', '--offline', '--locked', '-q', '-p', 'dnf-client',
                        '--example', 'equipment_attack_probe', '--target-dir', 'target/game-ui'], cwd=ROOT, check=True)
        cls.native = OriginalEquipmentAttack()
        cls.evidence = json.loads((ROOT / 'docs/pvf-script/evidence/equipment-attack-exe.json').read_text('utf8'))

    def probe(self, cases):
        """同一进程复用正式 PVF 和注册表，禁止窗口操作或写入账号库存。"""
        result = subprocess.run([PROBE], input=''.join(json.dumps(case) + '\n' for case in cases),
                                capture_output=True, encoding='utf8', cwd=ROOT, timeout=180)
        self.assertEqual(result.returncode, 0, result.stderr)
        output = list(map(json.loads, result.stdout.splitlines()))
        self.assertEqual(len(output), len(cases))
        return output

    def test_native_install_gates_and_float_order(self):
        """23 部位、应用开关、五种元素、独立 ATK、去重及逐来源舍入均与原完整函数比较。"""
        cases = []
        for slot, apply, element in itertools.product(range(23), (0, 1), range(5)):
            cases.append(dict(script=f'[weapon damage apply] {apply} [elemental property] `[water element]` [stuck] 0.1',
                              sources=[dict(slot=slot, elemental_property=element, stuck=-0.3)]))
        cases.extend([
            dict(script='[weapon damage apply] 1 [elemental property] `[fire element]`', sources=[
                dict(slot=9, elemental_property=0, stuck=0.1),
                dict(slot=9, elemental_property=2, stuck=-0.3),
                dict(slot=9, elemental_property=4, stuck=0.1)]),
            dict(script='[stuck] 16777216', sources=[dict(slot=slot, elemental_property=None, stuck=stuck)
                 for slot, stuck in [(9, 1.), (10, -16777216.), (11, 0.3)]]),
        ])
        for case, actual in zip(cases, self.probe(cases)):
            expected = self.native.evaluate(source_tokens(case['script'].encode()), case['sources'])
            self.assertEqual(f32_tree(actual), f32_tree(expected), case)

    def test_registered_elements_and_native_enum(self):
        """实际注册的元素声明全部进入同一个公共读取/追加入口，未知枚举不能清除原 ATK 元素。"""
        cases = []
        for record in self.evidence['equipment']:
            self.assertEqual(record['equipment_type'], '[weapon]')
            for declaration in record['elements']:
                self.assertEqual(declaration['scope'], [])
                text = declaration['values'][0][1:-1]
                element = self.native.element(text)
                self.assertIn(element, range(4))
                cases.append(dict(script='[weapon damage apply] 1',
                                  sources=[dict(slot=9, elemental_property=element, stuck=0.)]))
        self.assertEqual(len(cases), 335)
        for case, actual in zip(cases, self.probe(cases)):
            self.assertEqual(actual['elemental_properties'], [case['sources'][0]['elemental_property']])
        for text in ('[no element]', '[FIRE ELEMENT]', 'unknown'):
            self.assertEqual(self.native.element(text), 4)

    def test_session_wear_damage_and_restore(self):
        """六职业四元素穿脱、损坏、原样详情及重复 ATK 安装从实际注册资料恢复，不累计。"""
        jobs = ['[swordman]', '[fighter]', '[gunner]', '[mage]', '[priest]', '[at gunner]']
        cases, selected = [], []
        for job in range(6):
            for element in range(4):
                record = next(record for record in self.evidence['equipment']
                              if jobs[job] in record['jobs']
                              and record['elements'][0]['values'] == ['`' + ELEMENTS[element] + '`'])
                worn = item(record['id'])
                steps = [[], [worn], [worn], [dict(worn, durability=0)], [], [worn]]
                cases.append(dict(job=job, steps=[dict(equipment=step) for step in steps]))
                selected.append(element)
        for case, element, result in zip(cases, selected, self.probe(cases)):
            for index, step in enumerate(result):
                self.assertEqual(step['attacks'][0], step['attacks'][1])
                self.assertEqual(step['attacks'][2], step['attacks'][3])
                self.assertEqual(step['attacks'][4], step['attacks'][5])
                for attack_index, attack in enumerate(step['attacks']):
                    expected = set(result[0]['attacks'][attack_index]['elemental_properties'])
                    if index in (1, 2, 5) and attack['weapon_damage_apply']:
                        expected.add(element)
                    expected = sorted(expected)
                    self.assertEqual(attack['elemental_properties'], expected, (case['job'], element, index))
                self.assertTrue(step['received'])
                self.assertIsNotNone(step['damage'])
                self.assertEqual(step['hp_after'], max(0, step['hp_before'] - step['damage']))
            self.assertEqual(result[0], result[3])
            self.assertEqual(result[0], result[4])
            self.assertEqual(result[1], result[2])
            self.assertEqual(result[1], result[5])

    def test_element_damage_and_control_endpoint(self):
        """相同装备面对不同元素抗性改变真实扣血；非控制端只接收反馈，不自行扣血。"""
        record = next(record for record in self.evidence['equipment'] if '[swordman]' in record['jobs']
                      and record['elements'][0]['values'] == ['`[fire element]`'])
        steps = [dict(equipment=[item(record['id'])]), dict(equipment=[item(record['id'])], controlling=False)]
        cases = [dict(job=0, resistance=[fire, 0, 0, 0], steps=steps) for fire in (-50, 0, 50)]
        results = self.probe(cases)
        self.assertGreater(results[0][0]['damage'], results[1][0]['damage'])
        self.assertGreater(results[1][0]['damage'], results[2][0]['damage'])
        for _, remote in results:
            self.assertTrue(remote['received'])
            self.assertIsNone(remote['damage'])
            self.assertEqual(remote['hp_before'], remote['hp_after'])
            self.assertEqual(remote['hp_outputs'], 0)

    def test_set_and_jewel_stuck_install_once(self):
        """真实套装、徽章孔序与单件共同进入原 f32 追加链，卸下或损坏后下一次攻击恢复。"""
        worn = [item(number, slot) for number, slot in [(10885, 11), (14876, 12), (12885, 13), (18881, 14), (16876, 15)]]
        avatar = item(41400, 7, durability=0)
        avatar['avatar_sockets'] = list(struct.pack('<HIHI', 8, 2530000, 8, 0) + bytes(18))
        steps = [[], worn, worn + [avatar], worn + [avatar], [dict(worn[0], durability=0)] + worn[1:] + [avatar], []]
        result, = self.probe([dict(job=0, steps=[dict(equipment=step) for step in steps])])
        self.assertTrue(any(source['slot'] == 11 and source['stuck'] == -1 for source in result[1]['sources']))
        self.assertTrue(any(source['slot'] == 7 and abs(source['stuck'] + 0.3) < 0.00001 for source in result[2]['sources']))
        self.assertFalse(any(source['slot'] == 11 and source['stuck'] == -1 for source in result[4]['sources']))
        for step in result:
            for index, raw in enumerate(step['base_attacks']):
                tokens = ['[weapon damage apply]', int(raw['weapon_damage_apply']), '[stuck]', raw['stuck']]
                for element in raw['elemental_properties']:
                    tokens += ['[elemental property]', ELEMENTS[element]]
                expected = self.native.evaluate(tokens, step['sources'])
                for attack in step['attacks'][index * 2:index * 2 + 2]:
                    self.assertEqual(struct.pack('<f', attack['stuck']), struct.pack('<f', expected['stuck']))
                    self.assertEqual(attack['elemental_properties'], expected['elemental_properties'])
        self.assertEqual(result[2], result[3])
        self.assertEqual(result[0], result[-1])

    def test_evidence_rebuild(self):
        """证据从原映像和全部注册元素装备重建，哈希及正文必须逐字节相同。"""
        subprocess.run([ROOT / '.venv/Scripts/python.exe', '-X', 'utf8',
                        ROOT / 'tools/equipment_attack_evidence.py', '--check'], cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
