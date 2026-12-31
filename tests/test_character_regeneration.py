"""HP/MP 自动恢复逐位比较原 EXE，包含场景门、浮点边界与属性读取因果顺序。"""
from __future__ import annotations

import copy
import json
import os
import random
import subprocess
import unittest
from pathlib import Path
from reference_regeneration_exe import OriginalRegeneration, OriginalRegenerationClock

ROOT = Path(__file__).resolve().parents[1]
SUFFIX = '.exe' if os.name == 'nt' else ''
PROBE = Path(os.environ.get('GAME_REGENERATION_PROBE', ROOT/'target/debug/examples'/('regeneration_probe'+SUFFIX)))
RUNTIME_PROBE = Path(os.environ.get('GAME_REGENERATION_RUNTIME_PROBE', ROOT/'target/debug/examples'/('regeneration_runtime_probe'+SUFFIX)))


def case(**values):
    """显式提供隔离上下文；数值只是测试刺激，不是游戏默认恢复值。"""
    result = dict(state=dict(previous_ms=0, hp_fraction=0, mp_fraction=0), hp=120, mp=80,
                  environment=dict(pvp=False, ai=False, match_ms=0, recovery_ms=[1000, 1000],
                                   mode=3, scale=1, hp_rate=dict(base=130, multiplier=1),
                                   mp_rate=dict(base=10, multiplier=1), mp_after_hp=None))
    for key, value in values.items():
        if key in result:
            result[key] = value
        else:
            result['environment'][key] = value
    return result


def probe(cases):
    """运行实际 Rust 公共恢复入口，保留二进制 f32 位模式供严格比较。"""
    result = subprocess.run([str(PROBE)],
                            input=json.dumps(cases), text=True, capture_output=True, cwd=ROOT, check=True)
    return json.loads(result.stdout)


