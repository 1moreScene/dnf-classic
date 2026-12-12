"""上挑参数及实际两个原缓存动画的控制生命周期，覆盖提前中断与重复结束帧。"""
from __future__ import annotations
import itertools
import json
import os
from pathlib import Path
import random
import re
import subprocess
import unittest
from unicorn import UcError
from reference_upper_slash_exe import OriginalUpperSlash
from reference_pvf import Archive
from test_pvf import ROOT
PROBE=Path(os.environ.get('GAME_UPPER_SLASH_PROBE',ROOT/'target/town-review/debug/examples/upper_slash_probe.exe'))


class UpperSlashTests(unittest.TestCase):
    """数据来自真实 PVF，预期结果来自原 x86；不把 JSON 探针误作游戏状态实现。"""
    def compare(self,cases):
        """比较原攻击字段和完整有序调用，确认原缩放两份动画且反复结束移除没有被跳过。"""
        result=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=30)
        self.assertEqual(result.returncode,0,result.stderr.decode());actual=json.loads(result.stdout);self.assertEqual(len(actual),len(cases))
        original=OriginalUpperSlash()
        for index,(case,value) in enumerate(zip(cases,actual)):self.assertEqual(value,original.run_upper(case),f'case {index}: {case}')

    def test_actual_skill_levels_weapon_scales_and_early_exit(self):
        """等级表所有行、六种武器、阶段跳帧和早退均在同一个原对象上运行。"""
        source=Archive.open(ROOT/'dnf-client/Script.pvf').read('skill/swordman/upperslash.skl').decode('cp949')
        section=source.split('[level info]',1)[1].split('[/level info]',1)[0];tokens=[int(value) for value in re.findall(r'-?\d+',section)]
        width=tokens[0];values=tokens[1:]
        self.assertEqual(width,4);rows=[values[index:index+width] for index in range(0,len(values),width)];self.assertEqual(len(rows),20)
        cases=[]
        for row,weapon,early in itertools.product(rows,range(6),(False,True)):
            operations=[dict(kind='update',frame=frame,weapon_kind=weapon,finished=frame>=8) for frame in ((0,1) if early else (0,1,2,2,3,8,8))]+[dict(kind='leave')]
            cases.append(dict(row=row,weapon_kind=weapon,operations=operations))
        self.compare(cases)

    def test_modified_values_preserve_native_integer_order_and_frame_jumps(self):
        """修改后的参数参与原截断/溢出顺序；不是以攻速作为伤害除数。"""
        rng=random.Random(0x79d1b6);cases=[]
        for _ in range(256):
            row=[rng.choice([-1000,-1,1,99,100,101,206,2147483647]),rng.randrange(-1000,1001),rng.randrange(-1000,1001),rng.randrange(-2147483648,2147483648)]
            weapon=rng.choice([-1,0,1,2,3,4,5,99]);operations=[dict(kind='update',frame=frame,weapon_kind=weapon,finished=bool(rng.getrandbits(1))) for frame in (rng.choice([-1,1,2,3,9]),9,9)]+[dict(kind='leave')]
            cases.append(dict(row=row,weapon_kind=weapon,operations=operations))
        self.compare(cases)

    def test_invalid_damage_denominator_is_diagnostic(self):
        """分母为零和 INT_MIN/-1 均由原 IDIV 触发异常，不能填造伤害值。"""
        original=OriginalUpperSlash()
        for row in ([0,350,100,9],[-1,350,100,536870912]):
            case=dict(row=row,weapon_kind=0,operations=[])
            with self.assertRaises(UcError):original.run_upper(case)
            result=subprocess.run([str(PROBE)],input=json.dumps([case]).encode(),capture_output=True,timeout=10)
            self.assertNotEqual(result.returncode,0);self.assertIn(b'native UpperSlash damage division fault',result.stderr)
