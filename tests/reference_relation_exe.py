"""执行原完整敌我函数及活动附加效果遍历，getter 只读取用例给定对象资料。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ECX,UC_X86_REG_ESP
from reference_skill_exe import OriginalSkills


class OriginalRelation(OriginalSkills):
    """不替换敌我条件或集合遍历；附加效果测试回调只修改原传入的一字节结果。"""
    def __init__(self):
        """原对象虚表提供真实 getter，原 4DB170 直接读取字符字段。"""
        super().__init__();self.target=0x20f0000;self.character=0x20a1000;self.target_character=0x20a5000
        self.appendages=0x20b5000;self.game_info=0x20b7000
        getters=[(0x2b8,0x4000,0),(0x434,0x4004,4),(0x2bc,0x4008,0),(0x1d0,0x400c,0),(0x3e8,0x4010,0)]
        for index,(slot,field,pop) in enumerate(getters):
            address=self.code+0x5000+index*0x40
            self.cpu.mem_write(address,b'\x8b\x81'+struct.pack('<I',field)+(b'\xc2'+struct.pack('<H',pop) if pop else b'\xc3'))
            self.write_i(self.actor_table+slot,address)
        flags=self.code+0x5200
        self.cpu.mem_write(flags,bytes.fromhex('8b8114400000 8b542404 21d0 39d0 0f94c0 0fb6c0 c20400'));self.write_i(self.actor_table+0x2c,flags)
        active=self.code+0x5240;modifier=self.code+0x5280
        self.cpu.mem_write(active,bytes.fromhex('0fb64108 c3'));self.cpu.mem_write(modifier,b'\xc2\x08\x00')
        self.write_i(self.slot_table+0x68,active);self.write_i(self.slot_table+0x4c,modifier)
        self.cpu.hook_add(UC_HOOK_CODE,self.modify,begin=modifier,end=modifier)

    def modify(self,cpu,address,size,data):
        """操作只属于夹具，实现原效果虚接口；原遍历是否调用及原传入结果均由 EXE 决定。"""
        receiver=cpu.reg_read(UC_X86_REG_ECX);index=(receiver-0x20b8000)//0x40
        stack=cpu.reg_read(UC_X86_REG_ESP);value_address=self.read_i(stack+4)
        if self.read_i(stack+8)!=self.target:raise ValueError('original relation target differs')
        before=bool(self.cpu.mem_read(value_address,1)[0]);operation=self.read_i(receiver+12)
        after=before if operation==0 else False if operation==1 else True if operation==2 else not before
        self.cpu.mem_write(value_address,bytes([after]));self.trace.append([index,before,after])

    def relation(self,case):
        """装入明确对象资料与容器后运行原全函数，返回真实 AL 和原实际虚回调轨迹。"""
        self.reset();context=case['context'];self.trace=[];self.cpu.mem_write(self.target,bytes(0x5000));self.write_i(self.target,self.actor_table)
        self.write_i(self.actor+0x4000,(self.target if context['attribute_source_is_target'] else self.actor) if context['attribute_source_present'] else 0)
        for address in (self.actor,self.target):
            self.write_i(address+0x4004,int(context['attribute_source_confused']));self.write_i(address+0x4010,self.appendages)
        self.write_i(self.target+0x4014,context['target_flags'])
        self.write_i(self.actor+0x4008,self.character if context['attacker_character_present'] else 0)
        self.write_i(self.target+0x4008,self.target_character if context['target_character_present'] else 0)
        self.write_i(self.character+0x2f18,int(context['mode6_relation_flag']))
        self.write_i(self.actor+0x400c,context['attacker_team']);self.write_i(self.target+0x400c,context['target_team'])
        self.write_i(0x108bdd8,self.game_info);self.protect(self.game_info+0x18,context['mode'])
        entries=[]
        for index,record in enumerate(case['appendages']):
            address=0x20b8000+index*0x40 if record is not None else 0;entries.append(address)
            if record is not None:self.cpu.mem_write(address,struct.pack('<4I',self.slot_table,0,int(record['active']),record['operation']))
        self.cpu.mem_write(0x20b6000,struct.pack('<'+'I'*len(entries),*entries))
        self.cpu.mem_write(self.appendages,struct.pack('<4I',0,0x20b6000,0x20b6000+len(entries)*4,0x20b6000+len(entries)*4))
        value=self.call(0x4fb700,[self.target if context['target_present'] else 0],receiver=self.actor)
        return dict(enemy=bool(value&255),trace=self.trace)
