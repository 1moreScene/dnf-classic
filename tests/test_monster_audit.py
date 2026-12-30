"""从原副本的实际摆放行核查 MOB、攻击原槽、发射物、粒子和位移。"""
import collections
import csv
import json
import os
import re
import sys
from pathlib import Path
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'artifacts' / 'monster-audit'
sys.path.insert(0, str(ROOT / 'tools'))

from audit_death_actions import registry, relative
from reference_pvf import Archive
from reference_ani import parse as parse_ani


def elite(row):
    """服务器的命名怪范围另计。保留 MAP 精英、领主与领主 APC 的原始类型。"""
    _, _, _, index, _, kind = row
    return kind in (1, 2, 3, 8) or 50000 <= index <= 51000 or 56000 <= index <= 60000



def raw_slots(results):
    """独立回查 MOB 的原始动作表。空名保留编号，未装载的入场或纯展示动作不直接判错。"""
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    paths = registry(pvf, 'monster')
    with (OUT / 'unbound.tsv').open('w', encoding='utf-8-sig', newline='') as file:
        out = csv.writer(file, delimiter='\t')
        out.writerow(['MOB', '类型', '原槽', '初始启用', 'MOB 文件', '动作', '主体', '主体在 PVF', 'ATK', 'ACT 行为标签'])
        for row in sorted(results, key=lambda r: r['case'][3]):
            _, _, _, index, _, kind = row['case']
            if not elite(row['case']) or kind == 8 or 'error' in row:
                continue
            path = paths[index]
            text = pvf.read(path).decode('cp949', 'replace')
            fields = {}
            for tag, block in re.findall(r'(?ms)^\[([^\]]+)\](.*?)(?=^\[|\Z)', text):
                fields['attack action' if tag == 'action list' else tag] = block
            names = {tag: re.findall(r'`([^`]*)`', fields.get(tag, ''))
                     for tag in ('attack motion', 'attack action', 'attack info')}
            kinds = fields.get('attack kind', '').split()
            loaded = {s['slot'] for s in row['slots']}
            for i in range(max(len(names['attack motion']), len(names['attack action']))):
                motion, action, attack = [v[i] if i < len(v) else '' for v in names.values()]
                if i in loaded or not (motion or action):
                    continue
                owner = relative(path, motion or action)
                body, commands = owner, []
                if owner.endswith('.act') and owner in pvf.by_path:
                    doc = pvf.read(owner).decode('cp949', 'replace')
                    base = re.search(r'\[BASE ANI\]\s*`([^`]+)`', doc, re.I)
                    body = relative(owner, base[1]) if base else ''
                    for group in re.findall(r'\[BEHAVIOR\](.*?)(?:\[/BEHAVIOR\]|\Z)', doc, re.S):
                        commands.extend(re.findall(r'(?m)^\[([^/\]][^\]]*)\]', group))
                enabled = i * 12 >= len(kinds) or (i * 12 + 3 < len(kinds) and int(kinds[i * 12 + 3]) != 0)
                out.writerow([index, kind, i, enabled, path, owner, body, body in pvf.by_path,
                              relative(path, attack) if attack else '', ', '.join(dict.fromkeys(commands))])


