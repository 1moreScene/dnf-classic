"""在隔离 x86 CPU 执行原 CNRDCursor；替换时钟、模式、场景查询及最终图形设备。"""
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX,UC_X86_REG_ESP,UC_X86_REG_ESI,UC_X86_REG_EBX
from reference_game_windows_exe import OriginalGameWindows


class OriginalGameCursor(OriginalGameWindows):
    """保留原移动比较、常驻槽门、空闲阈值及基础帧分支。"""
    def __init__(self):
        """创建私有指针对象，图像和绘制边界只记录原调用参数。"""
        super().__init__()
        self.object=0x2020000;self.now=0;self.mode=1;self.frames=[];self.draws=[]
        self.hovered = 0
        self.call(0xA6BA60,self.object)
        self.write(self.object+0x3c,self.manager)
        self.write(self.manager+0xd0,24,24)
        for address,opcode in [(0xBC3B90,b'\xc3'),(0x402180,b'\xc3'),(0xB1E520,b'\xc3'),
                               (0xBAC6E0,b'\xc2\x04\x00'),(0xBCBBE0,b'\xc2\x24\x00')]:
            self.cpu.mem_write(address,opcode)
        self.cpu.hook_add(UC_HOOK_CODE,self.boundary)

    def boundary(self,cpu,address,size,user):
        """只替换已声明的外部依赖；其余指令完全由来源映像执行。"""
        if address==0xBC3B90:cpu.reg_write(UC_X86_REG_EAX,self.now)
        elif address==0x402180:cpu.reg_write(UC_X86_REG_EAX,self.mode)
        elif address==0xB1E520:cpu.reg_write(UC_X86_REG_EAX,self.hovered)
        elif address in (0xBAC6E0,0xBCBBE0):
            stack=cpu.reg_read(UC_X86_REG_ESP)
            count=1 if address==0xBAC6E0 else 9
            values=struct.unpack('<'+'I'*count,cpu.mem_read(stack+4,4*count))
            (self.frames if count==1 else self.draws).append(values)
            if count==1:cpu.reg_write(UC_X86_REG_EAX,0x2030000)

    def proc(self,now,position=(0,0),resident=False,left_pressed=False,right_pressed=False,mode=1,cursor_type=0):
        """向原对象提供当前输入与管理器字段，再读取原可见位。"""
        self.now=now;self.mode=mode
        self.write(0x12907c4,*position)
        self.write(self.manager+0xd0,0 if resident else 24,24)
        self.write(self.manager+0x19a0,cursor_type)
        self.cpu.mem_write(0x12907d8,bytes([left_pressed,0,right_pressed,0]))
        self.call(0xA6BAA0,self.object)
        return bool(self.cpu.mem_read(self.object+0x40,1)[0])

    def draw(self,left_state,position=(123,234),alpha=255,cursor_type=0):
        """执行完整基础绘图入口，记录真实帧、原点、缩放和颜色。"""
        self.frames.clear();self.draws.clear();self.mode=1
        self.write(0x12907cc,left_state)
        self.write(self.object+0x50,alpha)
        self.call(0xA6BB70,self.object,*position,cursor_type)
        return self.frames[0][0],self.draws[0]

    def town_pick(self, point, actors, local):
        """固定投影脚点 (200,300)，执行 51C6E0 的倒序、本机过滤、真实虚表和 4B1250 命中。"""
        area, items = 0x2040000, 0x2041000
        self.write(0x108C6F0, self.manager)
        self.write(0x10DC138, local)
        self.write(area + 0x30, items, items + 4 * len(actors))
        self.write(items, *actors)
        for actor in actors:
            self.write(actor, 0xD0A8C4)
            self.write(actor + 0xB4, 0x12)
            self.write(actor + 0xD4, area)
        self.cpu.mem_write(self.read(0xD0A8C4 + 0x94), b'\x31\xc0\xc2\x04\x00')
        self.cpu.mem_write(0x51BE10, b'\xb8' + struct.pack('<I', 200) + b'\xc2\x08\x00')
        self.cpu.mem_write(0x51BE50, b'\xb8' + struct.pack('<I', 300) + b'\xc2\x10\x00')
        self.hovered = self.call(0x51C6E0, area, *point, 1)
        return self.hovered

    def npc(self):
        """以 D22F94 原虚表执行 4A2D10，固定投影、空角色表、无任务，并提供职业 0 的教学行。"""
        actor=0x2050000
        npc=0x2060000
        area=0x2040000
        self.write(actor,0xd22f94)
        self.write(actor+0xb4,0x22)
        self.write(actor+0xd4,area)
        self.write(actor+0x15c,100)
        self.write(0x108c6bc,0x2070000)
        self.write(0x207002c,0x2071000)
        self.write(0x2071014,0)
        self.write(npc+0x10c,0x2072000,0x2072004)
        self.cpu.mem_write(0x51BE10,b'\xb8'+struct.pack('<I',200)+b'\xc2\x08\x00')
        self.cpu.mem_write(0x51BE50,b'\xb8'+struct.pack('<I',300)+b'\xc2\x10\x00')
        self.cpu.mem_write(0x560590,b'\xb8'+struct.pack('<I',npc)+b'\xc3')
        self.cpu.mem_write(0x4a4d40,b'\x31\xc0\xc2\x04\x00')
        self.cpu.mem_write(0x554eb0,b'\x8b\x44\x24\x04\x31\xc9\x89\x48\x04\x89\x48\x08\xc2\x08\x00')
        self.cpu.mem_write(0x557bf0,b'\xc3')
        self.cpu.mem_write(self.read(0xd22f94+0x94),b'\x31\xc0\xc2\x04\x00')
        self.hovered=actor
        return actor

    def mouse_transition(self,down):
        """直接执行原 WM_LBUTTONDOWN/UP 分支，核实状态一确为按下。"""
        self.cpu.reg_write(UC_X86_REG_ESI,0x201 if down else 0x202)
        self.cpu.reg_write(UC_X86_REG_EBX,1)
        self.cpu.emu_start(0xBCF795,0xBCF8CC,count=100)
        return self.read(0x12907cc),self.cpu.mem_read(0x12907d8,1)[0]
