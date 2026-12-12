"""运行原完整 4CA0D0 所需动作分支，保留原移动、重力设置、浮空公式和物理写入链。"""
from __future__ import annotations
import copy
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ECX,UC_X86_REG_ESP
from reference_movement_control_exe import OriginalMovementControl,DIRECTIONS
from reference_attack_info_exe import OriginalAttackInfo

PROTECTED={'state':0x1e20,'waiting':0x1f68,'jump_phase':0x203c,'jump_mode':0x20a8,
           'jump_attack_count':0x2044,'jump_attack_limit':0x204c,'air_turn_lock':0x20b8,
           'attack_index':0x20dc,'damage_phase':0x1fd4}
RAW={'current_attack_skill':0x22b4,'gravity_mode':0x1eec,'gravity_damage_total':0x1f10,
     'damage_state_elapsed_ms':0x1f1c,'damage_state_started_ms':0x1f20}
FLAGS={'gravity_damage_tracking':0x1f0c,'damage_state_tracking':0x1f19,'damage_state_marked':0x1f1a}


class OriginalActionEntry(OriginalMovementControl):
    """动画/攻击资源安装、声音、场景输出与时钟重置是明确接口，入口本体保持原指令。"""
    def __init__(self):
        """各虚接口连接具体资源输入，其余公共辅助函数沿用原地址。"""
        super().__init__();self.entry_callbacks={}
        self.entry_address=0x4ca0d0
        self.write_i(self.actor_table+0x4bc,0x4c8f20)
        slots=[(0xfc,'body',4),(0x10c,'compound',4),(0x100,'get_body',0),(0x110,'get_compound',0),
               (0x1a4,'attack',4),(0x11c,'stop_sound',4),(0x118,'sound',16),
               (0x508,'JumpAttack',0),(0x50c,'CharacterJumpStart',0),(0x510,'CharacterJumpEnd',0),(0x514,'SpecialJumpStart',0),
               (0x4e0,'frame_start',0),(0x4e4,'frame_fall',0),(0x4e8,'frame_landing',0),
               (0xcc,'facing',0),(0x2c,'object_flags',4),(0x214,'height_constraint',0),(0x210,'height_target',0),(0xa0,'height',0),(0x98,'position_x',0),(0x9c,'position_y',0),(0x4f8,'landing_index',4),(0x368,'attributes',4)]
        slots += [(slot,kind,0) for slot,kind in [(0x394,'Waiting_body'),(0x3b4,'Waiting_compound'),(0x390,'Sitting_body'),(0x3bc,'Sitting_compound'),
                    (0x3a4,'Jump_body'),(0x3cc,'Jump_compound'),(0x3a8,'JumpAttack_body'),(0x3d0,'JumpAttack_compound'),(0x48c,'JumpAttack_attack')]]
        slots += [(0x3ac,'NormalAttack_body',4),(0x3d4,'NormalAttack_compound',4),(0x488,'NormalAttack_attack',4)]
        for index,(slot,kind,pop) in enumerate(slots):
            at=self.code+0x8000+index*0x20;self.cpu.mem_write(at,b'\xc2'+struct.pack('<H',pop));self.write_i(self.actor_table+slot,at)
            self.entry_callbacks[at]=kind;self.cpu.hook_add(UC_HOOK_CODE,self.entry_external,begin=at,end=at)
        modifier=self.code+0x8500
        self.cpu.mem_write(modifier,bytes.fromhex('8b442404 d90485')+struct.pack('<I',0x20b7100)+bytes.fromhex('c20400'));self.write_i(self.actor_table+0x450,modifier)
        for address,kind,pop in [(0x4c9590,'jump_speed',0),(0x4cd380,'weight',0),(0x4c9260,'gravity',4),
            (0x4c9620,'seek_body',4),(0xae45e0,'seek_compound',4),(0xadaf80,'pause_body',4),(0xae3ce0,'pause_compound',4),
            (0xad9bc0,'reset_body',4),(0xad5c10,'start_body',0),(0xbc3c70,'timer_clear',0),(0xbc3bf0,'state_timer',8),
            (0xb48ba0,'recovery_begin',12),(0xb48b70,'damage_recovery',16)]:
            self.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop));self.entry_callbacks[address]=kind
            self.cpu.hook_add(UC_HOOK_CODE,self.entry_external,begin=address,end=address)
        self.event_table=0x20b6000;self.cpu.mem_write(self.code+0x8600,b'\xc2\x04\x00');self.write_i(self.event_table+0xe4,self.code+0x8600)
        self.entry_callbacks[self.code+0x8600]='state_event';self.cpu.hook_add(UC_HOOK_CODE,self.entry_external,begin=self.code+0x8600,end=self.code+0x8600)
        self.write_i(self.event_table+4,0xade170)
        self.effect=0x20ba000;self.effect_table=0x20ba100;self.effect_visual=0x20ba200
        for index,(slot,kind,pop) in enumerate([(0x1c,'effect_visual',0),(0x28,'effect_position',12),(0xc,'effect_reset',4),(0x5c,'effect_snapshot',4)]):
            at=self.code+0x8700+index*0x20;self.cpu.mem_write(at,b'\xc2'+struct.pack('<H',pop));self.write_i(self.effect_table+slot,at)
            self.entry_callbacks[at]=kind;self.cpu.hook_add(UC_HOOK_CODE,self.entry_external,begin=at,end=at)
        self.cpu.mem_write(0x520160,b'\xc2\x14\x00');self.entry_callbacks[0x520160]='landing_effect'
        self.cpu.hook_add(UC_HOOK_CODE,self.entry_external,begin=0x520160,end=0x520160)
        self.cpu.hook_add(UC_HOOK_CODE,self.state_applied,begin=0x4cbc26,end=0x4cbc26)

    def state_applied(self,cpu,address,size,data):
        """原入口实际到达状态写入点才算接受，不在 Python 重写前置门。"""
        self.accepted=True

    def external(self,cpu,address,size,data):
        """方向门与入口读取相同状态条件，重复调用的原短路不变。"""
        if self.callbacks[address]=='blocked':cpu.reg_write(UC_X86_REG_EAX,int(self.env['status_16']));return
        return super().external(cpu,address,size,data)

    def entry_external(self,cpu,address,size,data):
        """只提供资源和输出接口，原入口自行决定动作、参数、重置及调用顺序。"""
        kind=self.entry_callbacks[address];stack=cpu.reg_read(UC_X86_REG_ESP);receiver=cpu.reg_read(UC_X86_REG_ECX)
        argument=lambda at:self.read_i(stack+4+at*4)
        value=0
        if '_' in kind and kind.rsplit('_',1)[1] in ('body','compound','attack') and kind.split('_')[0] in self.env['motions']:
            motion,field=kind.rsplit('_',1);value=self.env['motions'][motion][field] or 0
        elif kind in ('body','compound'):
            value=argument(0);self.calls.append([kind,value or None]);self.write_i(self.actor+(0xd8 if kind=='body' else 0x11c),value)
        elif kind in ('get_body','get_compound'):value=self.read_i(self.actor+(0xd8 if kind=='get_body' else 0x11c))
        elif kind=='attack':self.installed_attack=argument(0) or None;self.attack_resets+=1;self.calls.append(['attack',self.installed_attack])
        elif kind=='stop_sound':self.calls.append(['stop_sound',argument(0)])
        elif kind in ('JumpAttack','CharacterJumpStart','CharacterJumpEnd','SpecialJumpStart'):self.calls.append(['sound',kind])
        elif kind=='sound':
            at=argument(0);data=bytearray()
            while self.cpu.mem_read(at,2)!=b'\0\0':data.extend(self.cpu.mem_read(at,2));at+=2
            text=data.decode('utf-16le')
            self.calls.append(['sound',{'JUMP_START':'JumpStart','JUMP_END':'JumpEnd'}[text]] if text in ('JUMP_START','JUMP_END') else ['attack_sound',text])
        elif kind.startswith('frame_'):value=self.env['jump_frames'][kind[6:]]
        elif kind=='facing':value=DIRECTIONS.index(self.env['facing'])
        elif kind=='object_flags':value=self.case['actor']['object_flags']&argument(0)==argument(0)
        elif kind in ('height_constraint','height_target','jump_speed','weight'):value=self.env[kind]
        elif kind=='height':value=int(self.case['physics']['axes'][2]['position'])
        elif kind in ('position_x','position_y'):value=int(self.case['physics']['axes'][0 if kind=='position_x' else 1]['position'])
        elif kind=='landing_index':
            if argument(0)!=1:raise ValueError('native landing effect selection argument')
            value=0
        elif kind=='effect_visual':value=self.effect_visual
        elif kind=='effect_position':self.effect_position=[argument(at) for at in range(3)]
        elif kind=='effect_reset':
            if argument(0)!=0:raise ValueError('native landing effect reset mode')
        elif kind=='effect_snapshot':self.cpu.mem_write(argument(0),bytes(16))
        elif kind=='landing_effect':
            if [argument(at) for at in (0,1,2,4)]!=[self.actor,2,0,0]:raise ValueError('native map landing object factory arguments')
            if self.effect_position!=[int(axis['position']) for axis in self.case['physics']['axes']]:raise ValueError('native landing object position')
            if self.cpu.mem_read(self.effect_visual+0x58,1)[0]!=(self.env['facing']=='Left'):raise ValueError('native landing object facing')
            self.calls.append(['landing_effect'])
        elif kind=='attributes':value=0x20b7000
        elif kind=='gravity':self.calls.append(['gravity',bool(argument(0))]);value=self.env['fixed_gravity' if argument(0) else 'gravity']
        elif kind in ('seek_body','seek_compound'):self.calls.append([kind,argument(0)])
        elif kind in ('pause_body','pause_compound'):self.calls.append([kind,bool(argument(0))])
        elif kind=='reset_body':
            if argument(0)!=1:raise ValueError('native body reset mode')
            self.pending_restart=True
        elif kind=='start_body':
            if not self.pending_restart:raise ValueError('native body start without reset')
            self.pending_restart=False;self.calls.append(['restart_body'])
        elif kind=='timer_clear':
            if receiver!=self.actor+0x1e28:raise ValueError('native entry resets unexpected timer')
        elif kind=='state_timer':
            if [argument(0),argument(1)]!=[0,0]:raise ValueError('native entry timer values')
            self.timer_resets+=1;self.calls.append(['state_timer'])
        elif kind=='recovery_begin':
            if [argument(at) for at in range(3)]!=[0,1,0]:raise ValueError('native damage recovery begin')
        elif kind=='damage_recovery':self.calls.append(['damage_recovery'])
        elif kind=='state_event':
            slot=self.events[receiver];self.calls.append(['state_event',slot,argument(0)])
            if self.env['event_state'] is not None:self.protect(self.actor+0x1e20,self.env['event_state'])
            if self.env.get('event_waiting') is not None:self.protect(self.actor+0x1f68,int(self.env['event_waiting']))
        else:raise ValueError('unexpected native entry interface: '+kind)
        cpu.reg_write(UC_X86_REG_EAX,int(value)&0xffffffff)

    def run_entry(self,case):
        """在同一原对象上运行多个请求，保留次数、阶段、重力、物理与动画资源选择。"""
        self.configure_movement(case);self.case=case;self.env=case['environment'];state=case['actor']
        self.attack_resets=0;self.timer_resets=0;self.installed_attack=None;self.pending_restart=False
        for key,offset in PROTECTED.items():self.protect(self.actor+offset,int(state[key]))
        for key,offset in RAW.items():self.write_i(self.actor+offset,state[key])
        for key,offset in FLAGS.items():self.cpu.mem_write(self.actor+offset,bytes([state[key]]))
        for axis in range(2):
            for item in range(2):self.protect(self.actor+0x201c+axis*16+item*8,state['jump_base_speeds'][axis][item])
        self.write_i(self.actor+0x4a4,2 if state['damage_recovery_effect_enabled'] else 0)
        self.write_i(self.actor+0xd8,self.env['body'] or 0);self.write_i(self.actor+0x11c,self.env['compound'] or 0)
        for motion in self.env['motions'].values():
            if motion['compound']:self.write_i(motion['compound'],self.event_table)
        if self.env['compound']:self.write_i(self.env['compound'],self.event_table)
        self.cpu.mem_write(0x20b7100,struct.pack('<2f',*self.env['modifiers']))
        OriginalAttackInfo.write_string(self,self.actor+0x20e4,state['attack_sound'])
        self.write_i(0x108bdd8,0x20b7200);self.protect(0x20b7218,0);self.protect(0x109223c,0);self.protect(0x1092244,0)
        self.events={}
        for slot in self.env['event_slots']:
            at=0x20b8000+slot*16;self.events[at]=slot;self.write_i(at,self.event_table);self.write_i(self.actor+0x1db0+slot*4,at)
        self.write_i(self.actor+0xd4,0x20ba300 if self.env['scene'] else 0)
        self.write_i(self.effect,self.effect_table);self.write_i(0x108c3f8,self.effect)
        self.configure_additional(case)
        trace=[]
        for request in case['requests']:
            self.calls=[];self.accepted=False
            self.write_vector(0x20b7400,request['arguments'],4,self.write_i)
            self.call(self.entry_address,[request['state'],0x20b7400,request['reset_state_timer'],request['reset_body_motion']],receiver=self.actor)
            actual=copy.deepcopy(state)
            for key,offset in PROTECTED.items():actual[key]=self.call(0x402180,[],receiver=self.actor+offset)
            actual['waiting']=bool(actual['waiting'])
            for key,offset in RAW.items():actual[key]=self.read_i(self.actor+offset)
            for key,offset in FLAGS.items():actual[key]=bool(self.cpu.mem_read(self.actor+offset,1)[0])
            for axis in range(2):
                for item in range(2):actual['jump_base_speeds'][axis][item]=self.call(0x402180,[],receiver=self.actor+0x201c+axis*16+item*8)
            movement=self.snapshot_movement(case)
            trace.append(dict(accepted=self.accepted,actor=actual,**movement,body=self.read_i(self.actor+0xd8) or None,compound=self.read_i(self.actor+0x11c) or None,
                              installed_attack=self.installed_attack,attack_resets=self.attack_resets,timer_resets=self.timer_resets))
            self.snapshot_additional(case,trace[-1])
        return trace

    def configure_additional(self,case):
        """公共入口没有附加对象字段；角色入口子类在相同实例上追加记录。"""

    def snapshot_additional(self,case,snapshot):
        """公共入口快照已经完整；角色层子类补充其实际字段。"""