def overview(results):
    """按编号和出生类型列出原中文名，自然选招与指定动作的观测各占一列。"""
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    catalogs, names = {}, {}
    for kind in ('monster', 'aicharacter'):
        catalogs[kind] = registry(pvf, kind)
        path = ROOT / 'dnf-client' / 'Strings' / f'{kind}.txt'
        lines = path.read_text(encoding='gb18030', errors='replace').splitlines()
        names[kind] = dict(line.split('>', 1) for line in lines if '>' in line)
    unbound = collections.defaultdict(list)
    with (OUT / 'unbound.tsv').open(encoding='utf-8-sig') as file:
        for v in list(csv.reader(file, delimiter='\t'))[1:]:
            unbound[int(v[0]), int(v[1])].append(int(v[2]))
    with (OUT / 'overview.tsv').open('w', encoding='utf-8-sig', newline='') as file:
        out = csv.writer(file, delimiter='\t')
        out.writerow(['编号', '名称', '类型', 'MAP', '等级', '自然攻击槽或 APC 状态', '复测攻击槽',
                      '装载原槽', '未作独立攻击装载', '初始关闭的已装载槽', '观测到攻击框的槽',
                      '发射 OBJ 的槽', '有图形粒子的槽', '发生位移的槽', '召唤的槽', '实际 OBJ 编号', '实际召唤编号'])
        for row in sorted(results, key=lambda r: r['case'][3]):
            _, room, _, index, level, kind = row['case']
            if not elite(row['case']) or 'error' in row:
                continue
            group = 'aicharacter' if kind == 8 else 'monster'
            doc = pvf.read(catalogs[group][index]).decode('cp949', 'replace')
            key = re.search(r'\[(?:name|minimum info)\]\s*<\d+::([^>]+)>', doc)
            name = names[group].get(key[1], '') if key else ''
            slots = row['slots']

            def observed(field):
                """任一朝向观察到即登记，位移按三轴中任一非零判断。"""
                return [s['slot'] for s in slots if any(
                    any(p[field]) if field == 'delta' else bool(p[field]) for p in s['plays'])]

            plays = [p for s in slots for p in s['plays']]
            out.writerow([index, name, kind, room, level, row['natural']['states'],
                          sorted({i for p in row['probes'] for i in p['states']}),
                          [s['slot'] for s in slots], unbound[index, kind],
                          [s['slot'] for s in slots if not s['enabled']],
                          *(observed(f) for f in ('attack_boxes', 'objects', 'graphics', 'delta', 'summoned')),
                          sorted({o[0] for p in plays for o in p['objects']}),
                          sorted({v for p in plays for v in p['summoned']})])


def report(results):
    """单列自然攻击与强制原槽，左右位移取绝对最大值。物件数量按不同实例号去重。"""
    with (OUT / 'elite.tsv').open('w', encoding='utf-8-sig', newline='') as file:
        out = csv.writer(file, delimiter='\t')
        out.writerow(['MOB/APC', '类型', '副本', 'MAP', '行', '等级', '自然状态或原攻击槽', '首轮未发动后的距离复测',
                      '原攻击槽', '初始启用', '主体', '朝向', '退出毫秒', '最大位移 X/Y/Z',
                      '观测到攻击框', 'ACT 创建声明数', '实际 OBJ×次数', '独立末动作来源', '有位移的 OBJ', '图形粒子峰值', '召唤阵数', '实际召唤的 MOB'])
        for row in sorted(results, key=lambda r: r['case'][3]):
            if not elite(row['case']) or 'error' in row:
                continue
            dungeon, room, line, index, level, kind = row['case']
            info = [index, kind, dungeon, room, line, level, row['natural']['states'], row['probes']]
            if not row['slots']:
                out.writerow(info + ['APC' if kind == 8 else '未装载攻击槽'])
            for skill in row['slots']:
                for face, play in zip(('左', '右'), skill['plays'], strict=True):
                    ids = collections.Counter(obj[0] for obj in play['objects'])
                    out.writerow(info + [skill['slot'], skill['enabled'], skill['body'], face, play['ms'],
                                         play['delta'], play['attack_boxes'], skill['bindings'],
                                         ','.join(f'{i}×{n}' for i, n in ids.items()),
                                         play['last_actions'], play['moving'], play['graphics'], play['circles'], play['summoned']])


