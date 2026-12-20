"""执行原状态零的完整等待/步行切换块，物理倍率及方向更新继续执行原辅助函数。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_EBP,UC_X86_REG_ESP,UC_X86_REG_ESI
from reference_action_entry_exe import OriginalActionEntry
from reference_movement_control_exe import DIRECTIONS


class OriginalGroundMotion(OriginalActionEntry):
    """停止在步行分派末尾，不把后续特殊地面效果或整个活动对象帧函数称为已经实现。"""
    def __init__(self):
        """只替换资源/声音输出和场景值，所有原分支、等待写入、倍率与物理仍执行。"""
        super().__init__()
        for index,(slot,kind) in enumerate([(0x38c,'Moving_body'),(0x3b8,'Moving_compound'),(0x60,'walking_scene')]):
            at=self.code+0x8900+index*0x20;self.cpu.mem_write(at,b'\xc3');self.write_i(self.actor_table+slot,at);self.entry_callbacks[at]=kind;self.cpu.hook_add(UC_HOOK_CODE,self.entry_external,begin=at,end=at)
        self.cpu.mem_write(0xae4d40,b'\xc3');self.entry_callbacks[0xae4d40]='reset_compound';self.cpu.hook_add(UC_HOOK_CODE,self.entry_external,begin=0xae4d40,end=0xae4d40)
        for at in [0x4cd007,0x4cc4c2]:self.cpu.hook_add(UC_HOOK_CODE,self.end_ground,begin=at,end=at)

    def end_ground(self,cpu,address,size,data):
        """这两个位置均在完整步行切换之后，未执行其它角色状态的逻辑。"""
        if self.running_ground:cpu.emu_stop()

    def entry_external(self,cpu,address,size,data):
        """只记录实际调用，等待与移动身份绝不由 Python 根据方向决定。"""
        kind=self.entry_callbacks[address];stack=cpu.reg_read(UC_X86_REG_ESP)
        if kind=='walking_scene':cpu.reg_write(UC_X86_REG_EAX,0x20bc000);return
        if kind=='reset_body':
            if self.read_i(stack+4)!=1:raise ValueError('native ground body reset flag')
            self.calls.append(['reset_body']);return
        if kind=='reset_compound':self.calls.append(['reset_compound']);return
        if kind=='sound':
            pointer=self.read_i(stack+4);raw=bytearray()
            while self.cpu.mem_read(pointer,2)!=bytes(2):raw.extend(self.cpu.mem_read(pointer,2));pointer+=2
            name=raw.decode('utf-16le')
            if name in ['G_WALK_FLOOR_LOOP','R_WALK_SNOW_LOOP','WALK_STONE_LOOP','WALK_SOIL_LOOP']:
                if [self.read_i(stack+8+at*4) for at in range(3)]!=[1,0,0]:raise ValueError('native walking loop flags')
                self.calls.append(['walk_loop',name]);return
        super().entry_external(cpu,address,size,data)

    def run_ground(self,case):
        """在同一对象上多次切换，不重建对象或提前把等待标志按输入重算。"""
        self.running_ground=False;self.run_entry(case);self.running_ground=True;surface=case['environment']['surface']
        self.write_i(0x1163498,('Normal','Mirror','MoreDarker').index(surface['shadow_type']));self.write_i(0x20bc114,0x20bc400);self.write_i(0x20bc494,0x20bc600);self.write_i(0x20bc440,0x20bc800)
        self.write_i(0x20bc678,surface['dungeon_index']);self.write_i(0x20bc850,surface['map_index']);output=[]
        for directions in case['ground_operations']:
            self.calls=[]
            for axis,direction in enumerate(directions):self.write_i(self.actor+0x1ebc+axis*4,DIRECTIONS.index(direction))
            frame=0x200e000;self.cpu.reg_write(UC_X86_REG_EBP,frame);self.cpu.reg_write(UC_X86_REG_ESP,frame-0x400);self.cpu.reg_write(UC_X86_REG_ESI,self.actor)
            self.write_i(frame-0x10,DIRECTIONS.index(directions[0]));self.write_i(frame-0x14,DIRECTIONS.index(directions[1]));self.cpu.emu_start(0x4cc235,0x4cd007,count=1000000)
            output.append(dict(waiting=bool(self.call(0x402180,[],receiver=self.actor+0x1f68)),**self.snapshot_movement(case),body=self.read_i(self.actor+0xd8) or None,compound=self.read_i(self.actor+0x11c) or None))
        self.running_ground=False;return output
