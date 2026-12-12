"""执行原完整 9373F0 及其公共数值辅助链，外部对象 getter 与模式规则作为显式上下文。"""
from __future__ import annotations
import copy
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ECX,UC_X86_REG_ESP
from reference_skill_exe import OriginalSkills
from test_pvf import ROOT
from exe_disasm import load_pe


class OriginalDamage(OriginalSkills):
    """保留原紧凑资料构造、计算、保护值、随机及 CRT；不启动窗口、网络或系统堆。"""
    def __init__(self):
        """仅替换外部对象与规则接口，所有数据运算与分支均是同版本原指令。"""
        super().__init__();raw,_,_,offset=load_pe(ROOT/'raw-exe/DNF.exe')
        self.cpu.mem_write(0x438b60,raw[offset(0x438b60):offset(0x438b60)+16])
        self.target=0x20f0000;self.packet=0x20b0000;self.game_info=0x20b8800
        self.cpu.mem_write(0x44abc0,b'\xdd\x05'+struct.pack('<I',0x20b9000)+b'\xc3')
        self.cpu.hook_add(UC_HOOK_CODE,self.scaling,begin=0x44abc0,end=0x44abc0)
        self.cpu.mem_write(0xc5ba03,b'\xc3')
        self.cpu.hook_add(UC_HOOK_CODE,self.cast_target,begin=0xc5ba03,end=0xc5ba03)
        for index,(slot,callback,pop) in enumerate([(0x2c,self.target_flags,4),(0x33c,self.defense_applied,4)]):
            address=self.code+0x3000+index*0x40
            self.cpu.mem_write(address,b'\xc2'+struct.pack('<H',pop));self.write_i(self.actor_table+slot,address)
            self.cpu.hook_add(UC_HOOK_CODE,callback,begin=address,end=address)
        for index,(slot,field) in enumerate([(0x23c,0x4010),(0xa0,0x4014),(0x240,0x4018),(0x244,0x401c)]):
            address=self.code+0x3100+index*0x40
            self.cpu.mem_write(address,b'\x8b\x81'+struct.pack('<I',field)+b'\xc3');self.write_i(self.actor_table+slot,address)
        self.cpu.hook_add(UC_HOOK_CODE,self.random_call,begin=0x92b8a0,end=0x92b8a0)

    def random_call(self,cpu,address,size,data):
        """只统计原随机函数的实际调用，不改变状态或结果。"""
        self.draws+=1

    def scaling(self,cpu,address,size,data):
        """根据原实际传入的对象和类别返回上下文规则，记录真实调用顺序。"""
        stack=cpu.reg_read(UC_X86_REG_ESP);source=self.read_i(stack+4)==self.actor;category=self.read_i(stack+8)
        side='source' if source else 'target';self.calls.append([side,category])
        bits=self.environment[side+'_scaling_bits'][category]
        self.cpu.mem_write(0x20b9000,struct.pack('<Q',bits))

    def target_flags(self,cpu,address,size,data):
        """目标虚接口查询实时类型，不以封送时的类型位代替后段实际查询。"""
        requested=self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4)
        cpu.reg_write(UC_X86_REG_EAX,int(self.environment['target']['object_flags']&requested==requested))

    def cast_target(self,cpu,address,size,data):
        """在给定类型上下文中提供 RTTI 查询结果，原状态、Z、HP 及分段计算继续执行。"""
        descriptor=self.read_i(cpu.reg_read(UC_X86_REG_ESP)+16)
        if descriptor==0xfc6874:present=self.environment['target']['active'] is not None
        elif descriptor==0xfc6894:present=self.environment['target']['character'] is not None
        else:raise ValueError(f'unexpected native RTTI descriptor {descriptor:#x}')
        cpu.reg_write(UC_X86_REG_EAX,self.target if present else 0)

    def update_target(self):
        """将实时状态值交给原 getter，不在 Python 计算 PvP 减伤或 HP 百分比。"""
        state=self.environment['target'];active=state['active'];character=state['character']
        for field,value in [(0x4010,active['state'] if active else 0),(0x4014,active['height'] if active else 0),
                            (0x4018,character['hp'] if character else 0),(0x401c,character['maximum_hp'] if character else 1)]:self.write_i(self.target+field,value)

    def defense_applied(self,cpu,address,size,data):
        """原 +33C 回调处更新给定模式/HP，验证后续读取发生在正确阶段。"""
        self.calls.append(['defense',0]);environment=self.environment
        if environment['mode_after_callback'] is not None:
            environment['live_mode']=environment['mode_after_callback'];self.protect(self.game_info+0x18,environment['live_mode'])
        if environment['target_after_callback'] is not None:
            environment['target']=copy.deepcopy(environment['target_after_callback']);self.update_target()

    def f32(self,address,value):
        """输入按原单精度字段写入，调用者给出原值而非重新计算公式。"""
        self.cpu.mem_write(address,struct.pack('<f',value))

    def calculate(self,case):
        """执行原资料构造后封送明确输入，调用整条数值函数并读取实际输出。"""
        self.reset();self.calls=[];self.draws=0;self.environment=copy.deepcopy(case['environment'])
        self.cpu.mem_write(self.target,bytes(0x5000));self.write_i(self.target,self.actor_table);self.update_target()
        self.cpu.mem_write(self.packet,bytes(0x1d3));self.call(0x459a50,[],receiver=self.packet)
        source=case['input'];attack=source['attack'];attacker=source['attacker'];defender=source['defender'];event=source['event'];rules=source['rules']
        floats={0:attack['damage'],6:attack['damage_bonus'],0xf:attack['absolute_damage'],0x13:attack['critical_hit'],0x17:attack['additional_back_critical_hit'],
                0x1b:attack['damage_rate_percent'],0x1f:attack['human_damage_rate'],0x23:attack['fort_damage_rate'],0x27:attack['monster_damage_rate'],
                0x2b:event['independent']['multiplier'],0x2f:attacker['weapon_attack'][0],0x33:attacker['weapon_attack'][1],
                0x37:attacker['attack_bonus_percent'][0],0x3b:attacker['attack_bonus_percent'][1],0x3f:attacker['strength'],0x43:attacker['intelligence'],
                0x47:attacker['appendage_damage_addition'],0x4b:attacker['critical_hit'][0],0x4f:attacker['critical_hit'][1],
                0x53:attacker['back_critical_hit'][0],0x57:attacker['back_critical_hit'][1],0x5b:attacker['passive_critical_hit'],
                0x5f:event['defense_application_multiplier'],0x6b:attacker['damage_multiplier'],0x6f:attacker['critical_damage_multiplier'],0x73:attacker['attribute_damage_multiplier'],
                0x87:defender['elemental_resistance_multiplier'],0x93:defender['flat_reduction'][0],0x9f:defender['flat_reduction'][1],
                0xa3:defender['vitality'],0xa7:defender['spirit'],0xab:event['armor_ignore_attack_multiplier'],0xbf:defender['critical_resistance'],
                0x17e:attacker['final_damage_multiplier'],0x1c7:event['stage_damage_multiplier'] if event['stage_damage_multiplier'] is not None else 1,
                0x1cb:attacker['final_damage_addition'],0x1cf:attacker['final_damage_bonus_percent']}
        for field,value in floats.items():self.f32(self.packet+field,value)
        integers={0x63:attacker['armor_ignore_attack'][0],0x67:attacker['armor_ignore_attack'][1],0x8b:defender['defense'][0],0x8f:defender['defense_bonus_percent'][0],
                  0x97:defender['defense'][1],0x9b:defender['defense_bonus_percent'][1],0xaf:defender['armor_ignore_defense'][0],0xb3:defender['armor_ignore_defense'][1],
                  0xb7:defender['additional_armor_ignore_defense'][0],0xbb:defender['additional_armor_ignore_defense'][1],0x191:attacker['object_flags'],0x195:attacker['attribute_source_flags'],
                  0x199:defender['object_flags'],0x19d:defender['attribute_source_flags'],0x1a7:event['recorded_additional_damage'],0x1ac:event['damage_percent'],0x1b0:event['seed'],
                  0x1b8:event['hp_damage_addition'] or 0,0x1c2:event['attacker_passive_template']}
        for field,value in integers.items():self.write_i(self.packet+field,value)
        for field,value in [(4,attack['weapon_damage_apply']),(5,attack['attack_type']),(0xe,attack['ignore_defense']),(0x18a,event['mode']),
                            (0x18b,defender['level']),(0x18c,attacker['level']),(0x18d,event['independent']['parent_present']),
                            (0x18e,event['independent']['independent_source']),(0x18f,event['independent']['source_level']),(0x190,event['independent']['parent_level']),
                            (0x1a6,event['additional_hit_bonus']),(0x1b4,event['elemental_affinity']),(0x1b5,event['back_attack']),(0x1b6,event['counter_attack']),
                            (0x1b7,event['hp_damage_addition'] is not None),(0x1bc,event['double_defense_level_term']),
                            (0x1c1,event['defender_has_appendage_6']),(0x1c6,event['stage_damage_multiplier'] is not None)]:
            self.cpu.mem_write(self.packet+field,bytes([value&255]))
        self.cpu.mem_write(self.packet+0xa,bytes([index in attack['elemental_properties'] for index in range(4)]))
        self.cpu.mem_write(self.packet+0xc3,bytes(event['target_rate_categories']))
        for index,resistance in enumerate(defender['elemental_resistance']):self.write_i(self.packet+0x77+index*4,resistance)
        for start,key in [(0xc6,'normal_appendage_multipliers'),(0x122,'critical_appendage_multipliers')]:
            for index,value in enumerate(defender[key]):self.f32(self.packet+start+index*4,value)
        self.cpu.mem_write(self.packet+0x182,struct.pack('<Q',case['additional_power_bits']))
        float_rules={0x114f074:'physical_strength_divisor',0x114f024:'magical_intelligence_divisor',
                     0x114efec:'strength_addition_divisor',0x114f01c:'intelligence_addition_divisor',0x114f014:'vitality_subtraction_divisor',0x114f054:'spirit_subtraction_divisor',
                     0x114f02c:'physical_defense_level_coefficient',0x114f06c:'magical_defense_level_coefficient',0x114f034:'base_critical_multiplier',0x114f094:'elemental_base',
                     0x114f04c:'physical_variance_base',0x114f00c:'physical_variance_per_level',0x114f05c:'magical_variance_base',0x114f084:'magical_variance_per_level',0x108c988:'pvp_aerial_reduction'}
        for address,key in float_rules.items():self.protect(address,struct.unpack('<I',struct.pack('<f',rules[key]))[0])
        self.protect(0x1092a04,int(rules['disable_variance']))
        for index,(threshold,reduction) in enumerate(zip(rules['pvp_hp_thresholds'],rules['pvp_hp_reductions'])):
            self.protect(0x1092760+index*16,struct.unpack('<I',struct.pack('<f',threshold))[0]);self.protect(0x1092768+index*16,struct.unpack('<I',struct.pack('<f',reduction))[0])
        self.write_i(0x108bdd8,self.game_info);self.protect(self.game_info+0x18,self.environment['live_mode'])
        self.write_i(self.game_info+0x38,0x20b8a00);self.write_i(0x20b8a64,0)
        self.write_i(self.game_info+0x3c,0x20b8a80);self.write_i(0x20b8af0,0)
        for pointer,target,key in [(0x1163da8,0x20b8b00,'mode6_level'),(0x1163a8c,0x20b8c00,'mode7_level')]:
            self.write_i(pointer,target);self.cpu.mem_write(target+2,struct.pack('<h',event[key]))
        power=rules['independent_power'];self.write_i(0x114f000,0x20b3000 if power else 0);self.write_i(0x114f004,0x20b3000+len(power)*8 if power else 0)
        for index,value in enumerate(power):self.protect(0x20b3000+index*8,value)
        damage=self.call(0x9373f0,[self.packet,self.target,self.actor])
        if self.draws!=2:raise ValueError(f'unexpected native random consumption: {self.draws}')
        return dict(result=dict(damage=damage,critical=bool(self.cpu.mem_read(self.packet+0x1a5,1)[0]),recorded_additional_damage=self.read_i(self.packet+0x1a7)),calls=self.calls)
