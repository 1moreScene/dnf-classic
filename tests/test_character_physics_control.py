"""物理控制门和停止时间的原完整函数比较，覆盖相对浮点阈值及不重启未改变的加速度。"""
from __future__ import annotations
import json
import os
from pathlib import Path
import random
import struct
import subprocess
import unittest
from reference_physics_control_exe import OriginalPhysicsControl
from test_pvf import ROOT

PROBE = Path(os.environ.get('GAME_PHYSICS_CONTROL_PROBE', ROOT / 'target/town-review/debug/examples/physics_control_probe.exe'))


class PhysicsControlTests(unittest.TestCase):
    """控制端和强制物理记录使用同一份轴状态，原函数直接产生期待值。"""
    def test_full_original_functions_all_axes_and_vector_storage(self):
        """速度差严格大于 FLT_EPSILON 才更新；反向减速截止无控制或同步门。"""
        original = OriginalPhysicsControl(); rng = random.Random(0x522130); cases = []
        for external in (False,True):
            for attached in (False,True):
                for controlled in (False,True):
                    for start in (0.0,-0.0,1.0,-1.0,16777216.0,0.0001):
                        for acceleration in (-2147483648,-1000,0,1000,2147483647):
                            state = dict(axes=[dict(position=0,velocity=start,acceleration=acceleration,acceleration_remaining_ms=42) for _ in range(3)],
                                         owner_attached=attached,locally_controlled=controlled,synchronization_needed=0)
                            operations = []
                            for axis in range(3):
                                base_bits = struct.unpack('<I',struct.pack('<f',start))[0]
                                for bits in (base_bits, base_bits+1, base_bits+2):
                                    value = struct.unpack('<f',struct.pack('<I',bits))[0]
                                    operations.append(dict(kind='velocity',axis=axis,value=value))
                                operations += [dict(kind='acceleration',axis=axis,value=acceleration), dict(kind='stop',axis=axis),
                                               dict(kind='remaining',axis=axis,value=rng.choice([-2147483648,-1,0,2147483647])),
                                               dict(kind='acceleration',axis=axis,value=-acceleration if acceleration!=-2147483648 else 2147483647),
                                               dict(kind='stop',axis=axis)]
                            cases.append(dict(state=state,external_vector=external,operations=operations))
        result = subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=30)
        self.assertEqual(result.returncode,0,result.stderr.decode())
        for at,(case,actual) in enumerate(zip(cases,json.loads(result.stdout))):
            expected = original.run_control(case)
            if actual!=expected: (ROOT/'artifacts/character-actions/physics-control-mismatch.json').write_text(json.dumps(dict(source=case,actual=actual,expected=expected),indent=2),encoding='utf-8')
            self.assertEqual(actual,expected,f'case {at}; see physics-control-mismatch.json')
