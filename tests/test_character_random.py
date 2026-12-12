"""原随机状态推进与插值的逐位对照，供完整命中、暴击和伤害链复用。"""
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
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX
from test_pvf import ROOT

PROBE = Path(os.environ.get('GAME_RANDOM_PROBE', ROOT / 'target/town-review/debug/examples/random_probe.exe'))


def run(cases):
    """运行实际 Rust 公共函数，避免测试另写随机算法。"""
    process=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=20)
    if process.returncode:raise RuntimeError(process.stderr.decode())
    return json.loads(process.stdout)


class CharacterRandomTests(unittest.TestCase):
    """在隔离映像执行两个原入口；时钟是明确输入，随机序列不重写作期待值。"""
    def test_original_global_clock_seed_and_explicit_pointer_skip_clock(self):
        """交错显式/全局状态；时钟回绕、重复时间及全局种子变化均逐位比较。"""
        original=OriginalSkills();ticks=[];calls=[]
        def clock(cpu,address,size,data):
            """仅为原 timeGetTime 导入提供本用例的下一份时钟。"""
            cpu.reg_write(UC_X86_REG_EAX,ticks[len(calls)]);calls.append(address)
        original.cpu.mem_write(original.code+0xa300,b'\xc3');original.write_i(0xd015f8,original.code+0xa300)
        original.cpu.hook_add(UC_HOOK_CODE,clock,begin=original.code+0xa300,end=original.code+0xa300)
        rng=random.Random(0x92b830);cases=[]
        for explicit in (None,0,1,0x7fffffff,0x80000000,0xffffffff):
            for _ in range(24):
                cases.append({'explicit':explicit,'global':rng.getrandbits(32),'ticks':[rng.choice([0,1,0x7fffffff,0x80000000,0xffffffff,rng.getrandbits(32)]) for _ in range(64)],'use_explicit':[bool(rng.getrandbits(1)) for _ in range(64)]})
        for case,actual in zip(cases,run(cases)):
            ticks=case['ticks'];calls=[];original.write_i(0x10285e8,case['global']);pointer=0 if case['explicit'] is None else 0x20b6000
            if pointer:original.write_i(pointer,case['explicit'])
            values=[original.call(0x92b830,[pointer if use_explicit else 0])&0xffffffff for use_explicit in case['use_explicit']]
            explicit=struct.unpack('<I',original.cpu.mem_read(pointer,4))[0] if pointer else None
            self.assertEqual(actual,{'explicit':explicit,'global':struct.unpack('<I',original.cpu.mem_read(0x10285e8,4))[0],'values':values,'clock_calls':len(calls)})
    def test_random_seed_lifetime_and_null_pointer(self):
        """序列输出与最终状态都要一致，空指针不能偷偷改为系统随机。"""
        original=OriginalSkills();rng=random.Random(0x92b8a0)
        cases=[dict(seed=seed,count=count) for seed,count in itertools.product([None,0,1,0x7fffffff,0x80000000,0xffffffff]+[rng.getrandbits(32) for _ in range(160)],(0,1,31))]
        for source,actual in zip(cases,run(cases)):
            address=0x20b6000 if source['seed'] is not None else 0
            if address:original.write_i(address,source['seed'])
            expected=[original.call(0x92b8a0,[address]) & 0xffffffff for _ in range(source['count'])]
            seed=struct.unpack('<I',original.cpu.mem_read(address,4))[0] if address else None
            with self.subTest(source=source):self.assertEqual(actual,dict(seed=seed,values=expected))

    def test_range_interpolation_native_precision_and_boundary_order(self):
        """涵盖反向端点、负长度、首尾及整数溢出边缘，先比较 count<=index 的原分支。"""
        original=OriginalSkills()
        cases=[dict(first=first,last=last,index=index,steps=steps) for first,last in ((-13.5,13.5),(100,-100),(0.1,0.7))
               for index,steps in itertools.product((-2147483648,-1,0,1,99,100,2147483647),(-1,0,1,100,2147483647))]
        for source,actual in zip(cases,run(cases)):
            args=[struct.unpack('<I',struct.pack('<f',source[key]))[0] for key in ('first','last')]+[source['index'],source['steps']]
            value=original.call(0x92af70,args,floating=True)
            with self.subTest(source=source):self.assertEqual(actual['bits'],struct.unpack('<Q',struct.pack('<d',value))[0])
