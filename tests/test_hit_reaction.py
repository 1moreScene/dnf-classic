"""直接执行同版本原硬直函数和受击入口；不以 Rust 实现重算期待值。"""
from __future__ import annotations
import copy
import itertools
import json
import os
from pathlib import Path
import random
import struct
import subprocess
import unittest
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP, UC_X86_REG_ESI, UC_X86_REG_EBP, UC_X86_REG_EBX
from reference_action_entry_exe import OriginalActionEntry
from test_character_action_entry import source
from test_pvf import ROOT

PROBE=Path(os.environ.get('GAME_HIT_REACTION_PROBE',ROOT/'target/debug/examples/hit_reaction_probe.exe'))


def bits(value):
    """保留浮点参数的实际四字节位模式。"""
    return struct.unpack('<I',struct.pack('<f',value))[0]


class OriginalHitReaction(OriginalActionEntry):
    """主体资源和时钟是显式环境，原受击、移动、浮空与硬直计算整函数不替换。"""
    def __init__(self):
        """补齐两种受击主体和原硬直虚接口，不接触窗口或实际进程。"""
        super().__init__()
        self.write_i(self.actor_table+0x540,0x4c9960)
        self.damage_callbacks={}
        for i,(slot,pop) in enumerate([(0x398,4),(0x39c,0),(0x3c4,0),(0xc4,4),(0x3c0,4)]):
            address=self.code+0x9800+i*32
            self.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop));self.write_i(self.actor_table+slot,address)
            self.damage_callbacks[address]=slot
            self.cpu.hook_add(UC_HOOK_CODE,self.damage_external,begin=address,end=address)
        self.cpu.mem_write(self.code+0x9900,b'\x31\xc0\xc3');self.write_i(0xd015f8,self.code+0x9900)
        self.cpu.mem_write(0xc5ba03,b'\x31\xc0\xc3')
        self.cpu.mem_write(0x4e1ed0,b'\xa1'+struct.pack('<I',0x20b9f00)+b'\xc3')

    def damage_external(self,cpu,address,size,data):
        """只有资源 getter 被替换，原选择和全部计算保持实际指令。"""
        slot=self.damage_callbacks[address]
        if slot==0xc4:
            self.env['facing']=['Left','Right','Up','Down','Stopped'][self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4)]
            cpu.reg_write(UC_X86_REG_EAX,0)
            return
        value=0 if slot in (0x3c0,0x3c4) else 0x20a4800 if slot==0x39c else 0x20a4900+self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4)*256
        cpu.reg_write(UC_X86_REG_EAX,value)

    def configure_additional(self,case):
        """初始化原五阶段帧、运行时字段和非 PvP 配置，数字对应本次明确输入。"""
        extra=case.get('hit_entry',{})
        for offset,value in [(0x1f98,2),(0x1fa0,2),(0x1fa8,2),(0x1fb0,3),(0x1fb8,4),
                             (0x1fc0,0),(0x1fc8,0),(0x1fe4,0),(0x1fec,0),(0x1f74,0),(0x217c,1)]:self.protect(self.actor+offset,value)
        self.write_i(self.actor+0x1fdc,extra.get('old_kind',0));self.write_i(self.actor+0x1f70,0)
        self.write_i(0x10285e8,extra.get('seed',87654321))
        self.protect(0x20b7258,600);self.protect(0x20b7260,bits(1))
        self.protect(0x109220c,2000);self.protect(0x109221c,500);self.protect(0x109222c,0)

    def prepare(self):
        """复用既有完整对象布局，但不预先发出状态请求。"""
        case=source();case['requests']=[]
        case['actor'].update(gravity_damage_tracking=False,damage_state_tracking=False,damage_recovery_effect_enabled=False)
        self.run_entry(case)

    def knockback(self,context,rule):
        """完整执行 4C9960，比较两个写出参数和函数返回值。"""
        self.prepare()
        self.protect(0x20b7258,context['recovery']);self.protect(0x20b7260,bits(context['recovery_multiplier']))
        self.protect(self.actor+0x217c,int(context['push_enabled']))
        for address,key in [(0x109220c,'recovery_max'),(0x109221c,'delay_max_ms'),(0x109222c,'delay_min_ms')]:self.protect(address,rule[key])
        # RTTI、受击保护加成是外部上下文；对应消费者另有原机器码测试。
        self.cpu.mem_write(0xc5ba03,b'\xb8'+struct.pack('<I',self.actor)+b'\xc3')
        self.write_i(0x20b9f00,context['damage_motion_bonus'])
        duration=self.call(0x4c9960,[0x20b9f10,0x20b9f14,context['kind'],context['no_push'],bits(context['hit_scale']),context['attacker_recovery_reduction']],receiver=self.actor)
        self.cpu.mem_write(0xc5ba03,b'\x31\xc0\xc3')
        return dict(speed=self.read_i(0x20b9f10),acceleration=self.read_i(0x20b9f14),duration_ms=duration)

    def state_pause_boundary(self,state,flags):
        """执行原 942D75..942E06，只有对象暂停及职业入口作为外部回调，恢复决策不替换。"""
        self.prepare();calls=[];active=[1];base=self.code+0xa000
        for index,(slot,value) in enumerate([(0x130,1),(0x138,90),(0x134,32),(0x2c,int(flags&0x11==0x11))]):
            address=base+index*32
            self.cpu.mem_write(address,b'\xb8'+struct.pack('<I',value)+(b'\xc2\x04\x00' if slot==0x2c else b'\xc3'))
            self.write_i(self.actor_table+slot,address)
        def callback(cpu,address,size,data):
            """记录原代码传入的暂停参数和职业入口实际看到的暂停状态。"""
            if address==base+0x100:
                stack=cpu.reg_read(UC_X86_REG_ESP)
                values=[self.read_i(stack+4+index*4) for index in range(3)]
                calls.append(values);active[0]=values[0]
            else:calls.append(['entry',active[0]])
        handles=[]
        for address,slot,pop in [(base+0x100,0x128,12),(base+0x120,0x238,16)]:
            self.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop));self.write_i(self.actor_table+slot,address)
            handles.append(self.cpu.hook_add(UC_HOOK_CODE,callback,begin=address,end=address))
        frame=0x20b9e00
        self.cpu.reg_write(UC_X86_REG_ESI,self.actor);self.cpu.reg_write(UC_X86_REG_EBP,frame)
        self.cpu.reg_write(UC_X86_REG_EBX,0);self.cpu.reg_write(UC_X86_REG_ESP,frame-0x200)
        self.cpu.mem_write(frame+0xb,bytes([state]))
        # 修改 getter 的立即数后清除 Unicorn 翻译缓存，避免下一对象仍读取上一类型值。
        self.cpu.ctl_remove_cache(base,base+0x200)
        self.cpu.emu_start(0x942d75,0x942e06,count=10000)
        for handle in handles:self.cpu.hook_del(handle)
        return calls


