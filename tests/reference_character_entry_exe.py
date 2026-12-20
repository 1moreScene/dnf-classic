"""完整执行原 4E88D0、4CA0D0、移动/物理链，资源输出仍沿用明确接口。"""
from __future__ import annotations
import copy
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ECX,UC_X86_REG_ESP
from reference_action_entry_exe import OriginalActionEntry


class OriginalCharacterEntry(OriginalActionEntry):
    """公共入口和角色入口在同一原实例执行，不能用接口代替内部状态与位移处理。"""
    def __init__(self):
        """新增角色 getter、技能刷新、十九槽事件和公共界面输出接口。"""
        super().__init__();self.entry_address=0x4e88d0
        self.cpu.mem_write(0x4a8e70,b'\xa1'+struct.pack('<I',0x20b7110)+b'\xc3')
        for index,(slot,kind,pop) in enumerate([(0x60c,'Dash_body',0),(0x600,'scene_waiting_body',0),(0x680,'refresh_skills',0),(0x678,'recalculate_skills',0),(0x60,'scene',0),(0x610,'DashAttack_body',0),(0x7a0,'DashAttack_attack',0),(0x684,'dash_attack_sound',0),(0x7a4,'dash_frame',0)]):
            at=self.code+0x8a00+index*0x20;self.cpu.mem_write(at,b'\xc3' if not pop else b'\xc2'+struct.pack('<H',pop));self.write_i(self.actor_table+slot,at)
            self.entry_callbacks[at]=kind;self.cpu.hook_add(UC_HOOK_CODE,self.entry_external,begin=at,end=at)
        for address,kind,pop in [(0xa761a0,'run_hint',12),(0xa76200,'run_hint_delay',4)]:
            self.cpu.mem_write(address,b'\xc3');self.entry_callbacks[address]=kind
            self.cpu.hook_add(UC_HOOK_CODE,self.entry_external,begin=address,end=address)
        self.cpu.mem_write(self.code+0x8900,b'\xc2\x18\x00');self.write_i(self.event_table+0x1d0,self.code+0x8900)
        self.entry_callbacks[self.code+0x8900]='character_event';self.cpu.hook_add(UC_HOOK_CODE,self.entry_external,begin=self.code+0x8900,end=self.code+0x8900)
        # 保护值销毁只释放储存索引；清理循环、容器指针置零和重算调用仍由原代码执行。
        self.cpu.mem_write(0xbd4970,b'\xc2\x04\x00');self.cpu.mem_write(0xbd4fc0,b'\xc3');self.cpu.mem_write(0xc5abe3,b'\xc3')
        # 帧时间属于独立 ANI 资源边界，入口内减速、符号和除法继续执行原机器码。
        self.cpu.mem_write(0xad6f00,b'\xc2\x04\x00');self.entry_callbacks[0xad6f00]='dash_frame_time'
        self.cpu.hook_add(UC_HOOK_CODE,self.entry_external,begin=0xad6f00,end=0xad6f00)

    def entry_external(self,cpu,address,size,data):
        """仅替换资源/输出边界，全部动作选择和内部生命周期分派仍执行原指令。"""
        kind=self.entry_callbacks[address];stack=cpu.reg_read(UC_X86_REG_ESP);argument=lambda index:self.read_i(stack+4+index*4)
        if kind=='scene':cpu.reg_write(UC_X86_REG_EAX,0x20ba300 if self.env['scene'] else 0)
        elif kind=='dash_attack_sound':self.calls.append(['dash_attack_sound'])
        elif kind=='dash_frame':cpu.reg_write(UC_X86_REG_EAX,3)
        elif kind=='dash_frame_time':
            if argument(0)!=3:raise ValueError('native dash frame argument')
            self.calls.append(['dash_frame_time']);cpu.reg_write(UC_X86_REG_EAX,self.env['dash_deceleration_time']&0xffffffff)
        elif kind=='scene_waiting_body':cpu.reg_write(UC_X86_REG_EAX,self.env['scene_waiting_body'] or 0)
        elif kind=='run_hint':
            if [argument(at) for at in range(3)]!=[33,0,1]:raise ValueError('native running hint arguments')
        elif kind=='run_hint_delay':
            if argument(0)!=500:raise ValueError('native running hint delay')
            self.calls.append(['running_ended'])
        elif kind=='refresh_skills':
            self.calls.append(['refresh_skills'])
            if self.env['refresh_state'] is not None:self.protect(self.actor+0x1e20,self.env['refresh_state'])
        elif kind=='character_event':
            if [argument(at) for at in range(6)]!=[8,0,0,0,0,0]:raise ValueError('native character slot event payload')
            slot=self.events[cpu.reg_read(UC_X86_REG_ECX)];self.calls.append(['character_event',slot])
            if self.env['character_event_state'] is not None:self.protect(self.actor+0x1e20,self.env['character_event_state'])
        elif kind=='recalculate_skills':self.calls.append(['recalculate_skills'])
        elif kind=='reset_body' and 0x4e88d0<self.read_i(stack)<0x4e9a5c:self.calls.append(['reset_body'])
        elif kind=='sound':
            at=argument(0);raw=bytearray()
            while self.cpu.mem_read(at,2)!=bytes(2):raw.extend(self.cpu.mem_read(at,2));at+=2
            name=raw.decode('utf-16le')
            if name.endswith('_LOOP'):
                if [argument(at) for at in (1,2,3)]!=[16,0,0]:raise ValueError('native running loop sound arguments')
                self.calls.append(['run_loop',name])
            else:return super().entry_external(cpu,address,size,data)
        else:return super().entry_external(cpu,address,size,data)

    def configure_additional(self,case):
        """新增原角色字段和场景数据，不在 Python 推导任何动作分支。"""
        state=case['character'];env=case['environment'];self.cpu.mem_write(self.actor+0x2d90,bytes([state['running_loop_enabled']]))
        for offset,key in ((0x2d80,'attack_release_motion'),(0x2d88,'attack_forward_motion')):self.cpu.mem_write(self.actor+offset,struct.pack('<2i',*state[key]))
        def adjustment(at,value):
            """原记录保留职业、技能和等级增量两个保护整数。"""
            self.write_i(at,value['job']);self.protect(at+4,value['skill']);self.protect(at+12,value['amount'])
        self.write_vector(self.actor+0x2a60,state['temporary_skill_levels'],20,adjustment)
        self.write_i(0x10dc134,self.actor if env['local'] else 0)
        # 本地身份与 4A8E70 控制门在原程序不同，这里固定后者来自显式物理上下文。
        self.write_i(0x20b7110,int(case['physics']['locally_controlled']))
        self.write_i(0x20ba414,0x20bb000);self.write_i(0x20bb094,0x20bb100);self.write_i(0x20bb040,0x20bb200)
        self.protect(0x20ba42c,env['scene_kind'])
        self.write_i(0x20bb178,env['surface']['dungeon_index']);self.write_i(0x20bb250,env['surface']['map_index']);self.write_i(0x1163498,('Normal','Mirror','MoreDarker').index(env['surface']['shadow_type']))

    def snapshot_additional(self,case,snapshot):
        """从原清理后的容器指针读取记录是否仍存活。"""
        state=copy.deepcopy(case['character']);start=self.read_i(self.actor+0x2a64);end=self.read_i(self.actor+0x2a68);values=[]
        for at in range(start,end,20):values.append(dict(job=self.read_i(at),skill=self.call(0x402180,[],receiver=at+4),amount=self.call(0x402180,[],receiver=at+12)))
        state['temporary_skill_levels']=values;snapshot['character']=state
