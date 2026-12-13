"""六职业地面普攻的方向、续段位移及减速，对照本机同版本 EXE。"""
import json
import re
import unittest
from reference_physics_exe import OriginalPhysics
from reference_pvf import Archive
from test_hit_feedback import HitReplay
from test_job_actions import ROOT, play, tap
from test_character_entry import source,request,OriginalCharacterEntry
from unicorn.x86_const import UC_X86_REG_EIP,UC_X86_REG_ESI,UC_X86_REG_EBP,UC_X86_REG_ESP,UC_X86_REG_EBX
import struct


def parameters(original,job,index,learned=False):
    """执行构造器或普通形态状态八的实际参数写入指令。参数向量及技能查询提供独立输入。"""
    case=source()
    case['requests']=[]
    original.run_entry(case)
    cpu=original.cpu
    actor=original.actor
    # 预填无效值，防止共用测试夹具的鬼剑士初值掩盖职业字段漏写。
    cpu.mem_write(actor+0x2d80, b'\x7f'*16)
    frame=0x20b9e00
    args=frame+0x30
    original.write_i(args+4,args+16)
    original.write_i(args+8,args+20)
    original.write_i(args+16,index)
    original.write_i(frame+12,args)
    original.write_i(frame-0x14,8 if index else 0)
    original.write_i(actor+0x3608,0)
    original.write_i(actor+0x3350,0)
    cpu.mem_write(actor+0x333c,b'\x01')
    original.protect(actor+0x335c,-1)
    getter=original.code+0xa200
    cpu.mem_write(getter,b'\xb8'+struct.pack('<I',int(learned))+b'\xc2\x04\x00')
    cpu.ctl_remove_cache(getter,getter+16)
    original.write_i(original.actor_table+0x670,getter)
    cpu.reg_write(UC_X86_REG_ESI,actor)
    cpu.reg_write(UC_X86_REG_EBP,frame)
    cpu.reg_write(UC_X86_REG_EBX,args)
    cpu.reg_write(UC_X86_REG_ESP,frame-0x200)
    start,end=[(0x7842ed,0x784317),(0x6dcfe0,0x6dd00a),(0x707e2c,0x707e66),
               (0x7495a8,0x74d24b),(0x76c708,0x774d00),(0x707e2c,0x707e66)][job]
    cpu.emu_start(start,end,count=10000)
    values = [original.read_i(actor+v) for v in range(0x2d80,0x2d90,4)]
    if cpu.reg_read(UC_X86_REG_EIP) != end or 0x7f7f7f7f in values:
        raise AssertionError((job, index, values))
    return values



def initial_rates():
    """按 character.lst 读取初始攻击速度，不计入尚未接入的装备修正。"""
    pvf = Archive((ROOT/'dnf-client/Script.pvf').read_bytes())
    jobs = pvf.read('character/character.lst').decode('cp949', 'replace')
    rates = {}
    for job, path in re.findall(r'(\d+)\s+`([^`]+)`', jobs):
        data = pvf.read('character/'+path.lower()).decode('cp949', 'replace')
        rates[int(job)] = int(data.split('[initial value]')[1].split('[attack speed]')[1].split()[0])
    return rates


def native_axis(original, values, rate, index, sign, mode):
    """把职业写入的两组参数交给原角色和公共状态入口，按面向与输入取得物理轴。"""
    case = source()
    case['character'].update(attack_release_motion=values[:2], attack_forward_motion=values[2:])
    case['environment']['facing'] = 'Right' if sign > 0 else 'Left'
    direction = {-1:'Left', 0:'Stopped', 1:'Right'}[sign*mode]
    case['input_directions'] = case['environment']['input_directions'] = [direction, 'Stopped']
    case['rates']['2'] = rate
    case['requests'] = [request(8,[index-1])] if index else []
    case['requests'].append(request(8,[index]))
    return original.run_entry(case)[-1]['physics']['state']['axes'][0]


def start_x(sign):
    """朝左按前时格斗家第四击会越过 X=329 的场景边界，沿用双向命中回放的两侧起点。"""
    return 474 if sign > 0 else 690


def combo(job, sign, mode):
    """固定起点，首击后保持对应方向，按键续段，避开受击停顿和边界。"""
    r = HitReplay()
    r.place([start_x(sign),234,0], False, sign == 1)
    tap(r,'KeyX')
    if mode:
        r.key('ArrowRight' if sign*mode > 0 else 'ArrowLeft')
    for i in range(150):
        if i:
            r.tick(16)
            if i <= 60 and i%3 == 0:
                tap(r,'KeyX')
        r.checkpoint(f'{i:03d}')
    return play(job,r)


class NormalAttackMovement(unittest.TestCase):
    """对比每段首次速度与实际物理更新轨迹。"""

    def test_mage_learned_parameters(self):
        """单独执行技能 1 已学的原指令，确认只有第二击改变参数，初始角色回放不注入技能。"""
        original = OriginalCharacterEntry()
        self.assertEqual([parameters(original,3,i,True) for i in range(3)],
                         [[100,-300,200,-300], [400,-1000,500,-1000], [100,-300,200,-300]])

    def test_ground_combos(self):
        """六职业、左右面向、松开、按前、按后，逐帧对照首次完整连段。"""
        original = OriginalCharacterEntry()
        physics = OriginalPhysics()
        rates = initial_rates()
        report = []
        for job, count in enumerate([3,4,2,3,4,2]):
            values = [parameters(original,job,k) for k in range(count)]
            for sign in [1,-1]:
                for mode in [0,1,-1]:
                    with self.subTest(job=job,sign=sign,mode=mode):
                        states = combo(job,sign,mode)
                        stages = []
                        axis = None
                        frames = 0
                        for frame, actual in sorted(states.items()):
                            index = actual['attack_index']
                            if actual['state'] != 8:
                                break
                            if axis is not None:
                                axis = physics.advance(dict(axis=axis,elapsed_ms=16))['axis']
                            if index == len(stages):
                                pos = axis['position'] if axis else start_x(sign)
                                axis = native_axis(original,values[index],rates[job],index,sign,mode)
                                axis['position'] = pos
                                stages.append(dict(frame=frame, x=pos, velocity=axis['velocity']))
                            self.assertEqual(index,len(stages)-1)
                            for key in ('position','velocity'):
                                value = struct.unpack('<f',struct.pack('<f',actual[key][0]))[0]
                                self.assertEqual(value,axis[key],(frame,index,key,axis))
                            frames += 1
                        self.assertNotEqual(actual["state"],8)
                        self.assertEqual(len(stages),count)
                        report.append(dict(job=job,sign=sign,mode=mode,rate=rates[job],
                                           stages=stages,frames=frames,end_x=axis['position']))
        self.assertEqual(len(report),36)
        path = ROOT/'artifacts/jobs/normal-attack-movement.json'
        path.parent.mkdir(parents=True,exist_ok=True)
        path.write_text(json.dumps(report,indent=2),encoding='utf-8')