class RegenerationTests(unittest.TestCase):
    """完整原恢复入口与生产 Rust 共用同一批外部刺激。"""

    @classmethod
    def setUpClass(cls):
        """每组测试只装载一次固定哈希原映像。"""
        cls.native = OriginalRegeneration()

    def compare(self, cases):
        """期待值来自原机器码，不调用 Python 恢复公式。"""
        expected = [self.native.run(copy.deepcopy(value)) for value in cases]
        actual = probe(cases)
        for index, (left, right) in enumerate(zip(expected, actual, strict=True)):
            self.assertEqual(left, right, f'case {index}: {cases[index]}')
        return actual

    def test_fraction_and_signed_rates(self):
        """正负恢复和一单位上下界保留原单精度余额。"""
        cases = []
        for elapsed in [0, 1, 16, 999, 1000, 1001, 60000, 16777217]:
            for rate in [0, 1, -1, 10, -100, 1073741823]:
                for fraction in [0, 0.99999994, -0.99999994]:
                    value = case(recovery_ms=[elapsed, elapsed+1])
                    value['environment']['hp_rate'] = dict(base=rate, multiplier=1.125)
                    value['environment']['mp_rate'] = dict(base=rate, multiplier=0.33333334)
                    value['state']['hp_fraction'] = fraction
                    value['state']['mp_fraction'] = fraction
                    cases.append(value)
        self.compare(cases)

    def test_pvp_strict_gate_and_mode_four(self):
        """两分钟是严格大于；AI 继续，模式四不读取 HP 缩放。"""
        cases = [case(pvp=pvp, ai=ai, match_ms=elapsed, mode=mode, scale=2.5)
                 for pvp in [False, True] for ai in [False, True]
                 for elapsed in [119999, 120000, 120001] for mode in [0, 3, 4]]
        result = self.compare(cases)
        for value, output in zip(cases, result, strict=True):
            env = value['environment']
            skipped = env['pvp'] and not env['ai'] and env['match_ms'] > 120000
            if skipped:
                self.assertEqual(0, output['previous_ms'])
            elif env['mode'] == 4:
                self.assertNotIn(['scale'], output['calls'])

    def test_hp_callback_changes_mp_and_integer_wrap(self):
        """HP 请求后的 MP 属性必须再读，当前值加整数按 i32 回绕。"""
        values = [case(mp_after_hp=rate, hp=2147483647, mp=-2147483648)
                  for rate in [-1000, 0, 999, 2147483647]]
        self.compare(values)

    def test_random_attributes_clock_and_scale(self):
        """覆盖独立倍率、负缩放、时钟回绕及较大时间的精度边界。"""
        rng = random.Random(0x4bca10)
        values = []
        for _ in range(400):
            previous = rng.randint(-2147483648, 2147483647)
            now = (previous+rng.randint(0, 200000)+2147483648) % 4294967296-2147483648
            value = case(recovery_ms=[now, now], scale=rng.choice([0, 0.1, 1, 1.3, -0.25, 3.141592653589793]))
            value['state'] = dict(previous_ms=previous, hp_fraction=rng.uniform(-1, 1), mp_fraction=rng.uniform(-1, 1))
            for key in ['hp_rate', 'mp_rate']:
                value['environment'][key] = dict(base=rng.randint(-30000, 30000), multiplier=rng.uniform(-2, 3))
            values.append(value)
        self.compare(values)

    def test_original_pause_clock_and_wrapping(self):
        """恢复时钟逐次对比原停表/续表，部分暂停继续，完全暂停不补算。"""
        rng = random.Random(0xbc3dc0)
        cases = []
        for start in [0, 1000, 2147483500, -10000]:
            operations = []
            now = start
            for _ in range(40):
                now = (now+rng.randrange(0, 5000)+2147483648) % 4294967296-2147483648
                operations.append(dict(now_ms=now, pause=rng.choice([None, 0, 1, 2, 3])))
            cases.append(dict(start_ms=start, operations=operations))
        native = OriginalRegenerationClock()
        expected = [native.run(value) for value in cases]
        result = subprocess.run([str(RUNTIME_PROBE)],
                                input=json.dumps(dict(clocks=cases)), text=True, capture_output=True, cwd=ROOT, check=True)
        self.assertEqual(expected, json.loads(result.stdout)['clocks'])

    def test_real_actor_partial_pause_control_and_death(self):
        """通过实际职业对象的 update 验证公共实例与控制权、死亡门；不把隔离计算当作集成验收。"""
        result = subprocess.run([str(RUNTIME_PROBE)],
                                input=json.dumps(dict(runtime=True)), text=True, capture_output=True, cwd=ROOT, check=True)
        trace = json.loads(result.stdout)['runtime']
        self.assertEqual([v['hp']['value'] for v in trace], [100, 100, 101, 102, 102, 104, 0])
        self.assertEqual([v['mp']['value'] for v in trace], [100, 100, 101, 102, 102, 104, 104])
        self.assertEqual(trace[2]['pause'], 1)
        self.assertTrue(trace[-1]['hp']['dead'])
        # 无控制权及死亡期间仍消费整数余额，没有攒到恢复控制后一次补发。
        for value in trace[2:]:
            self.assertLess(abs(value['recovery']['hp_fraction']), 1)
            self.assertLess(abs(value['recovery']['mp_fraction']), 1)

    def test_mp_notification_end_to_end_and_object_clock_origin(self):
        """真实对象从恢复、延迟发送、正文编解码到接收写入及本地回放，验证跨符号时间边界。"""
        result=subprocess.run([str(RUNTIME_PROBE)],input=json.dumps(dict(synchronization=True)),
                              text=True,capture_output=True,cwd=ROOT,check=True)
        data=json.loads(result.stdout)['synchronization'];trace=data['trace']
        self.assertEqual([len(v['packets']) for v in trace],[0,0,0,0,1,0,0,1,0])
        self.assertEqual([v['sender']['synchronization_started_ms'] for v in trace],[-1,1000,1000,1000,-1,3001,3001,-1,-1])
        self.assertEqual([v['receiver']['value'] for v in trace],[1,1,1,1,102,102,102,104,104])
        for value in trace:
            self.assertEqual(value['feedback'],0)
            for notification in value['packets']:
                self.assertEqual(notification['packet']['identity'],[65535,32768])
                self.assertEqual(len(notification['body']),8)
        # 4BED6A 立即写入后，控制端不在帧尾重放旧通知。
        self.assertEqual(data['local']['immediate'],104)
        self.assertEqual(data['local']['pending'],[104])
        self.assertEqual(data['local']['mp']['value'],0)
        self.assertEqual(data['local']['outputs'],0)
        self.assertTrue(data['invalid']['malformed'])
        self.assertTrue(data['invalid']['mismatched'])
        self.assertEqual(data['invalid']['before'],data['invalid']['after'])
        self.assertEqual(data['unregistered']['outputs'],0)
        self.assertEqual(data['unregistered']['mp']['synchronization_started_ms'],1000)
        self.assertEqual(data['registered'],[dict(identity=[13,14],value=102)])


if __name__ == '__main__':
    unittest.main()
