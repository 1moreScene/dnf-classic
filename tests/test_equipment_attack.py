"""普通装备攻击元素与命中修正：原 EXE、正式穿脱、重复安装及真实控制端扣血回归。"""
import itertools
import json
import math
import os
import struct
import sys
import subprocess
import unittest
from pathlib import Path

from reference_equipment_attack_exe import OriginalEquipmentAttack
from test_character_attack_info import f32_tree, source_tokens
from test_equipment_stats import item

ROOT = Path(__file__).resolve().parents[1]
TARGET = ROOT / ('target/game-ui' if os.name == 'nt' else 'target')
PROBE = TARGET / 'debug/examples' / ('equipment_attack_probe.exe' if os.name == 'nt' else 'equipment_attack_probe')
ELEMENTS = ['[fire element]', '[water element]', '[dark element]', '[light element]']


def f32(value):
    """复现每次写回单精度字段的舍入。"""
    return struct.unpack('<f', struct.pack('<f', value))[0]


class EquipmentAttack(unittest.TestCase):
    """共享入口遵守部位、武器应用门、原元素保留、f32 逐条相加及快照恢复。"""

    @classmethod
    def setUpClass(cls):
        """构建无窗口客户端探针，固定同版本 EXE 与注册表审计。"""
        subprocess.run(['cargo', 'build', '--offline', '--locked', '-q', '-p', 'dnf-client',
                        '--example', 'equipment_attack_probe', '--target-dir', TARGET], cwd=ROOT, check=True)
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

    def test_weapon_tables(self):
        """同子类、跨子类、零覆盖、拆卸和损坏都走正式角色入口。"""
        cases = [dict(job=j, steps=[dict(equipment=[item(i)] if i else [], special=True)
                                   for i in ids]) for j, ids in [
            (0, [27114, 0]), (2, [31040, 31090, 31413, 31105, 31076, 31040, 0]), (4, [35356, 0])]]
        cases[0]['steps'].append(dict(equipment=[item(27114, durability=0)], special=True))
        sword, gun, priest = self.probe(cases)
        for row, y in zip(sword, [0.5, None, 0.5]):
            self.assertEqual(row['axes'], [1, self.native.axis_modifier(y)])
        self.assertEqual([row['gun'][8] for row in gun], [35, 25, 0, 25, 25, 35, 25])
        self.assertEqual(gun[4]['gun'][6], 120)
        self.assertEqual(gun[5]['gun'], gun[0]['gun'])
        self.assertEqual(gun[6]['gun'][6], gun[2]['gun'][6])
        self.assertEqual([gun[3]['gun'][i] for i in (0, 4, 5, 9)], [3, 92, 909, 1134])
        self.assertEqual(gun[1]['gun'][0], 5)
        self.assertEqual(priest[0]['wav'], ['APC_PACK_ATK', 'R_APC_PACK_HIT'])
        self.assertEqual(priest[1]['wav'], ['R_CROSS', 'R_CROSS_HIT'])

    def test_attack_instance_clocks(self):
        """重发快照保留实例计时，抽取失败的两条分支不同，子对象字节和运动通过两端回放。"""
        def step(index, slot, rolls):
            """一份正式穿戴快照后提交多次命中。"""
            return dict(equipment=[item(index, slot)], rolls=rolls)
        wrist, axe, party = self.probe([
            dict(job=0, steps=[step(22125, 17, [[4999, 0, 0], [5000, 0, 5]]),
                               step(22125, 17, [[10000, 0, 0], [10001, 0, 4]])]),
            dict(job=4, steps=[step(36266, 9, [[999, 1, 0], [1000, 0, 0], [1000, 1, 5],
                                               [1001, 1, 4], [2001, 1, 0]])]),
            dict(job=0, steps=[dict(equipment=[item(20134, 16)], party=n) for n in (0, 1, 2, 3, 4)] +
                               [dict(equipment=[], party=4)])])
        blocked = self.native.equipment_clock(5000, [(4999, 0), (5000, 1), (10000, 0), (10001, 0)])
        self.assertEqual([r[0] for group in wrist for r in group], [int(not v) for v in blocked])
        self.assertEqual(blocked, [True, False, True, False])
        self.assertEqual([r[0] for r in axe[0]], [0, 0, 1, 1, 0])
        wave, = wrist[1][1][1]
        self.assertEqual(wave['words'], [0x112, 17, 10000, 500, 150, 500, 1000])
        self.assertEqual(wave['index'], 48080)
        self.assertTrue(wave['motion'] and wave['boxes'])
        bolt, = axe[0][3][1]
        self.assertEqual((bolt['index'], bolt['bolts']), (10000, 5))
        # 20134 按装备说明每人 1.5%，空队按单人。卸下后不再保留任一速度。
        self.assertEqual([[c['kind'] for c in row] for row in party], [[12, 10]] * 5 + [[]])
        for row, amount in zip(party, [15, 15, 30, 45, 60]):
            self.assertEqual([c['value'] for c in row], [amount, amount])
            self.assertTrue(all(not c['percent'] for c in row))

    def test_equipment_skill_data(self):
        """用 27564 的真实命中与 20132 的 SKL、召唤阵和怪物表核对职业分派。"""
        ids = [21, 22, 23, 24, 25, 44, 45, 46, 47, 76, 77, 78, 79, 80, 82]
        sword, mage = self.probe([
            dict(job=0, steps=[dict(equipment=[item(27564)], current_skill=i) for i in (75, 76, -1)]),
            dict(job=3, skills=[[i, 1] for i in ids], steps=[
                dict(equipment=[item(20132, 16)], summon=i) for i in ids + [11]])])
        self.assertEqual(sword[0]['damage'], sword[2]['damage'])
        self.assertGreater(sword[1]['damage'], sword[0]['damage'])
        self.assertEqual([r[0] for r in mage[:-1]], [60007, 60006, 60008, 60009, 900, 901, 903, 902,
                                                      904, 60021, 60022, 60020, 60023, 60030, 60024])
        self.assertIsNone(mage[-1])

    def test_weapon_attack_fields(self):
        """核对 17 件真实武器的穿脱、损坏回退，另以原 463730 比较应用门和整数回绕。"""
        sources = [dict(slot=slot, elemental_property=None, stuck=0., push_aside=20,
                        lift_up=-3, weakness=[3., 30.]) for slot in (9, 10)]
        cases = [dict(sources=[source], script=f'[weapon damage apply] {apply} '
                      f'[push aside] 2147483640 [lift up] 200 [weakness] {chance} 7')
                 for source, apply, chance in itertools.product(sources, [0, 1], [0, 1, -1])]
        for case, actual in zip(cases, self.probe(cases)):
            expected = self.native.evaluate(source_tokens(case['script'].encode()), case['sources'])
            self.assertEqual(f32_tree(actual), f32_tree(expected))
        groups = [
            (0, [27340, 27528], 20, 0, [0, 0]), (0, [27918, 27954], 30, 0, [0, 0]),
            (1, [29941, 29967], 20, 0, [0, 0]), (2, [32237, 32261], 30, 0, [0, 0]),
            (3, [33651, 33652], 50, 0, [0, 0]), (1, [29346], 0, 35, [0, 0]),
            (0, [27692, 27713], 0, 0, [3, 30]), (2, [31095], 0, 0, [1, 30]), (2, [31115], 0, 0, [2, 20]),
            (3, [34252], 0, 0, [3, 30]), (4, [35969], 0, 0, [3, 20])]
        requests = []
        for job, ids, *_ in groups:
            steps = [[], *[[item(i)] for i in ids], [item(ids[0], durability=0)], []]
            requests.append(dict(job=job, steps=[dict(equipment=e, script='[weapon damage apply] 1')
                                                for e in steps]))
        for (_, ids, push, lift, weak), results in zip(groups, self.probe(requests)):
            for row in results[1:-2]:
                atk = row['attack']
                self.assertEqual((atk['push_aside'], atk['lift_up'], atk['weakness']), (push, lift, weak), ids)
            # 4DCBD0 保留损坏武器的实际子类，4DECC0 仍由该子类补全 CHR 命中资料。
            # 其余所有字段应与空手一致，真正卸下时也要还原 CHR 四项。
            defaults = ('hit_attack_type', 'blood', 'hit_integer', 'hit_scale')
            broken = {**results[0]['attack'], **{key: results[1]['attack'][key] for key in defaults}}
            self.assertEqual(broken, results[-2]['attack'], ids)
            self.assertEqual(results[0]['attack'], results[-1]['attack'], ids)

    def test_weakness_damage(self):
        """原房间随机、当前 HP、怪物类别和地狱怪物标志，包括整除余数和概率失败。"""
        targets = [[seed, 12347, monster] for seed in [0, 123, 0xffffffff]
                   for monster in [None, [0, False], [1, True], [2, False], [3, False], [0, True]]]
        cases = [dict(sources=[], script=f'[weapon damage apply] 1 [weakness] {chance} 30',
                      weakness_targets=targets) for chance in [1, 3, 50, 100]]
        for case, actual in zip(cases, self.probe(cases)):
            self.native.install(source_tokens(case['script'].encode()))
            self.assertEqual(actual, [self.native.weakness(*args) for args in targets])

    def test_weakness_control(self):
        """同一武器只改变房间基准，核对控制端实际 HP 差和非控制端的回放边界。"""
        steps = [dict(equipment=[item(27692)], room_seed=seed, controlling=control)
                 for seed, control in [(123, True), (0, True), (0, False)]]
        steps.append(dict(equipment=[item(27692)], room_seed=0, controlling=True, stuck=True))
        miss, hit, remote, stuck = self.probe([dict(job=0, steps=steps)])[0]
        layers = ['common/hiteffect/animation/weakness_dodge.ani', 'common/hiteffect/animation/weakness.ani']
        self.assertEqual(hit['weakness_layers'], layers)
        self.assertEqual(remote['weakness_layers'], layers)
        self.assertEqual(miss['weakness_layers'], [])
        self.assertEqual(stuck['weakness_layers'], [])
        self.assertEqual(hit['attacks'][0]['weakness'], [3, 30])
        self.native.install(source_tokens(b'[weapon damage apply] 1 [weakness] 3 30'))
        self.assertIsNone(self.native.weakness(123, hit['hp_before'], None))
        extra = self.native.weakness(0, hit['hp_before'], None)
        self.assertEqual(hit['damage'] - miss['damage'], extra)
        self.assertEqual(miss['hp_after'] - hit['hp_after'], extra)
        self.assertIsNone(remote['damage'])
        self.assertEqual(remote['hp_before'], remote['hp_after'])

    def test_hp_changes(self):
        """五件肩甲反复跨越两个端点，比较原插值及动作速度，卸下后恢复。"""
        hp = [100, 51, 50, 49, 30, 10, 5, 30, 51]
        ids = [14126, 14502, 14904, 15302, 15667]
        steps = [dict(equipment=[item(i, 12)], hp=hp) for i in ids]
        steps.extend([dict(equipment=[item(ids[0], 12, durability=0)], hp=hp), dict(equipment=[], hp=hp)])
        result, = self.probe([dict(job=0, steps=steps)])
        # 卸下后仍有职业默认武器倍率。用向下截断的区间反推唯一的整数基数。
        empty = result[-1][0]
        base = [math.ceil(v / m) for v, m in zip(empty[2:5], empty[5:])]
        self.assertTrue(all(int((b + 1) * m) > v for b, v, m in zip(base, empty[2:5], empty[5:])))
        for k, rows in enumerate(result):
            for current, maximum, *values in rows:
                rate = 0.
                if k < len(ids) and current * 2 < maximum:
                    rate = self.native.hp_rate(current, maximum, [50, 2, 10, 10])
                expected = [f32(f32(v) + f32(f32(rate) * f32(.01))) for v in rows[0][5:]]
                self.assertEqual(list(map(f32, values[3:])), expected)
                self.assertEqual(values[:3], [int(v * b) for v, b in zip(expected, base)])
        self.assertEqual(result[-2], result[-1])

    def test_status_control(self):
        """全部 13 条修正经施加者属性、0E 和本地槽。封包保留未乘威力倍率的参数。"""
        rows = [(20135, 16, i, 6, 0) for i in [0, 1, 3, 4, 5, 7, 15, 16]]
        rows += [(22126, 17, i, 0, 40 if i == 11 else 10) for i in [2, 6, 9, 11]]
        rows += [(22130, 17, 11, 6, 20)]
        steps = [dict(equipment=[item(i, slot)], status=status) for i, slot, status, _, _ in rows]
        steps.append(dict(equipment=[], status=11))
        results, = self.probe([dict(job=0, steps=steps)])
        for row, (level, duration, packet, applied) in zip(rows, results):
            self.assertEqual(level, 60 + row[3], row)
            if row[2] in [2, 6, 9, 11]:
                self.assertEqual(packet[0], 100)
                self.assertEqual((duration, applied[0]), self.native.status_values(row[2], 3000, 100, row[4]))
                self.assertEqual(applied[1:], packet[1:])
        self.assertEqual(results[-1], [60, 2999, [100], [100]])

    def test_enchant_weapon_native(self):
        """模式 2 原随机延迟、过期、武器门、树去重和四种武器层颜色与实际 ATK 副本逐帧比较。"""
        cases, expected = [], []
        for name, apply in itertools.product(('fire', 'water', 'dark', 'light'), (0, 1)):
            script = f'[weapon damage apply] {apply} [elemental property] `[water element]`'
            tokens = source_tokens(script.encode())
            element = self.native.condition_element(name)
            delay, _, _ = self.native.enchant(tokens, element, 30000, 0)
            times = [0, delay, delay + 1, 125, 250, 399, 500, 29999, 30000]
            steps = [dict(equipment=[], script=script, now=t) for t in times]
            steps[0].update(enchant=name, duration=30000)
            cases.append(dict(steps=steps))
            expected.append([self.native.enchant(tokens, element, 30000, t)[1:] for t in times])
        for case, rows, native in zip(cases, self.probe(cases), expected):
            for i, (row, (elements, color)) in enumerate(zip(rows, native)):
                self.assertEqual(row['elements'], elements, (case, i))
                self.assertEqual(row['colors'], [color] if color else [], (case, i))
                self.assertEqual(row['count'], int(i < len(rows)-1))
                if i:
                    self.assertEqual(row['previous'], rows[i-1]['elements'])

    def test_enchant_overlap_clear_and_invalid(self):
        """非法枚举与非正持续时间不挂接；相同元素独立到期，房间重置只影响新安装的副本。"""
        steps = []
        for name in ('all', 'none', 'Fire', 'unknown'):
            self.assertNotIn(self.native.condition_element(name), range(4))
            steps.append(dict(enchant=name, duration=1000, now=0))
        steps.extend([dict(enchant='fire', duration=n, now=0) for n in (0, -1)])
        steps.extend([dict(enchant='fire', duration=500, now=0),
                      dict(enchant='light', duration=800, now=100),
                      dict(enchant='fire', duration=500, now=200),
                      dict(now=300), dict(now=500), dict(now=700), dict(now=750, clear=True)])
        for step in steps:
            step.update(equipment=[], script='[weapon damage apply] 1')
        result, = self.probe([dict(steps=steps)])
        self.assertEqual([r['count'] for r in result], [0]*6 + [1, 2, 3, 3, 2, 1, 0])
        self.assertEqual([r['elements'] for r in result[-4:]], [[0, 3], [0, 3], [3], []])
        self.assertEqual(result[-1]['previous'], [3])

    def test_enchant_control_damage(self):
        """有火抗时，延迟后安装的普攻才减伤；过期或非控制端不额外结算。"""
        steps = [dict(equipment=[], now=t) for t in (0, 100, 200, 30000)]
        steps[0].update(enchant='fire', duration=30000)
        steps[2].update(controlling=False)
        before, during, remote, after = self.probe([dict(resistance=[50, 0, 0, 0], steps=steps)])[0]
        self.assertGreater(before['damage'], during['damage'])
        self.assertEqual(before['damage'], after['damage'])
        self.assertIsNone(remote['damage'])
        self.assertEqual(remote['hp_before'], remote['hp_after'])

    def test_goblin_equipment_event(self):
        """实际怪物命中、闪避、重复包和两件注册装备经过本机事件与可靠对等接收。"""
        subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game',
                        '--lib', 'goblin_equipment_attack'], cwd=ROOT, check=True)

    def test_equipment_title_spectrum(self):
        """在同一组真实角色层上检查称号、同步后的武器着色和寿命边界。"""
        subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-client',
                        '--lib', 'equipment_title_spectrum'], cwd=ROOT, check=True)

    def test_enchant_weapon_layers(self):
        """离屏核验普通武器、强化光晕、火属性叠加和取消后的还原。"""
        subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-client',
                        '--lib', 'weapon_layers'], cwd=ROOT, check=True)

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
            # 损坏时 46B7F0 回退攻防和元素，4DCBD0 → 4E4140 仍按原件子类型给 4DECC0 补命中资料。
            hit_fields = ('hit_attack_type', 'blood', 'hit_integer', 'hit_scale')
            broken = [dict(empty, **{k: held[k] for k in hit_fields})
                      for empty, held in zip(result[0]['attacks'], result[1]['attacks'], strict=True)]
            self.assertEqual(dict(result[0], attacks=broken), result[3])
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
        """从原映像与注册表重建元素、攻击和状态字段，哈希及正文必须逐字节相同。"""
        for name in ('equipment_attack_evidence.py', 'equipment_fields_evidence.py'):
            subprocess.run([sys.executable, '-X', 'utf8', '-B',
                            ROOT / 'tools' / name, '--check'], cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
