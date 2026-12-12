"""原完整 936960 防御率、固定减伤率及模式等级来源的逐位对照。"""
from __future__ import annotations
import itertools
import json
import os
from pathlib import Path
import random
import struct
import subprocess
import unittest
from reference_skill_exe import OriginalSkills
from exe_disasm import load_pe
from test_pvf import ROOT

PROBE=Path(os.environ.get('GAME_DEFENSE_PROBE',ROOT/'target/town-review/debug/examples/defense_probe.exe'))


class OriginalDefense(OriginalSkills):
    """完整原模式分支与运算执行，外部属性缩放虚入口只返回调用上下文提供的值。"""
    def __init__(self):
        """恢复原浮点保护读取器，属性缩放接口保留双精度返回值。"""
        super().__init__();raw,_,_,offset=load_pe(ROOT/'raw-exe/DNF.exe')
        self.cpu.mem_write(0x438b60,raw[offset(0x438b60):offset(0x438b60)+16])
        self.cpu.mem_write(0x44abc0,b'\xdd\x05'+struct.pack('<I',0x20b8d00)+b'\xc3')

    def defense(self,case):
        """建立真实模式 6/7 表来源，原函数自行选择等级并输出实际防御率。"""
        self.reset();address=0x20b6000;result=0x20b7000
        self.cpu.mem_write(address,bytes(0x1d3))
        self.cpu.mem_write(address+5,bytes([case['attack_type']]))
        self.cpu.mem_write(address+0x18a,bytes([case['mode']&255,case['defender_level']&255]))
        self.cpu.mem_write(address+0x1bc,bytes([case['double_level_term']]))
        for field,key in [(0x8b,'physical_defense'),(0x8f,'physical_defense_bonus'),(0x97,'magical_defense'),(0x9b,'magical_defense_bonus')]:self.write_i(address+field,case[key])
        for field,key in [(0x93,'physical_flat_reduction'),(0x9f,'magical_flat_reduction')]:self.cpu.mem_write(address+field,struct.pack('<f',case[key]))
        for target,key in [(0x114f02c,'physical_level_coefficient'),(0x114f06c,'magical_level_coefficient')]:
            self.protect(target,struct.unpack('<I',struct.pack('<f',case[key]))[0])
        self.write_i(0x108bdd8,0x20b8800)
        self.write_i(0x20b8838,0x20b8a00);self.write_i(0x20b8a64,0)
        self.write_i(0x20b883c,0x20b8a80);self.write_i(0x20b8af0,0)
        for pointer,target,key in [(0x1163da8,0x20b8b00,'mode6_level'),(0x1163a8c,0x20b8c00,'mode7_level')]:
            self.write_i(pointer,target);self.cpu.mem_write(target+2,struct.pack('<h',case[key]))
        self.cpu.mem_write(0x20b8d00,struct.pack('<d',case['defense_scaling']))
        self.call(0x936960,[result,result+4,address,0])
        return list(struct.unpack('<2I',self.cpu.mem_read(result,8)))


def fixture():
    """明确提供可变规则；这些测试系数不是游戏默认值。"""
    return dict(attack_type=0,mode=0,defender_level=1,mode6_level=30,mode7_level=40,physical_defense=123,
                physical_defense_bonus=0,physical_flat_reduction=0,magical_defense=456,magical_defense_bonus=0,
                magical_flat_reduction=0,physical_level_coefficient=200,magical_level_coefficient=300,double_level_term=False,defense_scaling=1)


class CharacterDefenseTests(unittest.TestCase):
    """按原显式存储点比较，不能依靠 Ghidra 的 float 强制转换文字推断精度。"""
    def test_modes_integer_loading_negative_defense_and_rounding(self):
        """覆盖 signed char 等级、模式短整数、分母下界与低等级负防御的独立分支。"""
        original=OriginalDefense();cases=[]
        for attack_type,mode,level,value in itertools.product(range(3),(0,4,6,7),(-1,0,1,9,10,127),(-2147483648,-1501,-1,0,1,16777217,2147483647)):
            case=fixture();case.update(attack_type=attack_type,mode=mode,defender_level=level,physical_defense=value,magical_defense=value,physical_defense_bonus=17,magical_defense_bonus=-35)
            cases.append(case)
        rng=random.Random(0x936960)
        for _ in range(600):
            case=fixture();case.update(attack_type=rng.randrange(3),mode=rng.choice([0,4,6,7]),defender_level=rng.randrange(-128,128),
                                       mode6_level=rng.randrange(-32768,32768),mode7_level=rng.randrange(-32768,32768),double_level_term=rng.choice([False,True]),defense_scaling=rng.uniform(-1,3))
            for key in ('physical_defense','magical_defense','physical_defense_bonus','magical_defense_bonus'):case[key]=rng.randrange(-2147483648,2147483648)
            for key in ('physical_flat_reduction','magical_flat_reduction','physical_level_coefficient','magical_level_coefficient'):case[key]=rng.uniform(-1000,1000)
            cases.append(case)
        queries=[dict(case,scaling_bits=struct.unpack('<Q',struct.pack('<d',case['defense_scaling']))[0]) for case in cases]
        process=subprocess.run([str(PROBE)],input=json.dumps(queries).encode(),capture_output=True,timeout=30)
        self.assertEqual(process.returncode,0,process.stderr.decode());output=json.loads(process.stdout);self.assertEqual(len(output),len(cases))
        for case,actual in zip(cases,output):
            with self.subTest(case=case):self.assertEqual(actual,original.defense(case))