class MonsterAudit(unittest.TestCase):
    """以当前工作区编译结果跑正式地图库，避免用旧二进制作验收。"""

    def test_all_quests(self):
        """全量装房，按怪物编号和出生类型选首个真实样本，另验关键发射序列。"""
        OUT.mkdir(parents=True, exist_ok=True)
        catalog = json.loads(subprocess.check_output([
            'cargo', 'run', '--locked', '--offline', '-q', '-p', 'dnf-game', '--example',
            'dungeon_catalog', '--', 'dnf-client/Script.pvf', '--battle', '--all-quests'], cwd=ROOT))
        (OUT / 'catalog.json').write_text(json.dumps(catalog), encoding='utf-8')
        cases = {}
        for room, (dungeon, groups) in catalog['spawns'].items():
            for group in groups:
                for line, index, level, kind in group:
                    if kind != 5:
                        cases.setdefault((index, kind), [dungeon, int(room), line, index, level, kind])
        (OUT / 'cases.json').write_text(json.dumps(list(cases.values())), encoding='utf-8')
        subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-game', '--lib',
                        '--', '--include-ignored', 'monster_action_audit', 'monster_salvo', 'act_runtime::',
                        'monster_attack_catalog'], cwd=ROOT, check=True,
                       env={**os.environ, 'MONSTER_AUDIT': str(OUT)})
        self.check_plays(catalog, list(cases.values()))

    def check_plays(self, catalog, cases):
        """核对本轮战斗记录和地图样本，生成逐槽报告。"""
        results = [json.loads(s) for s in (OUT / 'combat.jsonl').read_text().splitlines()]
        report(results)
        raw_slots(results)
        overview(results)
        with (OUT / 'unbound.tsv').open(encoding='utf-8-sig') as file:
            missing = list(csv.reader(file, delimiter='\t'))[1:]
        self.assertEqual([(int(r[0]), int(r[2]), r[7]) for r in missing], [(56803, 1, 'False')])
        self.assertEqual(catalog['errors'], {})
        self.assertEqual(catalog['rooms'], len(catalog['spawns']))
        self.assertEqual([r['case'] for r in results], cases)
        self.assertFalse([r for r in results if 'error' in r])
        self.assertGreaterEqual(len({r[3] for r in cases if elite(r)}), 161)
        for r in results:
            if elite(r['case']) and r['case'][-1] != 8:
                if r['case'][3] == 56110:
                    # Action.ai 只返回 -1。Event.ai 要求有效受击，区分目标状态和 150 的距离边界。
                    self.assertFalse(r['natural']['states'] or any(p['states'] for p in r['probes']))
                    self.assertEqual(r['counters'], [[7, 40, False, 8], [8, 40, False, 0],
                                                     [0, 150, False, 11], [0, 151, False, 5]])
                else:
                    self.assertTrue(r['natural']['states'] or any(p['states'] for p in r['probes']), r['case'])
        slots = {(r['case'][3], s['slot']): s for r in results for s in r['slots']}
        pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
        for (mob, slot), skill in slots.items():
            self.assertEqual(len(skill['plays']), 2)
            for p in skill['plays']:
                if not p['exited'] and skill['enabled']:
                    # 超过观察窗的启用槽必须由原 ANI 明确声明循环。
                    params = parse_ani(pvf.read(skill['body']))['global_parameters']
                    self.assertTrue(any(row['tag'] == '[LOOP]' and row['value']['value']
                                        for row in params), (mob, slot, skill['body']))
        for face in (0, 1):
            def play(index, slot):
                """读取指定朝向和原始槽号，禁止按紧凑槽位误判。"""
                return slots[index, slot]['plays'][face]

            def objects(index, slot):
                """同编号的多轮发射按实际实例分别记录。"""
                return [v[0] for v in play(index, slot)['objects']]

            for index, slot, expected in (
                (9, 1, [48012] * 4 + [30070] * 4), (9, 2, [48012] * 8 + [30070] * 8),
                (202, 2, [30003]), (202, 3, [30003] * 3),
                (422, 0, [30100] * 3), (422, 1, [30200] * 2),
                (3001, 2, [30068] * 4), (3001, 3, [30068] * 3),
                (50004, 3, [30023, 30024]), (50004, 4, [30043]), (50008, 3, [30026]),
                (50073, 4, [30401]), (50073, 5, [30402] * 2), (50074, 4, [30402] * 2),
                (50075, 4, [30402] * 2), (50076, 8, [30402] * 2),
                (50096, 1, [340]), (61108, 5, [48012, 8541] * 8),
            ):
                self.assertEqual(objects(index, slot), expected, (index, slot, face))
            # 30200 的尾烟和两种炸弹子物件的图形粒子均独立于 PTL 运动。
            for index, slot in ((422, 1), (50004, 3), (50062, 2)):
                self.assertGreater(play(index, slot)['graphics'], 0, (index, slot, face))
            for index in (21, 50024):
                self.assertEqual(objects(index, 1), [48012] * 4 + [30059] * 4)
                self.assertEqual(objects(index, 2), [48012] * 4 + [30059] * 4)
            for index in (762, 50032):
                self.assertEqual(objects(index, 2), [48043])
            for slot, child, minimum, maximum in ((12, 30028, 1, 1), (13, 30029, 2, 4), (14, 1029, 1, 5)):
                seq = objects(3002, slot)
                count = seq.count(child)
                self.assertIn(count, range(minimum, maximum + 1))
                self.assertEqual(seq, [48012] * count + [child] * count)
                self.assertIn(child, play(3002, slot)['moving'])
            for slot in (2, 3):
                self.assertTrue(play(61109, slot)['exited'])
                self.assertGreater(play(61109, slot)['ms'], 20000)
            self.assertEqual(objects(3002, 15), [1025])
            self.assertIn(1025, play(3002, 15)['moving'])
            for index in range(50073, 50077):
                self.assertEqual(objects(index, 3), [48012])
                self.assertEqual(play(index, 3)['states'], [2, 3])
                self.assertEqual(play(index, 3)['delta'][0], 90)
                self.assertGreater(play(index, 2)['delta'][2], 0)
            for index, slot in ((50073, 5), (50074, 4), (50075, 4), (50076, 8)):
                self.assertGreater(play(index, slot)['graphics'], 0)
            self.assertEqual(objects(50096, 2)[:5], [343] * 5)
            self.assertIn(340, objects(50096, 2)[5:])
            self.assertGreater(play(61108, 5)['delta'][2], 0)
            for index, slot, following in ((3001, 1, 4), (50098, 2, 3), (50098, 3, 4), (50098, 4, 5)):
                self.assertEqual(play(index, slot)['states'], [slot, following])
            for index in (14, 21, 22, 40, 50006, 50023, 50024, 50094):
                self.assertTrue(play(index, 0)['attack_boxes'], index)
            for index, slot in ((61328, 3), (56037, 2), (56036, 5)):
                self.assertGreater(play(index, slot)['delta'][0], 100)
            for index in (56802, 56803):
                self.assertGreater(play(index, 2)['delta'][1], 0)
            for index, slot, children, circles in (
                (56000, 3, [61003, 61003], 2), (61112, 2, [60002] * 4, 0),
                (61103, 5, [60103], 1), (61103, 10, [60115], 1),
                (56102, 5, [60100], 1), (56105, 4, [61100], 1),
                (61705, 8, [56711], 1), (61707, 4, [61453], 0), (56036, 0, [61330], 0),
            ):
                self.assertEqual(play(index, slot)['summoned'], children, index)
                self.assertEqual(play(index, slot)['circles'], circles, index)
            spirit, = play(50097, 0)['summoned']
            self.assertIn(spirit, range(600, 604))
            self.assertEqual(objects(56801, 2), [8260])
            self.assertEqual(play(56801, 2)['last_actions'], [8260])
            self.assertEqual(objects(61143, 8), [8643])
            self.assertLess(play(61143, 2)['ms'], 4500)
            for i in range(7):
                self.assertEqual(objects(56501, i), [8200])
            for i in range(9):
                self.assertEqual(objects(61708, i), [8170, 8170])
            self.assertEqual(objects(56103, 0)[:2], [48012, 8546])
            self.assertIn(23013, objects(61103, 12))
            for mob in (751, 752):
                self.assertEqual(objects(mob, 0), [30305])
                self.assertGreater(play(mob, 0)['graphics'], 0)
                self.assertFalse(slots[mob, 1]['enabled'])
                self.assertEqual(objects(mob, 1), [48029, 30301])
                self.assertEqual(objects(mob, 2), [30302] * 5)
                self.assertEqual(objects(mob, 3), [48012, 30303, 30304])
                self.assertTrue(play(mob, 3)['attack_boxes'])
            self.assertIn(objects(50062, 0), ([30079] * 4, [30065] * 4))
            self.assertEqual(objects(50062, 1), [30079] * 24)
            self.assertEqual(objects(50062, 2), [30077, 30078])
        print(catalog['rooms'], 'MAP', len(results), '种摆放样本',
              sum(len(r['slots']) for r in results), '个攻击槽', OUT / 'elite.tsv')


if __name__ == '__main__':
    unittest.main()
