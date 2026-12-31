"""从同版原键回放提取输入，按场景分片使用真实 NUDP 双席测试。"""
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
import json
import os
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'artifacts/apc-final'


def network_cases(mode):
    """沿用独立回放的原键序号。保留移动、换装、未用技与有对象创建的样本。"""
    for actor in json.loads((ROOT / f'artifacts/apc-modes/mode{mode}.json').read_text()):
        base = dict(id=actor['id'], path=actor['path'], mode=mode, difficulty=0)
        for trial in actor['runs']:
            key = trial['key']
            if (actor['id'], key) == (10407, 13):
                continue
            distance = 180 if actor['job'] in (2, 3, 5) else 55
            yield dict(base, keys=[] if key is None else [[1,key]],
                       distance=distance,ms=max(3001,trial['ms']))
        for extra in actor['difficulty_runs']:
            yield dict(base, keys=[], difficulty=extra['difficulty'], distance=75, ms=8001)


def client_tests():
    """允许复用已有测试程序。新工作区通过 Cargo 获取当前库的测试入口。"""
    if program := os.environ.get('APC_CLIENT_TEST'):
        return Path(program).resolve()
    result = subprocess.run(
        ['cargo', 'test', '--locked', '--offline', '-p', 'dnf-client', '--lib',
         '--no-run', '--message-format=json-render-diagnostics'],
        cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True)
    return next(Path(row['executable']) for row in map(json.loads, result.stdout.splitlines())
                if row.get('executable') and row['target']['name'] == 'dnf_client')


def replay(name, cases, workers):
    """同一进程内重建双方角色和战斗对象，跨分片只共享只读档案。"""
    OUT.mkdir(exist_ok=True,parents=True)
    program = client_tests()

    def run(i):
        """每片单独记录逐次结果和进程退出状态。"""
        input_path = OUT / f'{name}-{i}.json'
        output_path = input_path.with_suffix('.jsonl')
        input_path.write_text(json.dumps(cases[i::workers]))
        env = dict(os.environ, RUST_MIN_STACK='16777216', APC_NETWORK_OUT=str(output_path), APC_NETWORK_IN=str(input_path))
        with input_path.with_suffix('.log').open('w') as log:
            output_path.unlink(missing_ok=True)
            result = subprocess.run([program, 'apc_network_matrix', '--ignored', '--nocapture'],
                                    cwd=ROOT,env=env,stdout=log,stderr=subprocess.STDOUT)
        assert result.returncode == 0, input_path
        records = [json.loads(line) for line in output_path.read_text().splitlines()]
        assert [r['case'] for r in records] == [dict({'manual':False,'expected':None},**c) for c in cases[i::workers]]
        return records
    with ThreadPoolExecutor(workers) as pool:
        rows = [r for rs in pool.map(run,range(workers)) for r in rs]
    (OUT / f'{name}.json').write_text(json.dumps(rows,ensure_ascii=False))
    return rows


class ApcNetwork(unittest.TestCase):
    """按每个场景独立检查双席收发。"""

    @classmethod
    def setUpClass(cls):
        """所有测试共用单席回放的输入清单，不复用战斗状态。"""
        from test_apc_modes import ApcModes
        modes = (3, 4, 6, 10)
        if not all((ROOT / f'artifacts/apc-modes/mode{m}.json').exists() for m in modes):
            ApcModes.setUpClass()
            ApcModes('test_modes').test_modes()
        cls.workers = int(os.environ.get('APC_WORKERS', '4'))
        assert cls.workers > 0

    def test_apc_network(self):
        """四种技能段逐一跑原键、快捷栏和有前置的组合。"""
        for mode in (3, 4, 6, 10):
            with self.subTest(mode=mode):
                self.check_replay(f'full{mode}', all_cases(mode), str(mode))

    def test_shared_modes(self):
        """再用各个共用技能段的场景号逐项验证前置、组合与站位。"""
        for mode, source in ((0,3), (1,3), (2,3), (5,3), (7,6), (8,3), (9,4)):
            with self.subTest(mode=mode):
                cases = [dict(c, mode=mode) for c in [*followups(source), *approaches(source)]]
                self.assertEqual(len(cases), 69)
                self.check_replay(f'shared{mode}', cases, f'shared{mode}')

    def test_tower_registration(self):
        """两塔分别启用 DGN、ETC 的角色和召唤物登记，再跑全表。"""
        for tower in (11000, 11001):
            with self.subTest(tower=tower):
                cases = [dict(c, tower=tower) for c in all_cases(10)]
                self.check_replay(f'tower{tower}', cases, f'tower{tower}')

    def check_replay(self, name, cases, label):
        """分别统计碰撞和生命报告，不能假定所有动作都需要命中。"""
        summary = summarize(replay(name, cases, self.workers))
        (OUT / f'summary{label}.json').write_text(json.dumps(summary, indent=2))
        self.assertEqual(summary['errors'], [])
        self.assertEqual(summary['hp_mismatches'], [])
        self.assertGreater(summary['reports'], 0)
        self.assertEqual(summary['missing_sequences'], [])
        self.assertEqual(summary['reverse_rejected'], {})
        self.assertEqual(summary['live_removals'], [])
        # 9459A1 对已经消失的对象不重复派发。其余注销必须有对应创建且两侧已回收。
        self.assertEqual(len(summary['rejected'].get('17', [])), summary['late_removals'])
        self.assertFalse(set(summary['rejected']) - {'17'}, summary['rejected'])


