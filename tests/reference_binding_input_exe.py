"""执行原完整 B46FB0，主/副设备使用原键盘 getter，虚拟来源只提供显式按键集合。"""
from __future__ import annotations
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ESP
from reference_skill_exe import OriginalSkills


class OriginalBindingInput(OriginalSkills):
    """不调用操作系统键盘 API，保留原扫描码映射、按住/单次按下及组门完整分支。"""
    def __init__(self):
        """原设备虚表仅接 getter；原查询、映射、修饰和抑制位均由原指令消费。"""
        super().__init__();self.primary=0x20f0000;self.secondary=0x20f2000;self.engine=0x20b8000;self.binding=0x20b9000
        self.write_i(0x116a514,self.engine)
        for slot,address in [(0x14,0xbce7b0),(0x18,0xbce810),(0x20,0xbcee80)]:self.write_i(self.slot_table+slot,address)
        self.cpu.mem_write(0x542eb0,b'\xc2\x04\x00');self.cpu.hook_add(UC_HOOK_CODE,self.virtual_key,begin=0x542eb0,end=0x542eb0)

    def virtual_key(self,cpu,address,size,data):
        """虚拟输入来自给定控制端集合，不在 Python 决定原分支是否应读取它。"""
        key=self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4)
        cpu.reg_write(UC_X86_REG_EAX,int(key in self.virtual_keys))

    def keyboard(self,address,state):
        """装入真实扫描码状态，使用原 BCE900 生成内部编号的映射，不复制 Rust 表。"""
        self.cpu.mem_write(address,bytes(0x1000));self.write_i(address,self.slot_table)
        self.call(0xbce900,[],receiver=address);self.cpu.mem_write(address+0xc,bytes([state['enabled']]))
        self.write_i(self.engine+0x20,int(state['window_active']))
        for field,key in [(0x10d,'current_scan_codes'),(0x20d,'previous_scan_codes')]:
            for code in state[key]:self.cpu.mem_write(address+field+code,b'\1')
        for code in state['extended_keys']:self.cpu.mem_write(address+0x710+code,b'\1')

    def run(self,case):
        """保持同一绑定记录跨帧运行，读取原返回 AL 和实际改变的抑制位。"""
        self.reset();binding=case['binding'];self.cpu.mem_write(self.binding,struct.pack('<iiiB',binding['kind'],binding['group'],binding['key'],binding['suppressed_until_release']))
        result=[]
        for frame in case['frames']:
            self.keyboard(self.primary,frame['primary'])
            if frame['secondary'] is not None:
                self.keyboard(self.secondary,frame['secondary'])
                # 两设备读取同一个实时窗口激活状态，测试输入也必须一致。
                if frame['secondary']['window_active']!=frame['primary']['window_active']:raise ValueError('devices cannot disagree on global window state')
            self.write_i(0x116a528,self.primary);self.write_i(0x116a52c,self.secondary if frame['secondary'] is not None else 0)
            for index,value in enumerate(frame['disabled_groups']):self.write_i(self.actor+0x54+index*4,value)
            self.cpu.mem_write(self.actor+0x80,bytes([frame['virtual_input']]))
            self.write_i(self.actor+0x7c,int(frame['virtual_source_present']));self.virtual_keys=frame['virtual_keys']
            self.cpu.mem_write(0x12907d8,bytes([frame['mouse_buttons'][0]]));self.cpu.mem_write(0x12907da,bytes([frame['mouse_buttons'][1]]))
            value=self.call(0xb46fb0,[self.binding],receiver=self.actor)
            result.append(dict(pressed=bool(value&255),suppressed=bool(self.cpu.mem_read(self.binding+12,1)[0])))
        return result

    def scan_codes(self):
        """完整执行原映射函数后读取原 109 项，不由键名反向合成表。"""
        self.cpu.mem_write(self.primary,bytes(0x1000));self.call(0xbce900,[],receiver=self.primary)
        return list(struct.unpack('<109I',self.cpu.mem_read(self.primary+0x310,109*4)))
