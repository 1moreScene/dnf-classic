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
        elif address == 0xBCBAF0:
            self.draws.append(struct.unpack('<3I',cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP)+4,12)))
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

    def skill_button(self, clicked):
        """模拟两个已启用的技能栏按钮，执行原点击分派和管理器写入，读取实际指针类型。"""
        from unicorn.x86_const import UC_X86_REG_EDI
        window, lock, unlock = 0x2040000, 0x2050000, 0x2060000
        self.write(window + 8, self.manager)
        self.write(window + 0xD4, lock, unlock)
        for index, button in enumerate((lock, unlock), 1):
            self.write(button + 0xC, index)
            self.cpu.mem_write(button + 0x11, b'\x01')
        self.write(0x107F0A0, clicked)
        self.cpu.reg_write(UC_X86_REG_EDI, clicked)
        self.cpu.reg_write(UC_X86_REG_ESI, window)
        self.cpu.emu_start(0x98C580, 0x98C5BE, count=80)
        return self.read(self.manager + 0x19A0)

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

    def mouse_transition(self,down,right=False):
        """分别执行 WM_LBUTTON 和 WM_RBUTTON 按下、释放分支，读取状态码和持续按键位。"""
        self.cpu.reg_write(UC_X86_REG_ESI,(0x204 if right else 0x201) + int(not down))
        self.cpu.reg_write(UC_X86_REG_EBX,1)
        self.cpu.emu_start(0xBCF795,0xBCF8CC,count=100)
        return self.read(0x12907cc+4*right),self.cpu.mem_read(0x12907d8+2*right,1)[0]

    def direct_input(self, left, right):
        """提供设备的两个按键高位，保留原前值比较、双键同时变化与保持路径。"""
        device = 0x2040000
        self.write(0x12907E8, device)
        self.cpu.mem_write(device + 0x18, bytes([left << 7, right << 7]))
        self.cpu.reg_write(UC_X86_REG_EBX, 1)
        self.cpu.emu_start(0xBCF6D3, 0xBCF8CC, count=100)
        return (self.read(0x12907CC), self.read(0x12907D0),
                tuple(self.cpu.mem_read(0x12907D8, 4)))

    def render_control(self, kind, now, held=0, visible=True, same=True, mode=1):
        """从 BC9810 通过真实虚表执行两层绘制。仅模拟图像查找、设备和窗口环境。"""
        self.now, self.mode = now, mode
        self.frames.clear()
        self.draws.clear()
        control, images, table = 0x2050000, 0x2051000, 0x2052000
        self.write(0x12907C4, 100, 200)
        self.write(self.object, 0xEACA60, control if same else 0)
        self.write(control + 0x44, self.object)
        self.cpu.mem_write(self.object + 0x40, bytes([visible]))
        self.write(self.manager + 0x19A0, kind)
        self.write(self.manager + 0x19B0, held)
        if held:
            self.write(held + 0x24, 31 | (21 << 16))
        self.write(0x108C65C, images)
        self.write(images, table)
        self.write(table + 0x10, 0x2053000)
        self.cpu.mem_write(0x2053000, b'\xc2\x04\x00')
        self.write(0x203001C, 31 | (21 << 16))
        self.cpu.mem_write(0xBCBAF0, b'\xc2\x0c\x00')
        self.cpu.reg_write(UC_X86_REG_ESI, control)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.emu_start(0xBC9810, 0xBC981F, count=2000)
        return [frame[0] for frame in self.frames], list(self.draws)

    def release_over_skills(self, kind):
        """启用技能窗与 HUD，执行右键分派至地图门前。替换角色查询及声音出口。"""
        from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EIP
        window, control, hud = 0x2050000, 0x2051000, 0x2052000
        self.write(self.manager + 0x70 + 5 * 4, window)
        self.cpu.mem_write(self.manager + 0xD8 + 5, b'\x01')
        self.write(window, 0xEACF34, control, self.manager)
        self.write(control + 0xC, 123)
        self.cpu.mem_write(control + 0x11, b'\x01')
        self.write(0x107F0A4, 123)
        self.write(self.manager + 0x44, hud)
        self.write(hud + 4, self.manager)
        self.write(self.manager + 0x19A0, kind)
        self.cpu.mem_write(0x449AA0, b'\xb8\x01\x00\x00\x00\xc3')
        self.cpu.mem_write(0x4498C0, b'\xc3')
        self.cpu.reg_write(UC_X86_REG_ECX, self.manager)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.emu_start(0x953D70, 0x953DFF, count=2000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x953DFF
        return self.read(self.manager + 0x19A0)
