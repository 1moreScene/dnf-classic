"""执行原 HUD 坐标和窗口人物预览入口，仅替换末端绘图设备边界。"""
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_EBP,UC_X86_REG_EDI,UC_X86_REG_ESI,UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows


class OriginalGameUiPresentation(OriginalGameWindows):
    """保留原职业偏移分支、整数中心运算及窗口裁剪调用。"""
    def __init__(self):
        """建立无系统接口的 CPU，绘图设备只记录调用参数。"""
        super().__init__()
        self.actor=0x2020000;self.graphics=0x2030000;self.clips=[];self.draws=[]
        self.write(0x116A524,self.graphics);self.write(self.graphics,0x2040000)
        self.write(self.actor+0x1f4,0x2050000)
        self.cpu.mem_write(0x401280,b'\xc3');self.cpu.mem_write(0x4012D0,b'\xc3')
        self.cpu.mem_write(0xAD89C0,b'\xc2\x14\x00')
        self.cpu.hook_add(UC_HOOK_CODE,self.capture,begin=0x401280,end=0x401280)
        self.cpu.hook_add(UC_HOOK_CODE,self.capture,begin=0xAD89C0,end=0xAD89C0)

    def capture(self,cpu,address,size,user):
        """原 4B13E0 仍负责形成矩形及坐标，不在绘图边界重算它们。"""
        stack=cpu.reg_read(UC_X86_REG_ESP)
        count=4 if address==0x401280 else 5
        values=struct.unpack('<'+'i'*count,cpu.mem_read(stack+4,4*count))
        (self.clips if address==0x401280 else self.draws).append(values)

    def preview(self,job,rect):
        """先执行原职业偏移分支，再运行完整预览入口并核对全局缩放恢复。"""
        self.cpu.reg_write(UC_X86_REG_EBP,self.stack);self.write(self.stack+8,job)
        self.cpu.reg_write(UC_X86_REG_ESI,0)
        self.cpu.reg_write(UC_X86_REG_EDI,self.actor)
        self.cpu.emu_start(0x4B420C,0x4B42A3,count=100)
        self.clips.clear();self.draws.clear();self.write(0xFD1768,0x40000000)
        self.call(0x4B13E0,self.actor,*rect,0)
        assert self.read(0xFD1768)==0x40000000
        return self.clips[0],self.draws[0]

    def level_position(self,width):
        """原字体度量边界提供宽度，之后的三十七像素中心和 y 坐标完全执行原指令。"""
        self.cpu.reg_write(UC_X86_REG_EAX,width)
        self.cpu.reg_write(UC_X86_REG_EBP,self.stack)
        self.cpu.reg_write(UC_X86_REG_ESP,self.stack-0x400)
        self.cpu.emu_start(0xA547DA,0xA54802,count=100)
        stack=self.cpu.reg_read(UC_X86_REG_ESP)
        return struct.unpack('<2i',self.cpu.mem_read(stack,8))
