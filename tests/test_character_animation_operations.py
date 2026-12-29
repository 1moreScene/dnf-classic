"""原动画累计时间、定位、暂停恢复及原计时器调用链对照。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_animation_operations_exe import OriginalAnimationOperations
from test_character_animation import case
from test_pvf import ROOT

PROBE = Path(os.environ.get('GAME_ANIMATION_OPERATIONS_PROBE', ROOT / 'target/town-review/debug/examples/animation_operations_probe.exe'))


def operations_case(delays, operations, speed=100, looping=False, loops=None):
    """构造明确的操作顺序；原始帧延迟与循环声明由两个独立运行时共同读取。"""
    result = case(delays, [], looping=looping, speed=speed, loops=loops)
    del result['times']
    result.update(frame_times=[-1, 0, 1, 2, len(delays), len(delays) + 1], operations=operations)
    return result


class CharacterAnimationOperationTests(unittest.TestCase):
    """直接执行原操作函数和原计时器，只有全局时钟源及视觉帧复制接口被替换。"""
    @classmethod
    def setUpClass(cls):
        """映射固定来源 EXE，不创建窗口、声音设备或运行来源客户端。"""
        cls.original = OriginalAnimationOperations()

    def compare(self, cases):
        """逐操作比较当前帧、局部重复数、开始结束时间及真实视觉帧复制顺序。"""
        result = subprocess.run([str(PROBE)], input=json.dumps(cases).encode(), capture_output=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stderr.decode())
        for index, (source, actual) in enumerate(zip(cases, json.loads(result.stdout))):
            with self.subTest(index=index, source=source):
                self.assertEqual(actual, self.original.replay_operations(source))

    def test_frame_time_preserves_original_two_integer_conversions(self):
        """原累计时间先乘一百并截断再除速度；大延迟下不能合并成一次浮点运算。"""
        self.compare([operations_case(delays, [], speed=speed)
                      for delays in ([100, 100, 80, 10000, 50], [0, 1, 2, 3], [2147483647, 1, -1])
                      for speed in (0, 1, 75.5, 100, 133, 850)])

    def test_seek_pause_resume_and_finished_restart(self):
        """暂停定位立即选帧，普通定位延迟选帧；恢复重新进入帧并保持原循环计数。"""
        operations = [dict(kind='advance', now_ms=0), dict(kind='advance', now_ms=25),
                      dict(kind='pause', now_ms=40, paused=True), dict(kind='advance', now_ms=100),
                      dict(kind='pause', now_ms=200, paused=False), dict(kind='advance', now_ms=200),
                      dict(kind='seek_frame', now_ms=300, frame=2), dict(kind='advance', now_ms=300),
                      dict(kind='pause', now_ms=310, paused=True), dict(kind='seek_elapsed', now_ms=400, elapsed_ms=20),
                      dict(kind='pause', now_ms=500, paused=False), dict(kind='advance', now_ms=10000),
                      dict(kind='seek_frame', now_ms=10001, frame=0), dict(kind='advance', now_ms=10001)]
        self.compare([operations_case([20, 30, 40, 50], operations, speed=speed, looping=looping, loops=loops)
                      for speed in (75, 100, 133) for looping in (False, True) for loops in (None, {2: (1, 2)})])

    def test_clock_wrap_and_negative_seek_match_original(self):
        """原时钟与偏移使用 32 位整数，回绕及负定位按原实际差值处理。"""
        operations = [dict(kind='advance', now_ms=0), dict(kind='seek_elapsed', now_ms=1, elapsed_ms=-100),
                      dict(kind='advance', now_ms=2), dict(kind='advance', now_ms=2147483640),
                      dict(kind='pause', now_ms=2147483645, paused=True),
                      dict(kind='advance', now_ms=-2147483640), dict(kind='pause', now_ms=-2147483630, paused=False),
                      dict(kind='advance', now_ms=-2147483620)]
        self.compare([operations_case([20, 30, 40], operations, looping=looping) for looping in (False, True)])

    def test_original_reset_and_start_pair_clears_finished_pause_and_local_loop(self):
        """实际执行 AD9BC0(1) 后 AD5C10，检查重复进入动作的计时与局部循环复位。"""
        operations=[dict(kind='advance',now_ms=0),dict(kind='advance',now_ms=60),dict(kind='pause',now_ms=70,paused=True),
                    dict(kind='restart',now_ms=100),dict(kind='advance',now_ms=100),dict(kind='advance',now_ms=150),
                    dict(kind='advance',now_ms=5000),dict(kind='restart',now_ms=5001),dict(kind='advance',now_ms=5001)]
        self.compare([operations_case([20,30,40],[dict(item,kind=kind) if item['kind']=='restart' else item for item in operations],speed=speed,looping=looping,loops=loops)
                      for kind in ('restart','reset_only') for speed in (0,75.5,100,133) for looping in (False,True) for loops in (None,{2:(0,2)})])

    def test_speed_change_relative_tolerance_and_cached_time(self):
        """原 ADE170 使用缓存时间而非先推进到当前时刻；暂停速度调整也保留局部重复数。"""
        operations = [dict(kind='advance', now_ms=0), dict(kind='advance', now_ms=25),
                      dict(kind='change_speed', now_ms=100, speed=100.00000762939453),
                      dict(kind='change_speed', now_ms=200, speed=200), dict(kind='advance', now_ms=201),
                      dict(kind='pause', now_ms=300, paused=True), dict(kind='change_speed', now_ms=500, speed=75.5),
                      dict(kind='pause', now_ms=600, paused=False), dict(kind='advance', now_ms=650),
                      dict(kind='change_speed', now_ms=700, speed=0), dict(kind='advance', now_ms=800),
                      dict(kind='change_speed', now_ms=900, speed=133), dict(kind='advance', now_ms=1000)]
        self.compare([operations_case([20, 30, 40, 50], operations, speed=100, looping=looping, loops=loops)
                      for looping in (False, True) for loops in (None, {2: (1, 2)})])

    def test_dimension_warning_speed(self):
        """按 Jeff 的 WARNING MARK 速度范围逐值对照 48012 模式一原 ANI 的切帧和结束时钟。"""
        from reference_ani import parse
        from reference_pvf import Archive
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        clip = parse(pvf.read('passiveobject/common/animation/magictargetwarning.ani'))
        delays = [p['value']['value'] for frame in clip['frames']
                  for p in frame['parameters'] if p['tag'] == '[DELAY]']
        self.assertEqual(len(delays), len(clip['frames']))
        self.compare([operations_case(delays, [
            dict(kind='change_speed', now_ms=0, speed=speed),
            dict(kind='advance', now_ms=1),
            dict(kind='advance', now_ms=1000),
        ]) for speed in range(-95, 105)])
        # 无限循环的负延迟永远无法追上经过时间。只向 Rust 提交错误输入，不在原映像中执行死循环。
        invalid = operations_case(delays, [dict(kind='change_speed', now_ms=0, speed=-1)], looping=True)
        result = subprocess.run([str(PROBE)], input=json.dumps([invalid]).encode(), capture_output=True, timeout=5)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(b'invalid animation speed', result.stderr)

    def test_randomized_operations_with_original_timer(self):
        """改变定位目标、暂停和局部循环，不在 Python 中计算任何预期动画时钟。"""
        rng = random.Random(0xadb2a0)
        cases = []
        for _ in range(128):
            delays = [rng.randrange(10, 200) for _ in range(rng.randrange(2, 9))]
            now = 0
            operations = [dict(kind='advance', now_ms=0)]
            for _ in range(24):
                now += rng.randrange(1, 500)
                kind = rng.choice(['advance', 'pause', 'seek_elapsed', 'seek_frame', 'change_speed'])
                operation = dict(kind=kind, now_ms=now)
                if kind == 'pause':
                    operation['paused'] = bool(rng.randrange(2))
                elif kind == 'seek_elapsed':
                    operation['elapsed_ms'] = rng.randrange(-10, 2000)
                elif kind == 'seek_frame':
                    operation['frame'] = rng.randrange(len(delays))
                elif kind == 'change_speed':
                    operation['speed'] = rng.choice([0, 1, 75.5, 100, 133, 200])
                operations.append(operation)
            loops = {len(delays) - 1: (0, rng.randrange(1, 5))} if rng.randrange(2) else None
            cases.append(operations_case(delays, operations, speed=rng.randrange(10, 300), looping=bool(rng.randrange(2)), loops=loops))
        self.compare(cases)
