"""原最终速度 getter 与真实角色倍率、动画输出和物理消费者的接入回归。"""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import unittest
from reference_speed_getters_exe import OriginalSpeedGetters,OriginalSpeedMovement

ROOT=Path(__file__).resolve().parents[1]
PROBE=Path(os.environ.get('ATTRIBUTE_CONSUMERS_PROBE',ROOT/'target/debug/examples'/('attribute_consumers_probe.exe' if os.name=='nt' else 'attribute_consumers_probe')))


class CharacterSpeedGetterTests(unittest.TestCase):
    """期待值执行同版本原程序，不将生产结果回填到原属性或动画接口。"""

    @classmethod
    def setUpClass(cls):
        """构造真实活动对象，所有属性刺激只存在无窗口探针内。"""
        result=subprocess.run([str(PROBE)],capture_output=True,text=True,cwd=ROOT,check=True,timeout=60)
        cls.report=json.loads(result.stdout)

    def test_four_sources_match_original_and_raw_values_are_preserved(self):
        """移动、攻击、跳跃攻击和施放四种来源逐项核对原下限与 f32/CRT 边界。"""
        native=OriginalSpeedGetters()
        self.assertEqual(len(self.report['speeds']),84)
        for case in self.report['speeds']:
            self.assertEqual(case['consumed'],native.value(case),case)
            if case['base']==0:
                self.assertEqual(case['raw'],0)
            if case['base']==-1 and case['multiplier']==1.0:
                self.assertEqual(case['raw'],-1)

    def test_install_and_refresh_full_native_chain(self):
        """实际倍率、动画参数与物理速度逐位比较；独立倍率后允许零，不能再钳制。"""
        native=OriginalSpeedMovement()
        self.assertEqual(len(self.report['speed_lifecycle']),16)
        for case in self.report['speed_lifecycle']:
            self.assertEqual(case['trace'],native.sequence(case),case)


if __name__=='__main__':
    unittest.main()