def all_cases(mode):
    """每个模式独立核对完整清单。"""
    cases = [*network_cases(mode), *followups(mode), *shortcuts(mode), *approaches(mode)]
    assert len(cases) == 3419
    return cases


def summarize(rows):
    """未知结果与拒收按包号和发起模板逐项列出，重复回收不得掩盖命中拒收。"""
    summary = dict(cases=len(rows), errors=[], hp_mismatches=[], rejected={}, hits=0,
                   reports=0, hitting_cases=0, reporting_cases=0, pending_hp=0, different_skill=[], reverse_rejected={},
                   late_removals=0, live_removals=[], missing_sequences=[])
    required, played = set(), set()
    for row in rows:
        case, data = row['case'], row['result']
        key = [case['id'], case['keys'], case['manual'], case['difficulty'], case['distance']]
        if 'error' in data:
            summary['errors'].append([key, data['error']])
            continue
        if len(set(data['hp'])) != 1:
            summary['hp_mismatches'].append([key, data['hp']])
        if (expected := case['expected']) is not None:
            # 整个战斗窗口可能继续自主行动。单列完整序列差异，并要求至少一个站位实际发出目标顺序。
            trial = json.dumps([*key[:-1], expected])
            required.add(trial)
            if data['used'][:len(expected)] == expected:
                played.add(trial)
            if expected != data['used']:
                summary['different_skill'].append([key, expected, data['used']])
        summary['late_removals'] += data['late_removals']
        summary['live_removals'].extend([key, *v] for v in data['live_removals'])
        for now, op, body in data['reverse']:
            summary['reverse_rejected'].setdefault(f'{op:02X}', []).append([key, now, body])
        summary['pending_hp'] += int(len(set(data['before'])) > 1)
        summary['hits'] += data['hits']
        summary['reports'] += data['reports']
        summary['hitting_cases'] += int(data['hits'] > 0)
        summary['reporting_cases'] += int(data['reports'] > 0)
        for now, op, body in data['rejected']:
            summary['rejected'].setdefault(f'{op:02X}', []).append([key, now, body])
    summary['missing_sequences'] = [json.loads(s) for s in sorted(required - played)]
    return summary


def followups(mode):
    """共用角色回放中已经逐项断言的前置条件和用技顺序，包含原 KEY 反例。"""
    import ast
    import re
    src = (ROOT/'crates/game/src/dungeon/battle/apc/audit_test.rs').read_text()
    actors = {r['id']:r for r in json.loads((ROOT/f'artifacts/apc-modes/mode{mode}.json').read_text())}
    for manual, label in enumerate(('cases','manual_cases')):
        block = src.split(f'let {label}:')[-1].split('    ];')[0]
        inputs = [ast.literal_eval(line.strip().replace('&','').rstrip(',')) for line in block.splitlines()
                  if re.match(r'\s*\(\d+, &\[',line)]
        assert len(inputs)==(6 if manual else 60)
        for actor,keys,expected in inputs:
            yield dict(id=actor,path=actors[actor]['path'],mode=mode,difficulty=0,
                       keys=[list(k) for k in keys],distance=180 if actors[actor]['job'] in (2,3,5) else 55,
                       ms=7001,expected=expected,manual=bool(manual))


