"""对照原完整 936790，区分攻击信息、活动对象、被动对象、背击和防御方暴击抵抗。"""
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
from test_pvf import ROOT
from exe_disasm import load_pe

PROBE=Path(os.environ.get('GAME_CRITICAL_PROBE',ROOT/'target/town-review/debug/examples/critical_probe.exe'))


class OriginalCritical(OriginalSkills):
    """恢复原保护浮点 getter，暴击和随机函数完整执行，不替换概率或伤害运算。"""
    def __init__(self):
        """仅初始化共享保护池，保留原静态概率常量及原随机状态推进。"""
        super().__init__();raw,_,_,offset=load_pe(ROOT/'raw-exe/DNF.exe')
        self.cpu.mem_write(0x438b60,raw[offset(0x438b60):offset(0x438b60)+16])

    def critical(self,case):
        """按实际紧凑参数结构赋值，调用原函数后读取伤害、AL 布尔值和最终种子。"""
        self.reset();context=case['context'];address=0x20b6000;damage=0x20b7000;seed=0x20b7010
        self.cpu.mem_write(address,bytes(0x1d3))
        for field,key in [(5,'attack_type'),(0x18e,'attacker_is_passive'),(0x1b5,'back_attack')]:
            self.cpu.mem_write(address+field,bytes([context[key]]))
        for field,key in [(0x195,'attacker_flags'),(0x199,'defender_flags')]:self.write_i(address+field,context[key])
        for field,key in [(0x13,'attack_critical_hit'),(0x17,'extra_back_critical_hit'),(0x4b,'physical_critical_hit'),
                          (0x4f,'magical_critical_hit'),(0x53,'physical_back_critical_hit'),(0x57,'magical_back_critical_hit'),
                          (0x5b,'passive_critical_hit'),(0xbf,'defender_critical_resistance'),(0x6f,'critical_damage_rate')]:
            self.cpu.mem_write(address+field,struct.pack('<f',context[key]))
        self.protect(0x114f034,struct.unpack('<I',struct.pack('<f',context['base_critical_multiplier']))[0])
        self.cpu.mem_write(damage,struct.pack('<f',case['damage']));self.write_i(seed,case['seed'])
        value=self.call(0x936790,[address,damage,seed])
        return dict(critical=bool(value&255),damage_bits=struct.unpack('<I',self.cpu.mem_read(damage,4))[0],seed=struct.unpack('<I',self.cpu.mem_read(seed,4))[0])


def fixture():
    """所有可变规则由输入显式提供，测试倍率不作为游戏配置默认值。"""
    return dict(context=dict(attack_type=0,attacker_flags=0x111,defender_flags=0x111,attacker_is_passive=False,
                             back_attack=False,attack_critical_hit=0,extra_back_critical_hit=0,physical_critical_hit=0,
                             magical_critical_hit=0,physical_back_critical_hit=0,magical_back_critical_hit=0,
                             passive_critical_hit=0,defender_critical_resistance=0,critical_damage_rate=1,base_critical_multiplier=1.5),damage=123.456,seed=1)


class CharacterCriticalTests(unittest.TestCase):
    """比较实际公共伤害修正，不使用现代版本暴击公式生成期待值。"""
    def test_object_flags_back_attack_probability_and_precision(self):
        """覆盖所有对象类型分支、负概率、超过百分百以及倍率和伤害单精度边缘。"""
        original=OriginalCritical();cases=[]
        for attack_type,attacker,defender,passive,back in itertools.product(range(3),(0,0x11,0x81,0x111),(0,0x11),(False,True),(False,True)):
            case=fixture();case['context'].update(attack_type=attack_type,attacker_flags=attacker,defender_flags=defender,attacker_is_passive=passive,back_attack=back,
                                                attack_critical_hit=7.25,extra_back_critical_hit=1.4,physical_critical_hit=9.75,magical_critical_hit=4.125,
                                                physical_back_critical_hit=10.8,magical_back_critical_hit=9.3,passive_critical_hit=75,defender_critical_resistance=3.4)
            cases.append(case)
        rng=random.Random(0x936790)
        for _ in range(1200):
            case=fixture();case.update(seed=rng.getrandbits(32),damage=rng.uniform(-1000000,1000000))
            case['context'].update(attack_type=rng.randrange(3),attacker_flags=rng.choice([0,0x11,0x81,0x111]),defender_flags=rng.choice([0,0x11]),
                                   attacker_is_passive=rng.choice([False,True]),back_attack=rng.choice([False,True]))
            for key in ('attack_critical_hit','extra_back_critical_hit','physical_critical_hit','magical_critical_hit','physical_back_critical_hit','magical_back_critical_hit','passive_critical_hit','defender_critical_resistance'):
                case['context'][key]=rng.uniform(-10,130)
            case['context'].update(critical_damage_rate=rng.uniform(-1,4),base_critical_multiplier=rng.uniform(0,3));cases.append(case)
        process=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=30)
        self.assertEqual(process.returncode,0,process.stderr.decode());output=json.loads(process.stdout);self.assertEqual(len(output),len(cases))
        for case,actual in zip(cases,output):
            with self.subTest(case=case):self.assertEqual(actual,original.critical(case))
