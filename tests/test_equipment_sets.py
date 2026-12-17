"""原指令、完整注册表和生产属性/伤害入口交叉验证普通装备套装。"""
import itertools
import json
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

from reference_equipment_sets_exe import OriginalEquipmentSets
from reference_pvf import Archive, fixture
from test_equipment_stats import item
from test_item_sets import parse, reference
from test_pvf import ROOT, call, decode

PYTHON = ROOT / '.venv/Scripts/python.exe'
PROBE = ROOT / 'target/debug/examples/equipment_sets_probe.exe'


def script(number, definition):
    """由受控输入写出原 EQU 结构，测试数值不作为任何生产默认值。"""
    slots = json.loads((ROOT / 'docs/pvf-script/evidence/equipment-exe.json').read_text('utf8'))['slots']
    body = (f'[name] `fixture {number}`\n[icon] `Item/test.img` 0\n'
            f'[usable job] `[all]` [/usable job]\n[equipment type] `{slots[definition["slot"]]["name"]}` 0\n'
            f'[durability] {definition.get("durability", 0)}\n')
    if 'part' in definition:
        body += f'[part set index] {definition["part"]}\n'
    if 'master' in definition:
        body += f'[set item master] {definition["master"]}\n'
    if definition.get('members'):
        body += '[set item] ' + ' '.join(map(str, definition['members'])) + ' [/set item]\n'
    for count in definition.get('counts', []):
        tag = 'piece set ability' if count else 'set ability'
        body += f'[{tag}] ' + (str(count) if count else '') + f' [HP MAX] {count + 17} [/{tag}]\n'
    return body.encode('utf8')


def archive_fixture(definitions, parts):
    """构造可由正式 Catalog 装载的最小归档，不修改项目或来源 PVF。"""
    # 注册表同时装载附魔师，沿用同一版本的副职业目录和 EXJ。
    source = Archive.open(ROOT / 'dnf-client/Script.pvf')
    jobs = source.read('character/expertjob.lst')
    enchanter = 'character/' + dict(re.findall(r'(\d+)\s+\x60([^\x60]+)\x60', decode(jobs)[1]))['1'].lower().replace('\\', '/')
    entries = [('equipment/equipment.lst', '\n'.join(f'{n} `{n}.equ`' for n in definitions).encode()),
               ('character/expertjob.lst', jobs), (enchanter, source.read(enchanter)),
               ('stackable/stackable.lst', b'\xef\xbb\xbf// fixture\n')]
    part_text = '// fixture\n'
    slots = json.loads((ROOT / 'docs/pvf-script/evidence/equipment-exe.json').read_text('utf8'))['slots']
    for key, part in parts.items():
        part_text += f'[equipment part set] {key} `part{key}.equ`\n'
        part_text += '\n'.join(f'`part` `{slots[s]["name"]}` 0 0' for s in part['slots'])
        part_text += '\n[/equipment part set]\n'
        body = '[set name] `fixture`\n'
        for count in part['counts']:
            tag = 'piece set ability' if count else 'set ability'
            body += f'[{tag}] ' + (str(count) if count else '') + f' [HP MAX] 17 [/{tag}]\n'
        entries.append((f'equipment/part{key}.equ', body.encode()))
    entries.append(('etc/equipmentpartset.etc', part_text.encode()))
    entries += [(f'equipment/{n}.equ', script(n, definition)) for n, definition in definitions.items()]
    return fixture(entries)


