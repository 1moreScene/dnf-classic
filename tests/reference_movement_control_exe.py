"""执行原参数/方向/倍率完整辅助函数和原物理写入链，只提供属性与动画输出接口。"""
from __future__ import annotations
import copy
import struct
from pathlib import Path
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_ESI
from reference_physics_control_exe import OriginalPhysicsControl
from exe_disasm import load_pe

DIRECTIONS = ['Left','Right','Up','Down','Stopped']


class OriginalMovementControl(OriginalPhysicsControl):
    """保留方向门、短路、倍率/截断、物理同步与两套输入规则，不用测试预算其结果。"""
    def __init__(self):
        """连接所有真实移动与物理虚接口，恢复原保护浮点 getter。"""
        super().__init__(); self.callbacks = {}
        raw,_,_,offset = load_pe(Path('raw-exe/DNF.exe'))
        self.cpu.mem_write(0x438b60,raw[offset(0x438b60):offset(0x438ba0)])
        for slot, target in [(0x4b0,0x4c9040),(0x4c0,0x4c8c80),(0x4c4,0x7a7dd0),
                             (0x5b0,0x4c9100),(0x5b4,0x4c9170)]: self.write_i(self.actor_table + slot,target)
        for index,(slot,kind,pop) in enumerate([(0x5ac,'rate',4),(0x434,'blocked',4),(0x668,'input',4)]):
            at = self.code + 0x7900 + index * 0x40; self.cpu.mem_write(at,b'\xc2'+struct.pack('<H',pop)); self.write_i(self.actor_table+slot,at)
            self.callbacks[at] = kind; self.cpu.hook_add(UC_HOOK_CODE,self.external,begin=at,end=at)
        self.write_i(self.actor_table+0x794,0x4dafb0)
        self.cpu.mem_write(0xade170,b'\xc2\x04\x00'); self.callbacks[0xade170] = 'speed'
        self.cpu.hook_add(UC_HOOK_CODE,self.external,begin=0xade170,end=0xade170)

    def external(self,cpu,address,size,data):
        """环境只提供属性数值，实际原函数自行决定是否调用与应用。"""
        kind = self.callbacks[address]; stack = cpu.reg_read(UC_X86_REG_ESP); value = 0
        if kind=='rate':
            source = self.read_i(stack+4); self.calls.append(['rate',source]); value = self.rates.get(str(source),1000)
        elif kind=='speed': self.calls.append(['speed',self.read_i(stack+4)&0xffffffff])
        elif kind=='blocked': value = self.source['movement']['direction_request_blocked']
        elif kind=='input':
            axis=self.read_i(stack+4);self.calls.append(['input',axis]);value=DIRECTIONS.index(self.current_input[axis])
        else: raise ValueError('unexpected movement environment query')
        cpu.reg_write(UC_X86_REG_EAX,int(value)&0xffffffff)

    def configure_movement(self,case):
        """构建原角色与物理记录，供移动操作和完整动作入口共享。"""
        self.configure_control(dict(state=case['physics'],external_vector=case['external_vector']))
        self.source = case; self.rates = case['rates']; state = case['movement']; self.calls = []
        self.current_input=list(case['input_directions'])
        self.write_i(self.actor+0xc8,self.physics); self.write_i(self.actor+0x184,state['pause_kind'])
        self.write_i(self.actor+0xd8,0x20b4000); self.write_i(self.actor+0xe0,0x20b3000); self.write_i(0x20b3000,0x20b3000)
        for offset,key in [(0x1ecc,'movement_rate'),(0x1ed4,'animation_rate')]: self.protect(self.actor+offset,state[key])
        for axis,setting in enumerate(state['axes']):
            for offset,key in [(0x1e88,'straight_speed'),(0x1e98,'diagonal_speed'),(0x1ea8,'acceleration')]: self.protect(self.actor+offset+axis*8,setting['parameters'][key])
            self.cpu.mem_write(self.actor+0x1eb8+axis,bytes([setting['stop_at_zero_velocity']]))
            self.cpu.mem_write(self.actor+0x1eba+axis,bytes([setting['accept_direction_input']]))
            self.write_i(self.actor+0x1ebc+axis*4,DIRECTIONS.index(state['directions'][axis]))
            self.write_i(self.actor+0x1ec4+axis*4,state['rate_sources'][axis])
            self.protect(self.actor+0x1edc+axis*8,struct.unpack('<I',struct.pack('<f',state['rate_multipliers'][axis]))[0])
        self.write_i(self.actor+0x1f2c,state['preserved_axis']); self.write_i(self.actor+0x1f30,DIRECTIONS.index(state['preserved_direction']))

    def run_movement(self,case):
        """原完整辅助链在相同对象上按步运行，读取其实际保护字段和物理记录。"""
        self.configure_movement(case)
        trace = []
        for operation in case['operations']:
            self.calls = []; kind = operation['kind']
            if kind=='parameters':
                setting=operation['setting']; parameters=setting['parameters']
                self.call(0x4c9040,[operation['axis'],parameters['straight_speed'],parameters['diagonal_speed'],setting['accept_direction_input'],parameters['acceleration'],setting['stop_at_zero_velocity']],receiver=self.actor)
            elif kind=='directions': self.call(0x7a7dd0,[*[DIRECTIONS.index(value) for value in operation['directions']],operation['force']],receiver=self.actor)
            elif kind=='rates': self.call(0x4c8f20,[*operation['sources'],*operation['fixed_rates'],*[struct.unpack('<I',struct.pack('<f',value))[0] for value in operation['multipliers']]],receiver=self.actor)
            elif kind=='movement_rate': self.call(0x4c9100,[operation['value']],receiver=self.actor)
            elif kind=='animation_rate': self.call(0x4c9170,[operation['value']],receiver=self.actor)
            elif kind=='input':
                self.current_input=operation['directions']; self.call(0x4dafb0,[],receiver=self.actor)
            elif kind=='refresh':
                frame=0x200e000; self.cpu.reg_write(UC_X86_REG_EBP,frame); self.cpu.reg_write(UC_X86_REG_ESP,frame-0x400); self.cpu.reg_write(UC_X86_REG_ESI,self.actor)
                self.cpu.emu_start(0x4cc101,0x4cc19b,count=1000000)
            else: raise ValueError('unexpected movement operation')
            trace.append(self.snapshot_movement(case))
        return trace

    def snapshot_movement(self,case):
        """读取原移动保护字段和实际物理记录，不重算期待值。"""
        state=case['movement']
        actual=copy.deepcopy(state)
        for axis,setting in enumerate(actual['axes']):
            for offset,key in [(0x1e88,'straight_speed'),(0x1e98,'diagonal_speed'),(0x1ea8,'acceleration')]: setting['parameters'][key]=self.call(0x402180,[],receiver=self.actor+offset+axis*8)
            setting['stop_at_zero_velocity']=bool(self.cpu.mem_read(self.actor+0x1eb8+axis,1)[0]); setting['accept_direction_input']=bool(self.cpu.mem_read(self.actor+0x1eba+axis,1)[0])
            actual['directions'][axis]=DIRECTIONS[self.read_i(self.actor+0x1ebc+axis*4)]; actual['rate_sources'][axis]=self.read_i(self.actor+0x1ec4+axis*4)
            bits=self.call(0x402180,[],receiver=self.actor+0x1edc+axis*8)&0xffffffff; actual['rate_multipliers'][axis]=struct.unpack('<f',struct.pack('<I',bits))[0]
        for offset,key in [(0x1ecc,'movement_rate'),(0x1ed4,'animation_rate')]: actual[key]=self.call(0x402180,[],receiver=self.actor+offset)
        actual['preserved_axis']=self.read_i(self.actor+0x1f2c)
        return dict(movement=actual,physics=self.snapshot_control(case['physics']),calls=self.calls)