def shortcuts(mode):
    """以真实安装的六个快捷栏检查无 KEY 字面输入的技能。"""
    actors=json.loads((ROOT/f'artifacts/apc-modes/mode{mode}.json').read_text())
    for actor in actors:
        for skill in actor['shortcuts']:
            if skill is not None:
                yield dict(id=actor['id'],path=actor['path'],mode=mode,difficulty=0,
                           keys=[[1,skill]],distance=180 if actor['job'] in (2,3,5) else 55,
                           ms=3001,manual=True)


def approaches(mode):
    """保留近身站位，另在鬼影步前方留出实测可发动鬼影闪的起跑距离。"""
    for case in followups(mode):
        if case['expected'] == [18, 60] and case['id'] in (615, 621, 622):
            yield dict(case, distance=150)


def write_evidence():
    """从完整逐例记录重算双席统计，保留没有命中的用例及原版同步窗口。"""
    import csv
    summaries = [('full'+str(m), m, '') for m in (3, 4, 6, 10)]
    summaries += [('shared'+str(m), m, '') for m in (0, 1, 2, 5, 7, 8, 9)]
    summaries += [('tower'+str(t), 10, t) for t in (11000, 11001)]
    columns = ['批次', '模式', 'DGN', '用例数', '有13h的用例', '13h包数', '有生命报告的用例',
               '生命报告数', '同步前HP差异', '最终HP差异', '双方已注销17h', '其他正向拒收',
               '逆向拒收', '运行错误', '前置序列未复现', '完整序列不同']
    detailed = [['批次', '模式', 'DGN', 'APC', 'AIC路径', '难度', '距离', '时长ms', '输入类型',
                 '输入时间及键号', '前置目标序列', '实际19h技能序列', '13h命中', '14h报告',
                 '15h创建', '16h召唤', '同步前HP', '受击席最终HP', '控制席最终HP', '双方已注销17h',
                 '其他正向拒收', '逆向拒收', '运行错误']]
    results = []
    for name, mode, tower in summaries:
        rows = json.loads((OUT / f'{name}.json').read_text())
        assert len(rows) == (69 if name.startswith('shared') else 3419)
        assert all(r['case']['mode'] == mode and r['case'].get('tower','') == tower for r in rows)
        s = summarize(rows)
        for record in rows:
            case, data = record['case'], record['result']
            source = '角色输入' if case['manual'] else 'KEY' if case['keys'] else 'AI'
            if case['expected'] is not None:
                # 15401、15402、15404 的受击阳性对照直接安装 pending_skill，不经过 AI。
                source = source + '（前置）' if case['keys'] else '受击状态下的角色输入'
            expired = data.get('late_removals', 0)
            counts = data.get('counts', {})
            detailed.append([name, mode, tower, case['id'], case['path'], case['difficulty'],
                             case['distance'], case['ms'], source, case['keys'], case['expected'],
                             data.get('used'), data.get('hits'), data.get('reports'), counts.get('21',0),
                             counts.get('22',0), data.get('before'), *data.get('hp',[None,None]), expired,
                             len(data.get('rejected', [])) - expired, len(data.get('reverse', [])),
                             data.get('error','')])
        results.append([name, mode, tower, s['cases'], s['hitting_cases'], s['hits'],
                        s['reporting_cases'], s['reports'], s['pending_hp'], len(s['hp_mismatches']),
                        s['late_removals'], sum(map(len,s['rejected'].values())) - s['late_removals'],
                        sum(map(len,s['reverse_rejected'].values())), len(s['errors']),
                        len(s['missing_sequences']), len(s['different_skill'])])
    with (OUT / 'apc-network.tsv').open('w', encoding='utf-8', newline='') as output:
        writer = csv.writer(output, delimiter='\t', lineterminator='\n')
        writer.writerow(columns)
        writer.writerows(results)
        writer.writerow(['总计', '', ''] + [sum(column) for column in list(zip(*results))[3:]])
    with (OUT / 'apc-network-cases.tsv').open('w', encoding='utf-8-sig', newline='') as output:
        csv.writer(output, delimiter='\t', lineterminator='\n').writerows(detailed)