def run(cases):
    """批量运行真实 Rust 探针，不从期待值回填生产输出。"""
    p=subprocess.run([str(PROBE)],input=json.dumps(cases).encode(),capture_output=True,timeout=60)
    if p.returncode:raise AssertionError(p.stderr.decode())
    return json.loads(p.stdout)


class HitReactionTests(unittest.TestCase):
    """将独立原机器码结果与实际公共消费者比较。"""
    def test_original_state_notification_pause_boundary(self):
        """覆盖主动动作、受击及不含 0x11 类型位的对象，比较原完整暂停解除和恢复分支。"""
        original=OriginalHitReaction()
        cases=[dict(kind='pause_boundary',archive=str(ROOT/'dnf-client/Script.pvf'),state=state,object_flags=flags)
               for flags,state in itertools.product((0x111,0x1),range(15))]
        for query,actual in zip(cases,run(cases)):
            calls=original.state_pause_boundary(query['state'],query['object_flags'])
            self.assertEqual(calls[:2],[[0,-1,0],['entry',actual['entry_paused']]],query)
            restored=len(calls)==3
            if restored:self.assertEqual(calls[-1],[1,90,32],query)
            self.assertEqual(actual['paused'],restored,query)
            self.assertEqual(actual['motion_paused'],restored,query)

    def test_damage_common_entry_cleanup(self):
        """受击入口保留原公共技能标记、倒地计时与角色层奔跑和临时等级清理。"""
        original=OriginalHitReaction();cases=[]
        for state,phase,tracking,marked in itertools.product((3,4),(0,2),(False,True),(False,True)):
            cases.append(dict(kind='entry',archive=str(ROOT/'dnf-client/Script.pvf'),position=[474,234,0],
                              old_state=11,old_phase=0,old_kind=0,seed=87654321,tracking=tracking,marked=marked,current_attack_skill=46,
                              temporary_skill_levels=[dict(job=0,skill=46,amount=1)],
                              request=dict(state=state,arguments=[0,phase,0,0,0] if state==4 else [0,100,0],reset_state_timer=True,reset_body_motion=True)))
        for query,actual in zip(cases,run(cases)):
            case=source();case['hit_entry']=query
            case['actor'].update(state=11,damage_phase=0,current_attack_skill=46,damage_state_tracking=query['tracking'],
                                 damage_state_marked=query['marked'],damage_state_elapsed_ms=123,damage_state_started_ms=456)
            case['requests']=[query['request']]
            expected=original.run_entry(case)[-1]['actor']
            for key,field in [('current_attack_skill','current_attack_skill'),('marked','damage_state_marked'),
                              ('tracking_elapsed_ms','damage_state_elapsed_ms'),('tracking_started_ms','damage_state_started_ms')]:
                self.assertEqual(actual[key],expected[field],query)
            self.assertIn(16,actual['stopped_sound_groups'],query)
            self.assertEqual(actual['temporary_skill_count'],0 if query['request']['state']==4 else 1,query)

    def test_original_complete_knockback(self):
        """覆盖原 333、硬直门限、无位移、强制击退、倍率和回绕边界。"""
        original=OriginalHitReaction();cases=[];rng=random.Random(0x4c9960)
        for kind,no_push,push,scale,recovery in itertools.product((-1,0,1,2,3),(False,True),(False,True),(0,.7,1,1.4),(0,600,2000,3000)):
            context=dict(kind=kind,no_push=no_push,push_enabled=push,hit_scale=scale,recovery=recovery,recovery_multiplier=1,
                         damage_motion_bonus=rng.choice([0,50,500]),attacker_recovery_reduction=rng.choice([0,30,100]))
            cases.append(dict(kind='knockback',context=context,rule=dict(recovery_max=2000,delay_max_ms=500,delay_min_ms=0)))
        for query,actual in zip(cases,run(cases)):
            self.assertEqual(actual,original.knockback(query['context'],query['rule']),query)

    def test_original_damage_entry_numeric_and_physics(self):
        """执行原完整 4CA0D0 受击入口；比较阶段、随机、三轴速度、加速度与剩余时间。"""
        original=OriginalHitReaction();cases=[]
        for phase,kind,old_phase,height in itertools.product((0,1,2),(0,1,2,3),(0,1,2),(0,50)):
            cases.append(dict(kind='entry',archive=str(ROOT/'dnf-client/Script.pvf'),position=[474,234,height],old_state=4,old_phase=old_phase,old_kind=0,seed=87654321,
                              request=dict(state=4,arguments=[0,phase,kind,40,300],reset_state_timer=True,reset_body_motion=True)))
        for old_kind,phase,old_phase,height,push,lift in itertools.product((2,3),(0,1,2),(0,2),(0,50),(-40,40),(-300,0,1)):
            cases.append(dict(kind='entry',archive=str(ROOT/'dnf-client/Script.pvf'),position=[474,234,height],old_state=4,old_phase=old_phase,old_kind=old_kind,seed=87654321,
                              request=dict(state=4,arguments=[0,phase,old_kind,push,lift],reset_state_timer=True,reset_body_motion=True)))
        actuals=run(cases)
        for query,actual in zip(cases,actuals):
            case=source();case['hit_entry']=query
            case['actor'].update(state=query['old_state'],damage_phase=query['old_phase'],gravity_damage_tracking=False,damage_state_tracking=False,damage_recovery_effect_enabled=False)
            case['environment'].update(weight=68000,gravity=-1425,fixed_gravity=-1500,event_slots=[])
            for axis,value in zip(case['physics']['axes'],query['position']):axis['position']=value
            case['requests']=[query['request']]
            expected=original.run_entry(case)[-1]
            self.assertEqual(actual['facing'],original.env['facing'],query)
            self.assertEqual(actual['phase'],expected['actor']['damage_phase'],query)
            self.assertEqual(actual['seed'],struct.unpack('<I',original.cpu.mem_read(0x10285e8,4))[0],query)
            self.assertEqual(actual['speed'],original.call(0x402180,[],receiver=original.actor+0x1fc0),query)
            for key,offset in [('saved_lift',0x1fe4),('saved_push',0x1fec)]:self.assertEqual(actual[key],original.call(0x402180,[],receiver=original.actor+offset),query)
            axes=expected['physics']['state']['axes']
            self.assertEqual([bits(v)for v in actual['velocity']],[bits(a['velocity'])for a in axes],query)
            self.assertEqual(actual['acceleration'],[a['acceleration']for a in axes],query)
            self.assertEqual(actual['remaining'],[a['acceleration_remaining_ms']for a in axes],query)


if __name__=='__main__':unittest.main()
