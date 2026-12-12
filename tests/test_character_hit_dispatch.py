"""直接运行原完整命中通知与 Rust 比较，包含两次前置回调、共享随机及真实 25 字节正文。"""
from __future__ import annotations
import copy
import json
import os
from pathlib import Path
import random
import subprocess
import unittest
from reference_hit_dispatch_exe import OriginalHitDispatch
from test_pvf import ROOT
PROBE=Path(os.environ.get('GAME_HIT_DISPATCH_PROBE',ROOT/'target/town-review/debug/examples/hit_dispatch_probe.exe'))
PEER_PROBE=Path(os.environ.get('PEER_PROBE',ROOT/'target/town-review/debug/examples/peer_probe.exe'))


def source():
    """独立对象、时钟和属性上下文；没有从 Rust 的判定结果生成期望分支。"""
    return dict(request=dict(attacker=1,target=2,contact=dict(origin=[1.25,2.75,-3.5],size=[4.75,5.25,6.875]),require_target_control=False,check_stuck=True),
                direction=dict(hit_direction=0,attacker_flags=0x11,attacker_x=0,target_x=100,attacker_facing='Right',attacker_horizontal_motion=0),
                target_facing='Left',weapon=True,damage_bits=0x3f800000,absolute=0,rate=0,increase=False,count=1,owner=True,passive=False,prototype=False,attacker_modifier=0,target_modifier=0,
                mode_a=False,mode_b=False,target_flags=0x11,allowed=True,hit_started=-1,same_previous=False,actor_now=1000,stuck=dict(last_stuck_ms=-1),global_seed=87654321,ticks=[1000,1001],deltas=[[0]*6,[0]*6],identifiers=[[123,456],[789,65535]])


class HitDispatchTests(unittest.TestCase):
    """率、时钟和通知均由原函数产生；目标属性接口本身仍单独作为边界说明。"""
    @classmethod
    def setUpClass(cls):
        """隔离实际原分派器、方向、保护浮点、插值与全局随机状态。"""
        cls.original=OriginalHitDispatch()

    def compare(self,cases):
        """比较每个原前置调用顺序、最终概率位模式和完整报文字节。"""
        process=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=60)
        if process.returncode:raise RuntimeError(process.stderr.decode())
        for index,(case,actual) in enumerate(zip(cases,json.loads(process.stdout))):
            expected=self.original.run_dispatch(case)
            if actual!=expected:(ROOT/'artifacts/character-actions/hit-dispatch-mismatch.json').write_text(json.dumps(dict(source=case,actual=actual,expected=expected),indent=2),encoding='utf-8')
            self.assertEqual(actual,expected,f'case {index}; see hit-dispatch-mismatch.json')

    def test_original_gates_callbacks_contact_quantization_and_seed(self):
        """空对象、控制门、碰撞归属和 STUCK 跳过，回调后的接触框才用于发送。"""
        cases=[]
        for attacker,target in ((None,2),(1,None),(1,2),(3,4)):
            for required,allowed,check,flags in ((False,True,True,0x11),(True,False,True,0x11),(True,True,False,0x11),(False,True,True,0)):
                case=source();case['request'].update(attacker=attacker,target=target,require_target_control=required,check_stuck=check);case.update(allowed=allowed,target_flags=flags,deltas=[[.5,-1.25,2.5,3,-4,5],[-.25,.75,-1.5,-3,4,-5]]);cases.append(case)
        for value in (-2147483648,-32769,-32768,-1.75,-0.0,0.0,32767,32768,65535,2147483648):
            case=source();case['request']['contact']=dict(origin=[value]*3,size=[value]*3);case['request']['check_stuck']=False;cases.append(case)
        self.compare(cases)

    def test_original_stuck_rate_history_recovery_and_shared_random(self):
        """最近命中 50ms 门、背击、重复计数溢出、双方单精度修正和 STUCK 恢复插值。"""
        rng=random.Random(0x4faf50);cases=[]
        for _ in range(768):
            case=source();case.update(rate=rng.choice([-100,-5,-3,-.1,0,.1,3,25,100,16777216]),increase=bool(rng.getrandbits(1)),count=rng.choice([-1,0,1,2,3,46341,2147483647]),owner=bool(rng.getrandbits(1)),passive=bool(rng.getrandbits(1)),prototype=bool(rng.getrandbits(1)),attacker_modifier=rng.choice([-20,-.1,0,.1,3,16777216]),target_modifier=rng.choice([-20,-1.23456789,0,.1,100,16777217.125]),mode_a=bool(rng.getrandbits(1)),mode_b=bool(rng.getrandbits(1)),hit_started=rng.choice([-1,949,950,951,1000,1001]),same_previous=bool(rng.getrandbits(1)),global_seed=rng.getrandbits(32),ticks=[rng.getrandbits(32),rng.getrandbits(32)])
            case['direction'].update(hit_direction=rng.randrange(5),attacker_flags=rng.choice([0,0x11]),attacker_x=rng.choice([-150,0,150]),target_x=rng.choice([-150,0,150]),attacker_facing=rng.choice(['Left','Right']),attacker_horizontal_motion=rng.choice([-100,0,100]))
            case['target_facing']=rng.choice(['Left','Right']);case['stuck']['last_stuck_ms']=rng.choice([-1,-9001,-9000,-8999,0,1000,1001,2147483647,-2147483648]);cases.append(case)
        self.compare(cases)

    def test_hit_body_boundaries_and_original_nonzero_boolean(self):
        """正文保留六个接触字段的不同宽度；原接收布尔按非零处理，截断/尾部额外字节拒绝。"""
        import struct
        body=struct.pack('<4HI5hBH',1,65535,2,65534,0x80000000,-32768,-1,0,1,32767,0,65535)
        queries=[dict(hit_body=list(body[:22]+bytes([value])+body[23:])) for value in range(256)]
        result=subprocess.run([str(PEER_PROBE)],input=json.dumps(queries).encode(),capture_output=True,timeout=10)
        self.assertEqual(result.returncode,0,result.stderr.decode())
        actual=json.loads(result.stdout)
        self.assertEqual([item['hit']['stuck'] for item in actual],[bool(value) for value in range(256)])
        self.assertEqual(actual[0]['hit']['contact_x_bits'],0x80000000);self.assertEqual(actual[0]['hit']['contact_remaining'],[-32768,-1,0,1,32767]);self.assertEqual(actual[0]['hit']['random_seed'],65535)
        for raw in [body[:at] for at in range(25)]+[body+bytes(1)]:
            result=subprocess.run([str(PEER_PROBE)],input=json.dumps([dict(hit_body=list(raw))]).encode(),capture_output=True,timeout=5);self.assertNotEqual(result.returncode,0)
