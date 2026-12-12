"""使用同版本原匹配机器码和独立按键序列验证公共 CNCommandChecker。"""
from __future__ import annotations
import itertools
import json
import os
from pathlib import Path
import random
import subprocess
import unittest

from reference_command_exe import OriginalCommands
from reference_pvf import Archive
from test_pvf import ROOT

PROBE = Path(os.environ.get('GAME_COMMAND_PROBE', ROOT / 'target/town-review/debug/examples/command_probe.exe'))


def command(keys, trigger='DOWN_ONCE', state=0, enabled=True, required=(), hold=0, interval=300):
    """生成明确的指令输入，不在 Python 中实现指令匹配公式。"""
    return dict(units=[dict(keys=list(group), hold_ms=hold, interval_ms=interval) for group in keys],
                required_held_keys=list(required), trigger=trigger, state=state, enabled=enabled)


def history(key, time, duration=0, down=True, changed=True):
    """构造原 STKeyHistoryUnit 的可复核字段。"""
    return dict(key=key, pressed_at_ms=time, duration_ms=duration, down=down, changed=changed)


def query(values):
    """批量驱动真正 Rust 公共指令入口。"""
    result = subprocess.run([str(PROBE)], input=json.dumps(values).encode(), capture_output=True, timeout=30)
    if result.returncode:
        raise AssertionError(result.stderr.decode())
    return json.loads(result.stdout)


class CharacterCommandTests(unittest.TestCase):
    """四种触发方式、锁存、输入历史和组合优先级均属于全职业公共机制。"""
    @classmethod
    def setUpClass(cls):
        """固定原代码哈希并直接读取来源键编号；不依赖创建页面只开放的职业。"""
        cls.original = OriginalCommands()
        ar = Archive.open(ROOT / 'dnf-client/Script.pvf')
        cls.key_index = ar.read('skill/rdarkeyindex.dat').decode('cp949')

    def compare_original(self, inputs):
        """每个状态的期待值来自原 0xB46990 及其原虚函数调用，而非 Python 状态机。"""
        actual = query(inputs)
        for index, (source, result) in enumerate(zip(inputs, actual)):
            expected = self.original.evaluate(source['command'], source['history'], source['now_ms'])
            with self.subTest(index=index, source=source):
                self.assertEqual(result['state'], expected)
                self.assertEqual(result['matched'], expected == 1 and source['command']['enabled'])

    def test_all_trigger_latch_and_enabled_states_match_original(self):
        """穷举四种模式、四个锁存状态、启用位及本帧按下/松开变化。"""
        values = []
        for trigger, state, enabled, down, changed, held in itertools.product(
                ['DOWN', 'DOWN_ONCE', 'UP', 'UP_ONCE'], range(4), [False, True], [False, True], [False, True], [0, 50, 100]):
            spec = command([[4]], trigger=trigger, state=state, enabled=enabled, hold=held)
            values.append(dict(kind='evaluate', command=spec, history=[history(4, 1000, 100, down, changed)], now_ms=1100))
        self.compare_original(values)

    def test_interval_simultaneous_and_hold_boundaries_match_original(self):
        """逐一覆盖 100 毫秒组内窗口及 150/300/500/1000 毫秒组间窗口的前一毫秒和临界点。"""
        values = []
        for gap in (150, 300, 500, 1000):
            for delta in (gap-1, gap, gap+1):
                spec = command([[3], [3]], interval=gap)
                rows = [history(3, 1000, 20, False, False), history(3, 1000+delta)]
                values.append(dict(kind='evaluate', command=spec, history=rows, now_ms=1000+delta))
        for span in (99, 100, 101):
            for hold in (0, 99, 100, 101):
                spec = command([[1, 4]], hold=hold)
                rows = [history(1, 1000, span+100), history(4, 1000+span, 100)]
                values.append(dict(kind='evaluate', command=spec, history=rows, now_ms=1100+span))
        self.compare_original(values)

    def test_varied_history_and_held_prerequisites_match_original(self):
        """包含多键顺序、已松开前置键、无关尾键和重复逻辑键，以原机器码判断是否匹配。"""
        rng = random.Random(0xb46990)
        values = []
        for _ in range(512):
            now = 1000
            rows = []
            for _ in range(rng.randrange(1, 7)):
                now += rng.randrange(0, 150)
                rows.append(history(rng.randrange(4), now, rng.randrange(100), rng.choice([True, False]), rng.choice([True, False])))
            groups = [rng.sample(range(4), rng.randrange(1, 3)) for _ in range(rng.randrange(1, 4))]
            spec = command(groups, trigger=rng.choice(['DOWN', 'DOWN_ONCE', 'UP', 'UP_ONCE']),
                           state=rng.randrange(4), required=rng.sample(range(4), rng.randrange(3)),
                           hold=rng.choice([0, 50, 100]), interval=rng.choice([150, 300, 500, 1000]))
            values.append(dict(kind='evaluate', command=spec, history=rows, now_ms=now+100))
        self.compare_original(values)

    def test_key_hold_release_and_repeat_history(self):
        """按住不重复生成记录，松开更新原按下记录；再次按下追加新记录并解除一次触发锁存。"""
        frames = [dict(now_ms=time, pressed=pressed) for time, pressed in [(0, [5]), (16, [5]), (32, []), (48, []), (64, [5])]]
        trace = query([dict(kind='replay', key_index=self.key_index, commands=[command([[5]])], frames=frames)])[0]
        self.assertEqual([row['states'] for row in trace], [[1], [2], [0], [0], [1]])
        self.assertEqual(trace[2]['history'], [history(5, 0, 32, False, True)])
        self.assertEqual(len(trace[-1]['history']), 2)
        self.assertFalse(trace[-1]['history'][0]['changed'])

    def test_skl_ampersand_and_timing_modifiers(self):
        """原 & 是按住条件，!、逗号和 ~ 结束一组；同组多个键保留顺序，数字指定按住时长。"""
        indexes = dict(UP=0, DOWN=1, LEFT=2, RIGHT=3, SKILL=4, ATTACK=5, JUMP=6, CREATURE=7, BUFF=8)
        simple, timed = query([
            dict(kind='parse', tokens=['(DOWN)', '&', '(SKILL)'], indexes=indexes),
            dict(kind='parse', tokens=['(LEFT)', '100', '!', '(RIGHT)', ',', '(SKILL)', '~', '`UP_ONCE`'], indexes=indexes)])
        self.assertEqual(simple['required_held_keys'], [1])
        self.assertEqual(simple['units'], [dict(keys=[4], hold_ms=0, interval_ms=300)])
        self.assertEqual([v['interval_ms'] for v in timed['units']], [150, 300, 1000])
        self.assertEqual(timed['units'][0]['hold_ms'], 100)
        self.assertEqual(timed['trigger'], 'UP_ONCE')

    def test_longer_command_claims_before_simple_command(self):
        """注册顺序不改变较长指令优先权；同一次输入不得再触发较短的尾键指令。"""
        frames = [dict(now_ms=time, pressed=pressed) for time, pressed in [(1000, [3]), (1010, []), (1500, [3]), (1510, [3]), (1520, [])]]
        trace = query([dict(kind='replay', key_index=self.key_index,
                            commands=[command([[3]]), command([[3], [3]], interval=500)], frames=frames)])[0]
        self.assertEqual(trace[2]['states'], [0, 1])
        self.assertEqual(trace[3]['states'], [0, 2])
