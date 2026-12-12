"""完整原 9366A0 攻击基础函数与显式写回精度的逐位比较。"""
from __future__ import annotations
import itertools
import json
import os
from pathlib import Path
import random
import struct
import subprocess
import unittest
from test_character_defense import OriginalDefense
from test_pvf import ROOT

PROBE=Path(os.environ.get('GAME_OFFENSE_PROBE',ROOT/'target/town-review/debug/examples/offense_probe.exe'))


class OriginalOffense(OriginalDefense):
    """原全部运算照常执行，44ABC0 只根据原实际请求的类别读取测试提供的规则。"""
    def __init__(self):
        """创建类别索引的双精度规则返回接口，不替换原分支或乘除。
        """
        super().__init__()
        self.cpu.mem_write(0x44abc0,bytes.fromhex('8b442408 dd04c5')+struct.pack('<I',0x20b9000)+b'\xc3')

    def offense(self,case):
        """建立原紧凑结构，函数返回继续保留原 53 位寄存器结果。"""
        self.reset();address=0x20b6000;self.cpu.mem_write(address,bytes(0x1d3))
        self.cpu.mem_write(address+4,bytes([case['weapon_damage_apply'],case['attack_type']]))
        self.cpu.mem_write(address+0x18a,bytes([case['mode']&255]))
        for field,key in [(0,'damage'),(6,'damage_bonus'),(0x2f,'physical_weapon_attack'),(0x33,'magical_weapon_attack'),
                          (0x37,'physical_attack_bonus'),(0x3b,'magical_attack_bonus'),(0x3f,'strength'),(0x43,'intelligence'),(0x47,'appendage_damage_addition')]:
            self.cpu.mem_write(address+field,struct.pack('<f',case[key]))
        for field,key in [(0x114f074,'physical_strength_divisor'),(0x114f024,'magical_intelligence_divisor')]:
            self.protect(field,struct.unpack('<I',struct.pack('<f',case[key]))[0])
        for index,key in [(0,'base_damage_scaling'),(3,'physical_stat_scaling'),(5,'magical_stat_scaling')]:
            self.cpu.mem_write(0x20b9000+index*8,struct.pack('<d',case[key]))
        value=self.call(0x9366a0,[address,0],floating=True)
        return struct.unpack('<Q',struct.pack('<d',value))[0]


def fixture():
    """明确提供全部外部规则，数值是测试上下文而非游戏缺省配置。"""
    return dict(damage=0,damage_bonus=0,weapon_damage_apply=True,attack_type=0,mode=0,physical_weapon_attack=100,
                magical_weapon_attack=200,physical_attack_bonus=0,magical_attack_bonus=0,strength=123,intelligence=456,
                appendage_damage_addition=0,physical_strength_divisor=250,magical_intelligence_divisor=250,
                base_damage_scaling=1,physical_stat_scaling=1,magical_stat_scaling=1)


class CharacterOffenseTests(unittest.TestCase):
    """攻击参数、武器、属性和附加效果仅在原公共函数处理，不为职业另写公式。"""
    def test_weapon_types_modes_bonuses_and_register_precision(self):
        """无视防御类型仍可追加物理武器攻击，但不走力量/智力分支；模式 4 不缩放属性。
        """
        original=OriginalOffense();cases=[]
        for attack_type,mode,weapon,bonus in itertools.product(range(4),(0,4,6,7),(False,True),(-100,0,17,100)):
            case=fixture();case.update(attack_type=attack_type,mode=mode,weapon_damage_apply=weapon,damage_bonus=bonus,
                                      damage=1.333333,physical_stat_scaling=1.7,magical_stat_scaling=0.7,base_damage_scaling=1.11111111)
            cases.append(case)
        rng=random.Random(0x9366a0)
        for _ in range(1200):
            case=fixture();case.update(attack_type=rng.randrange(4),mode=rng.choice([0,4,6,7]),weapon_damage_apply=rng.choice([False,True]))
            for key in ('damage','damage_bonus','physical_weapon_attack','magical_weapon_attack','physical_attack_bonus','magical_attack_bonus','strength','intelligence','appendage_damage_addition'):
                case[key]=rng.uniform(-100000,100000)
            for key in ('physical_stat_scaling','magical_stat_scaling','base_damage_scaling'):case[key]=rng.uniform(-2,3)
            for key in ('physical_strength_divisor','magical_intelligence_divisor'):case[key]=rng.uniform(1,1000)
            cases.append(case)
        queries=[dict(case,scaling_bits=[struct.unpack('<Q',struct.pack('<d',case[key]))[0] for key in ('base_damage_scaling','physical_stat_scaling','magical_stat_scaling')]) for case in cases]
        process=subprocess.run([str(PROBE)],input=json.dumps(queries).encode(),capture_output=True,timeout=30)
        self.assertEqual(process.returncode,0,process.stderr.decode());output=json.loads(process.stdout);self.assertEqual(len(output),len(cases))
        for case,actual in zip(cases,output):
            with self.subTest(case=case):self.assertEqual(actual,original.offense(case))
