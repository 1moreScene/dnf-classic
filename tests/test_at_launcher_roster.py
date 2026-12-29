"""女枪炮师 5/2 的技能表、原指令样本和 Rust 调用链。"""
import json
import sys
import tempfile
import unittest
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from at_launcher_roster import collect, original_mp_dispatch, serialize
from test_at_launcher import rust
from viewport import check_frame


class AtLauncherRoster(unittest.TestCase):
    """现场从原 PVF、角色脚本和程序采样，核对入库的证据与客户端实际运行档。"""

    def test_original(self):
        """验证职业和觉醒、偷学、强制、两种重甲技能选择。"""
        rows, report = collect()
        for path, body in serialize(rows, report).items():
            self.assertEqual(body, path.read_text(encoding='utf8'), str(path))
        self.assertEqual(Counter(row['group'] for row in rows), {
            '转职': 19, '觉醒': 2, '偷学': 3, '职业通用': 21,
            '跨职业': 23, '其他转职或未开放': 52})
        self.assertEqual(report['names'], ['枪炮师', '重炮掌控者'])
        self.assertEqual(report['awakening'], [[93, 1]])
        self.assertEqual(report['teachers']['27'], [2, 11, 40, 42])
        for row in rows:
            if row['group'] == '觉醒':
                self.assertTrue(row['id'] in [93, 97])
                self.assertEqual(row['maximum'], [0] * 5)
                self.assertEqual(row['awakening'], [1])
                self.assertGreater(row['second'][4], 0)
            if row['group'] in ['转职', '觉醒']:
                self.assertIn(row['id'], report['teachers']['17'] + [173])
        women = report['availability']['5']
        self.assertEqual(women['state_44'], [[], [97], []])
        self.assertEqual(women['cancel']['17'], [13, 36])
        self.assertEqual(women['cancel'], report['availability']['2']['cancel'])
        m, f = [report['geometry'][job] for job in ('2', '5')]
        self.assertEqual([m['frames'], f['frames']], [[2, 3], [3, 4]])
        self.assertEqual([m['explosion'], f['explosion']], [22218, 22262])
        self.assertEqual(f['draw']['13/1'], f['draw']['36/1'])
        self.assertNotEqual(f['draw']['12/1'], f['draw']['12/2'])
        self.assertEqual([m['flame'][0], f['flame'][0]], [22204, 22204])
        layers = report['draw_layers']
        self.assertEqual(set(layers), set(f['draw']))
        for pair in layers.values():
            self.assertEqual(len(pair), 2)
            self.assertTrue(any(index is not None for clip in pair for index, *_ in clip['frames']))
        flat, up = (layers[key][0]['frames'] for key in ['12/1', '12/2'])
        self.assertEqual(flat[0], up[0])
        self.assertNotEqual(flat[1], up[1])
        for field in ['flame', 'steyr', 'flash', 'cannon']:
            self.assertNotEqual(m[field], f[field])
        inactive, low, high, changed = report['masteries']
        self.assertEqual(inactive['after'], inactive['initial'])
        self.assertFalse(inactive['mp_bits'])
        for case in (low, high):
            self.assertEqual(case['after']['97'], case['initial']['97'] + 1)
            self.assertIn('97', case['mp_bits'])
            self.assertEqual(case['after']['73'], case['initial']['73'])
            self.assertNotIn('73', case['mp_bits'])
            for skill in ['12', '40']:
                self.assertEqual(case['initial'][skill], case['after'][skill])
        self.assertLess(high['mp_bits']['36'], low['mp_bits']['36'])
        self.assertEqual(changed['mp_bits']['73'], low['mp_bits']['36'])
        self.assertNotIn('36', changed['mp_bits'])
        self.assertEqual(changed['after']['73'], changed['initial']['73'] + 1)
        no_armor, basic, launcher, both = [r['values'] for r in report['armor']]
        self.assertNotEqual(no_armor, basic)
        self.assertNotEqual(basic, launcher)
        self.assertEqual(launcher, both)

    def test_mp_dispatch(self):
        """控制端的实际写入已在 4BEC30 内完成，19 的剩余 MP 只写入非控制席。"""
        data = original_mp_dispatch()
        path = ROOT / 'docs/pvf-script/evidence/at_launcher_roster_mp.json'
        self.assertEqual(data, json.loads(path.read_text()))
        self.assertEqual(data['request_tail'], [['+418', 1541, 0]])
        self.assertEqual(data['decoded_0d'], [['+418', 1541, 1]])
        self.assertEqual(data['local_19'], [['+4D4', 75, 6], ['4A8E70', 1]])
        self.assertEqual(data['remote_19'], [['+4D4', 75, 6], ['4A8E70', 0], ['+418', 1473, 1]])

    def test_party_capture(self):
        """核对存档中两端的伤害与确认、40 实际命中和未命中分支、正式 17 注销数及扣费。"""
        from at_launcher_party_evidence import summarize
        from test_at_launcher_party import static_columns

        static = static_columns()
        path = ROOT / 'docs/pvf-script/evidence/at_launcher_roster_party.jsonl'
        runs = [json.loads(line) for line in path.read_text().splitlines()]
        self.assertEqual({s['caster'] for s in runs}, {0, 1})
        contact = set()
        for r in runs:
            source = ROOT / 'artifacts/at_launcher_roster/party' / r['session']
            if (source / 'events.jsonl').is_file():
                self.assertEqual(summarize(source), r)
            self.assertEqual(len(set(r['pids'])), 3)
            self.assertEqual(r['mobs'][0], r['mobs'][1])
            self.assertEqual({s['id'] for s in r['skills']}, {97, 75, 39, 36, 40, 73})
            removed = 0
            for s in r['skills']:
                skill = s['id']
                when, reported_mp, balance = s['assigned']
                self.assertEqual(reported_mp, balance)
                self.assertTrue(any(t >= when and remote == balance for t, _, remote in s['mp']),
                                (r['session'], skill, balance, s['mp']))
                self.assertLess(balance, s['before'])
                left, right = s['objects']
                self.assertEqual({k: v[0] for k, v in left.items()}, {k: v[0] for k, v in right.items()})
                removed += len(left)
                self.assertEqual(s['removed'][-1][1], removed)
                hp = [Counter((tuple(uid), owner, old, new, confirmed)
                              for _, i, uid, owner, old, new, confirmed, _ in s['hp'] if seat == i)
                      for seat in (0, 1)]
                self.assertEqual(hp[0], hp[1])
                for end in s['final']:
                    self.assertEqual(end[1:3], ['Standing', []])
                if skill == 40:
                    count = Counter(item[0] for item in left.values())
                    self.assertEqual(count[22203], 1)
                    # 这一组实测对象为洛兰怪物。两席独立记录生命值变化后再检查爆炸个数。
                    hit = any(old > new for _, _, old, new, _ in hp[0])
                    contact.add(hit)
                    self.assertEqual(count[22262], static[40][6] if hit else 0)
                    for side in (left, right):
                        [history] = [events for index, _, events in side.values() if index == 22203]
                        self.assertEqual([event[2] for event in history], [True, False] if hit else [True])
                if skill == 97:
                    for phase in (3, 4, 5, 6):
                        for name in ('caster', 'observer'):
                            self.assertIn(f'97-phase{phase}-{name}.png', r['screens'])
            self.assertEqual(r['removals'], removed)
        self.assertEqual(contact, {True, False})

    def test_runtime(self):
        """通过正式技能、角色与被动物件入口检查原表消费者和接收端。"""
        result = rust('game', ['at_launcher_roster'])
        for key in ('learning', 'mastery', 'weapon_mastery', 'draw', 'focus', 'steyr',
                    'cancel', 'cannon_cancel', 'cannon', 'mp_order'):
            self.assertIn('at_launcher_roster_' + key + ' ... ok', result)

    def test_stolen_skills(self):
        """手炮装入 2 后用 11 射击，受击按 42 和本人的 27 取机器人时长。两席均用本职业。"""
        result = rust('game', ['at_launcher_cross_'])
        for key in ('ice_fast_shoot', 'crisis'):
            self.assertIn('at_launcher_cross_' + key + ' ... ok', result)
        self.assertIn('test result: ok. 2 passed;', result)

    def test_controls(self):
        """双向录制 12、13、36、40、73 及 12 上射，角色和判交都走正式快捷栏。"""
        with tempfile.TemporaryDirectory() as path:
            result = rust('client', ['at_launcher_roster'], DNF_AT_LAUNCHER_FRAMES=path)
            for key in ('render', 'cannon_render', 'mobile'):
                self.assertIn('at_launcher_roster_' + key + ' ... ok', result)
            self.check_frames(Path(path))

    def check_frames(self, path):
        """也可直接核对整组测试刚写出的 PNG 和抽样帧记录，不再启动第二个客户端。"""
        for right in (0, 1):
            for skill, action, obj in ((12, '', 22200), (12, '-up', 22202), (13, '', 22201),
                                       (36, '', 22204), (40, '', 22203), (73, '', 22238)):
                prefix = f'{skill}-3-0-{right}{action}'
                data = json.loads((path / f'{prefix}.json').read_bytes())
                self.assertEqual((data['job'], data['right'], data['kind']), (5, right, 3))
                self.assertIn(str(obj), data['objects'])
                self.assertEqual(data['direction'], action)
                self.assertEqual(data['end'], [0, 0, 0, 0])
                self.assertEqual(sum(row['t'] == data['focus'] for row in data['frames']), 1)
                if skill == 73:
                    self.assertEqual(len(data['objects']['22238']), 1)
                    self.assertEqual(len(data['objects']['22239']), 1)
                self.assertEqual(data['layers_end'], 0)
                self.assertEqual(data['generators_end'], 0)
                self.assertEqual(data['frames'][0]['t'], 1)
                self.assertFalse(data['frames'][-1]['objects'])
                for row in data['frames']:
                    check_frame(path / f"{prefix}-{row['t']}.png")


if __name__ == '__main__':
    unittest.main()
