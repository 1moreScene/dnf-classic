"""校验原公共整数转换的截断、低位返回、无效输入与溢出，不套用 Rust 饱和行为。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import random
import struct
import subprocess
import unittest
from reference_numeric_exe import OriginalNumeric
from test_pvf import ROOT

PROBE = Path(os.environ.get('GAME_NUMERIC_PROBE', ROOT / 'target/town-review/debug/examples/numeric_probe.exe'))


class CharacterNumericTests(unittest.TestCase):
    """按完整浮点位模式比较，避免 JSON 或语言默认转换改变测试输入。"""
    @classmethod
    def setUpClass(cls):
        """一次加载同版本原转换器。"""
        cls.original = OriginalNumeric()

    def compare(self, bits):
        """把同一批位模式交给实际公共 Rust 函数和原机器码。"""
        result = subprocess.run([str(PROBE)], input=json.dumps(bits).encode(), capture_output=True, timeout=20)
        self.assertEqual(result.returncode, 0, result.stderr.decode())
        actual = json.loads(result.stdout)
        for source, observed in zip(bits, actual):
            with self.subTest(bits=hex(source)):
                self.assertEqual(observed, self.original.convert(source))

    def test_boundaries_fraction_nonfinite_and_low_word(self):
        """覆盖 i32/i64 两种边界、负零、非有限数，以及整数低 32 位而不是饱和截断。"""
        values = [0.0, -0.0, 0.5, -0.5, 1.99, -1.99, float('inf'), float('-inf'), float('nan')]
        for power in (31, 32, 53, 62, 63, 64):
            for sign in (-1, 1):
                for offset in (-1024, -1, 0, 1, 1024):
                    values.append(float(sign * 2 ** power + offset))
        self.compare([struct.unpack('<Q', struct.pack('<d', value))[0] for value in values])

    def test_randomized_ieee754_patterns(self):
        """固定种子跨全部指数域，包括极小数与无效整数范围。"""
        rng = random.Random(0xc5c294)
        self.compare([rng.getrandbits(64) for _ in range(1024)])
