"""原 937160/937300 的规则、等级、保护值与独立攻击源分支比较。"""
from __future__ import annotations
import itertools
import json
import os
from pathlib import Path
import random
import struct
import subprocess
import unittest
from unicorn import UC_HOOK_CODE
from reference_skill_exe import OriginalSkills
from test_pvf import ROOT

PROBE=Path(os.environ.get('GAME_INDEPENDENT_PROBE',ROOT/'target/town-review/debug/examples/independent_probe.exe'))


class OriginalIndependent(OriginalSkills):
    """原规则表、保护整数、CRT 截断和计算函数照常执行，不使用同构 Python 公式。"""
    def __init__(self):
        """观察原选择函数实际进入哪个数值入口，不临时覆盖已编译的原代码块。"""
        super().__init__();self.selecting=False;self.selected=False
        for address in (0x937300,0x9366a0):self.cpu.hook_add(UC_HOOK_CODE,self.select_branch,begin=address,end=address)

    def select_branch(self,cpu,address,size,data):
        """在被选择函数入口停止本次观察，不替换 937390 内的任何判断。"""
        if self.selecting:
            self.selected=address==0x937300;cpu.emu_stop()
    def setup_rules(self,rules):
        """建立原保护整数向量，保留原长度检查和索引访问。"""
        self.reset();pointer=0x20b7000 if rules else 0
        self.write_i(0x114f000,pointer);self.write_i(0x114f004,pointer+8*len(rules))
        for index,value in enumerate(rules):self.protect(pointer+index*8,value)

    def power(self,case):
        """直接调用原等级规则入口并读取未转为 f32 的结果。"""
        self.setup_rules(case['rules'])
        value=self.call(0x937160,[case['level'],case['parent_level'],case['additional']],floating=True)
        return struct.unpack('<Q',struct.pack('<d',value))[0]

    def independent(self,case):
        """执行原独立攻击入口和原 937390 选择分支；另一个分支只设识别用的固定返回标记。"""
        source=case['context'];self.setup_rules(source['rules']);address=0x20b6000
        self.cpu.mem_write(address,bytes(0x1d3))
        self.cpu.mem_write(address,struct.pack('<f',source['damage']))
        self.cpu.mem_write(address+0x2b,struct.pack('<f',source['multiplier']))
        self.cpu.mem_write(address+0x182,struct.pack('<Q',case['additional_power_bits']))
        self.cpu.mem_write(address+0x18d,bytes([source['parent_present'],source['independent_source'],source['source_level']&255,source['parent_level']&255]))
        self.write_i(address+0x191,case['source_flags'])
        value=self.call(0x937300,[address],floating=True)
        self.selecting=True
        self.call(0x937390,[address,0])
        self.selecting=False
        return dict(bits=struct.unpack('<Q',struct.pack('<d',value))[0],applies=self.selected)


class CharacterIndependentTests(unittest.TestCase):
    """把对象生命周期留在所有者机制中，本处逐位验证公共数值消费者和实际类型位分支。"""
    def test_level_cap_wrapping_and_rule_table(self):
        """规则不足七项走原缺省；等级只限制上界，合并等级保持原 32 位溢出。"""
        original=OriginalIndependent();rng=random.Random(0x937160)
        cases=[dict(level=level,parent_level=parent,additional=bonus,rules=rules) for level,parent,bonus,rules in itertools.product((-2147483648,-1,0,50,51,2147483647),(-1,0,2147483647),(-1,0,123),([], [1]*6,[10,2,20,3,5,30,7],[10,2,20,3,5,30,7,999]))]
        for _ in range(500):
            rules=[rng.randrange(-1000000,1000001) for _ in range(7)];rules[4]=rng.randrange(1,10000);rules[6]=rng.randrange(1,10000)
            cases.append(dict(level=rng.randrange(-2147483648,2147483648),parent_level=rng.randrange(-2147483648,2147483648),additional=rng.randrange(-2147483648,2147483648),rules=rules))
        process=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=30)
        self.assertEqual(process.returncode,0,process.stderr.decode());output=json.loads(process.stdout);self.assertEqual(len(output),len(cases))
        for case,actual in zip(cases,output):
            with self.subTest(case=case):self.assertEqual(actual,original.power(case))

    def test_source_flags_parent_and_crt_conversion(self):
        """类型 0x21 要求两个归属条件，类型 0x81 单独选择该入口；入口内部仍检查父对象。"""
        original=OriginalIndependent();cases=[]
        for flags,parent,independent,value in itertools.product((0,0x11,0x21,0x81,0x111,0xa1),(False,True),(False,True),(-2.9,0,3.9,16777217.5,2147483648.25)):
            cases.append(dict(context=dict(parent_present=parent,independent_source=independent,source_level=67,parent_level=20,additional_power=value,damage=1.33,multiplier=0.71,rules=[10,2,20,3,5,30,7]),additional_power_bits=struct.unpack('<Q',struct.pack('<d',value))[0],source_flags=flags))
        process=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=30)
        self.assertEqual(process.returncode,0,process.stderr.decode());output=json.loads(process.stdout);self.assertEqual(len(output),len(cases))
        for case,actual in zip(cases,output):
            with self.subTest(case=case):self.assertEqual(actual,original.independent(case))