class EquipmentSets(unittest.TestCase):
    """套装行为以原 CPU 为期待值，真实数据另验累计、消费者及穿脱恢复。"""

    @classmethod
    def setUpClass(cls):
        """一次构建无窗口生产探针和 PVF 工具。"""
        subprocess.run(['cargo', 'build', '--offline', '--locked', '-q', '-p', 'dnf-game',
                        '--example', 'equipment_sets_probe', '-p', 'dnf-tools', '--bin', 'pvf-tool'], cwd=ROOT, check=True)
        cls.native = OriginalEquipmentSets()

    def probe(self, archive, cases, skill_data=False):
        """在同一注册表连续执行快照，严格核对每个结果与返回状态。"""
        result = subprocess.run([PROBE, archive] + (['skill-data'] if skill_data else []), input=''.join(json.dumps(c) + '\n' for c in cases),
                                cwd=ROOT, capture_output=True, encoding='utf8', timeout=120)
        self.assertEqual(result.returncode, 0, result.stderr)
        rows = list(map(json.loads, result.stdout.splitlines()))
        self.assertEqual(len(rows), len(cases))
        return rows

    def test_native_all_combinations(self):
        """实际执行原编号/部位双分支，覆盖整套、精确档位、耐久和非主件，不用说明件数替代。"""
        for kind in ('full', 'piece', 'part', 'part-full'):
            definitions = {100 + slot: dict(slot=slot, durability=10) for slot in (11, 12, 13, 16)}
            numbers = list(definitions)
            parts = {}
            for number, definition in definitions.items():
                if kind.startswith('part'):
                    definition['part'] = 7
                    parts[7] = dict(slots=[16, 11, 12, 13], counts=[0] if kind == 'part-full' else [2, 3, 4])
                elif kind == 'piece' or number == numbers[0]:
                    definition.update(members=numbers, counts=[0] if kind == 'full' else [2, 3, 4])
                else:
                    definition['master'] = numbers[0]
            # 无最大耐久的部件，当前值为零仍需参加原计数。
            definitions[numbers[-1]]['durability'] = 0
            cases = []
            for states in itertools.product((None, 0, 10), repeat=len(numbers)):
                cases.append([item(n, definitions[n]['slot'], durability=value)
                              for n, value in zip(numbers, states) if value is not None])
            cases += [list(reversed(cases[-1])), [], cases[-1]]
            expected = [self.native.evaluate(definitions, c, parts) for c in cases]
            with tempfile.TemporaryDirectory() as directory:
                archive = Path(directory) / 'sets.pvf'
                archive.write_bytes(archive_fixture(definitions, parts))
                actual = self.probe(archive, cases)
                skill_expected = [self.native.evaluate(definitions, c, parts, skill_data=True) for c in cases]
                skill_actual = self.probe(archive, cases, skill_data=True)
            self.assertEqual(actual, expected, kind)
            self.assertEqual(skill_actual, skill_expected, kind + ' skill data')
        active = [p for p, _, _ in self.native.objects if self.native.call(0x4f7920, [], receiver=p) & 255]
        self.assertTrue(active)
        self.native.call(0x4f78e0, [0], receiver=active[0])
        self.assertEqual(self.native.call(0x4f7920, [], receiver=active[0]) & 255, 0)

    def test_registered_set_combinations(self):
        """遍历全部真实定义的成员子集；按原精确键对应的承担部件核对，装扮不混入普通套装。"""
        data = reference()
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        paths = {int(n): 'equipment/' + p.lower().replace('\\', '/') for n, p in
                 re.findall(r'(\d+)\s+`([^`]+)`', decode(archive.read('equipment/equipment.lst'))[1])}
        cache = {}

        def full_source(worn):
            """逐实例检查其自身是否声明整套，不用正在查看的定义编号冒充实际承担主件。"""
            for w in worn:
                if w['id'] not in cache:
                    cache[w['id']] = parse(decode(archive.read(paths[w['id']]))[1])
                root, abilities = cache[w['id']]
                if any('set ability' in a for a in abilities):
                    yield dict(item=w['id'], slot=w['slot'], part_set=None, count=0)
        cases, expected = [], []
        checked = 0
        for group in data['groups']:
            variants = [m[2][0] for m in group['members']]
            if all(v[1] < 9 for v in variants):
                continue
            checked += 1
            keys = [e[0] for e in group['effects']]
            for mask in range(1 << len(variants)):
                worn = sorted([item(v[0], v[1], durability=max(1, v[2]))
                               for i, v in enumerate(variants) if mask & (1 << i)], key=lambda v: v['slot'])
                cases.append(worn)
                part = int(group['source'].split()[1]) if group['source'].startswith('part ') else None
                if 0 in keys:
                    expected.append(list(full_source(worn)) if len(worn) == len(variants) else [])
                else:
                    expected.append([dict(item=w['id'], slot=w['slot'], part_set=part, count=len(worn) - i)
                                     for i, w in enumerate(worn) if len(worn) - i in keys])
        actual = self.probe(ROOT / 'dnf-client/Script.pvf', cases)
        for index, (got, want) in enumerate(zip(actual, expected)):
            self.assertEqual(got, want, f'case {index}: {cases[index]}')
        self.assertGreater(checked, 300)
        print(f'普通套装 {checked} 个定义、{len(cases)} 个组合通过', flush=True)

    def test_gravity_sets(self):
        """复现原档的新版五件不生效，验证修正后两代分开计件及损坏撤销。"""
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        paths = {int(n): 'equipment/' + p.lower().replace('\\', '/') for n, p in
                 re.findall(r'(\d+)\s+\x60([^\x60]+)\x60', decode(archive.read('equipment/equipment.lst'))[1])}
        pairs = [(10889, 10917), (14880, 14907), (12889, 12912), (18886, 18910), (16879, 16902)]
        original = {}
        for number in itertools.chain.from_iterable(pairs):
            doc, abilities = parse(decode(archive.read(paths[number]))[1])
            original[number] = dict(durability=int(doc['durability'][0]),
                                    members=list(map(int, doc.get('set item', []))),
                                    master=int(doc.get('set item master', [-1])[0]),
                                    counts=[0 for a in abilities if 'set ability' in a])
        cases = [[item(n, s) for s, n in enumerate(ids, 11)] for ids in itertools.product(*pairs)]
        old, new = cases[0], cases[-1]
        self.assertEqual(self.native.evaluate(original, new), [])
        self.assertEqual(self.native.evaluate(original, old), [dict(item=10889, slot=11, part_set=None, count=0)])
        for worn in (old, new):
            for piece in worn:
                cases.append([dict(w, durability=0) if w == piece else w for w in worn])
        cases += [new, new[:-1], new, old]
        corrected = {n: d.copy() for n, d in original.items()}
        corrected[10917]['members'] = [w['id'] for w in new]
        for w in new[1:]:
            corrected[w['id']]['master'] = 10917
        expected = [self.native.evaluate(corrected, case) for case in cases]
        self.assertEqual([i for i, v in enumerate(expected) if v], [0, 31, 42, 44, 45])
        self.assertEqual(self.probe(ROOT / 'dnf-client/Script.pvf', cases), expected)

    def test_malformed_sets(self):
        """新消费的表必须严格检查原词法种类、闭合和键，不能把错误输入当空效果。"""
        from test_equipment_parser import HEADER
        for suffix in ('[set item master] `100`', '[set item master] -2',
                       '[set item] 11 11 [/set item]', '[set item] 11',
                       '[piece set ability] 0 [HP MAX] 17 [/piece set ability]',
                       '[piece set ability] `3` [/piece set ability]',
                       '[piece set ability] 3 [/piece set ability] [piece set ability] 3 [/piece set ability]',
                       '[set ability] [HP MAX] `17` [/set ability]'):
            with self.subTest(suffix=suffix), tempfile.TemporaryDirectory() as directory:
                path = Path(directory) / 'invalid.pvf'
                path.write_bytes(fixture([('test.equ', HEADER + suffix.encode())]))
                call('equipment', path, 'test.equ', ok=False)

    def test_native_evidence(self):
        """重新导出完整原分支并逐字节核对版本和区间摘要。"""
        subprocess.run([PYTHON, '-X', 'utf8', ROOT / 'tools/equipment_sets_evidence.py', '--check'], cwd=ROOT, check=True)

    def test_skill_data_parser(self):
        """完整原参数分支对照六种来源、模式、职业回退及非加号运算符。"""
        from reference_equipment_skill_data_exe import OriginalEquipmentSkillData
        from test_equipment_parser import HEADER
        native = OriginalEquipmentSkillData()
        sources = ['[static]', '[level]', '[cooltime]', '[mp]', '[skill consume item]', '[casting time]']
        source_names = ['StaticData', 'LevelInfo', 'CoolTime', 'ConsumeMp', 'ConsumeItem', 'CastingTime']
        modes = ['[dungeon]', '[pvp]', '[dead tower]', '[war room]', '[assault]', '[pvp type]', '[all]', '[unknown]']
        records = [[job, 8, mode, source, 31, operation, -1200]
                   for job, mode, source, operation in itertools.product(
                       ['[swordman]', '[at gunner]', '[gt unner]'], modes, sources, ['+', '%'])]
        expected = native.evaluate([value for row in records for value in row])
        for record in expected:
            record['source'] = source_names[record['source']]
        body = '[skill data up]\n' + '\n'.join(' '.join(f'`{v}`' if isinstance(v, str) else str(v) for v in row) for row in records) + '\n[/skill data up]'
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'skills.pvf'
            path.write_bytes(fixture([('test.equ', HEADER + body.encode())]))
            actual = json.loads(call('equipment', path, 'test.equ').stdout)['parameters']['ability']['skill_data_up']
        self.assertEqual(actual, expected)

    def test_runtime_attributes_damage_and_restore(self):
        """真实整套属性进入角色、面板与伤害；破损、卸下、复穿不留累积值。"""
        from test_equipment_stats import EquipmentStats
        EquipmentStats.setUpClass()
        probe = EquipmentStats()
        worn = [item(n, s) for n, s in [(10020, 11), (14018, 12), (12020, 13), (18016, 14), (16016, 15)]]
        case = dict(job=0, level=30, equipment=worn)
        damaged = [dict(v, durability=0) if v['slot'] == 12 else v for v in worn]
        reports = probe.probe([dict(job=0, level=30, equipment=[])] +
                              [dict(job=0, level=30, equipment=[w]) for w in worn] +
                              [case, dict(job=0, level=30, equipment=damaged),
                               dict(job=0, level=30, equipment=[]), case])
        base, singles, full = reports[0], reports[1:6], reports[6]
        self.assertEqual(full, reports[-1])
        self.assertEqual(base, reports[-2])
        self.assertEqual(full['equipment_sets'], [dict(item=10020, slot=11, part_set=None, count=0)])
        self.assertEqual(reports[7]['equipment_sets'], [])
        for tag, amount in [('[hp max]', 0), ('[mp max]', 0), ('[mp regen speed]', 10), ('[fire resistance]', 10)]:
            initial = base['attributes']['values'][tag]['base']
            individual = sum(r['attributes']['values'][tag]['base'] - initial for r in singles)
            self.assertEqual(full['attributes']['values'][tag]['base'], initial + individual + amount, tag)
        defense = sum(r['attributes']['equipment_defense'][0]['base'] for r in singles)
        defense -= 4 * base['attributes']['equipment_defense'][0]['base']
        self.assertEqual(full['attributes']['equipment_defense'][0]['base'], defense + 150)
        probe.check_attacks(full)

    def test_runtime_skill_modifiers(self):
        """真实 ETC 三件档和单件资料安装到原 23 槽顺序，再执行原 562450 对照。"""
        from reference_skill_exe import OriginalSkills
        from test_equipment_stats import EquipmentStats
        data = reference()
        group = next(g for g in data['groups'] if g['source'] == 'part 10')
        worn = sorted([item(m[2][0][0], m[0]) for m in group['members']], key=lambda w: w['slot'])
        EquipmentStats.setUpClass()
        probe = EquipmentStats()
        cases = [dict(job=0, level=60, equipment=worn[:n]) for n in (2, 3, 6, 9, 0, 3)]
        reports = probe.probe(cases)
        self.assertEqual(reports[1], reports[-1])
        self.assertTrue(all(not v['equipment'] and not v['appendage'] for v in reports[4]['equipment_modifiers']))
        self.assertFalse(any(v['appendage'] for v in reports[0]['equipment_modifiers']))
        self.assertTrue(any(v['appendage'] for v in reports[1]['equipment_modifiers']))
        native = OriginalSkills()
        requests = []
        for report in reports[:4]:
            chain = dict(job=0, mode=3, slots=report['equipment_modifiers'], ai=None)
            for rule in [r for slot in chain['slots'] for r in slot['equipment'] + slot['appendage']]:
                for mode in (3, 4):
                    requests.append(dict(kind='modify', chain=dict(chain, mode=mode), value=10000,
                                         index=rule['index'], source=rule['source'], skill=rule['skill']))
        subprocess.run(['cargo', 'build', '--offline', '--locked', '-q', '-p', 'dnf-game', '--features', 'probe', '--example', 'skill_probe'], cwd=ROOT, check=True)
        result = subprocess.run([ROOT / 'target/debug/examples/skill_probe.exe'], input=json.dumps(requests),
                                cwd=ROOT, capture_output=True, encoding='utf8', timeout=60)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout), [native.modify(request) for request in requests])


if __name__ == '__main__':
    unittest.main()
