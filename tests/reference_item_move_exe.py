"""执行原 974920、974C30、483750，鼠标和最终图像提交为隔离边界。"""
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP
from reference_dungeon_exe import DungeonMachine


class OriginalItemMove(DungeonMachine):
    """保留原格子循环、分支和图标叠加顺序。"""

    def item_keys(self, keys):
        """执行 A42F90 的物品键帽循环，仅替代设置读取、IMG 查帧和画布提交。"""
        for index, key in enumerate(keys):
            slot = self.table + index * 0x40
            self.write_i(self.owner + 0xC + 4 * index, slot)
            self.write_i(slot + 0x14, 84 + index * 30)
            self.write_i(slot + 0x18, 441)
            self.write_i(self.vector + 4 * (32 + index), key)
        self.cpu.mem_write(0xB47940, bytes.fromhex('8b442404 8b0485') +
                           struct.pack('<I', self.vector) + bytes.fromhex('c20400'))
        self.cpu.mem_write(0xBAC6E0, bytes.fromhex('8b442404 c20400'))
        self.cpu.mem_write(0xBCBAF0, bytes.fromhex('c20c00'))
        drawn = []

        def capture(cpu, address, size, data):
            """截取提交到画布的两个坐标和原始键盘帧号。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            drawn.append(struct.unpack('<iii', cpu.mem_read(sp + 4, 12)))

        hook = self.cpu.hook_add(UC_HOOK_CODE, capture, begin=0xBCBAF0, end=0xBCBAF0)
        try:
            self.cpu.reg_write(UC_X86_REG_ECX, self.owner)
            self.run(0xA42F90, 0xA42FF2)
            return drawn
        finally:
            self.cpu.hook_del(hook)

    def use_slot(self, slot, kind, part=9, busy=False):
        """执行原 48A720 和类型判断，只截取最终两个请求的实参。"""
        self.write_i(self.owner + 0x20, self.vector)
        self.write_i(self.owner + 0x44, int(busy))
        self.write_i(self.vector + slot * 4, self.obj if kind else 0)
        self.write_i(self.obj, 0xD29DFC)
        self.write_i(self.obj + 4, kind)
        self.write_i(self.obj + 0x124, part)
        calls = []

        def capture(cpu, address, size, data):
            """读取 488A20 的背包格、部位和数量，或 48A400 的来源格。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            count = 3 if address == 0x488A20 else 1
            calls.append((address, *struct.unpack('<' + 'I' * count, cpu.mem_read(sp + 4, count * 4))))

        hooks = []
        for address, pop in ((0x488A20,12),(0x48A400,4)):
            self.cpu.mem_write(address, b'\xc2'+struct.pack('<H',pop))
            hooks.append(self.cpu.hook_add(UC_HOOK_CODE, capture, begin=address, end=address))
        try:
            self.cpu.reg_write(UC_X86_REG_ECX,self.owner)
            self.integer(0x48A720,slot)
            return calls
        finally:
            for hook in hooks:
                self.cpu.hook_del(hook)

    def wear_time(self, part, duration, learned, percent):
        """执行 483F30、77D3C0 和真实装备虚表，替代时钟、属性存储与技能查询。"""
        self.write_i(self.obj,0xD29DFC)
        self.write_i(self.obj+4,2)
        self.write_i(self.obj+0x124,part)
        self.write_i(self.obj+0x5c,duration)
        self.write_i(0x10dc134,self.owner)
        self.write_i(self.owner,self.owner_table)
        self.write_i(self.owner_table+0x6b4,self.read_i(0xdf1844+0x6b4))
        self.cpu.mem_write(0x402180,bytes.fromhex('8b01 c3'))
        for offset, value, pop in ((0x670,learned,4),(0x6a0,self.table,4)):
            self.write_i(self.owner_table+offset,self.code+offset)
            self.cpu.mem_write(self.code+offset,b'\xb8'+struct.pack('<IBH',value,0xc2,pop))
        self.cpu.mem_write(0x562690,b'\xb8'+struct.pack('<I',percent)+bytes.fromhex('c22000'))

        def call(address):
            """按原 thiscall 从同一实例读写。"""
            self.cpu.reg_write(UC_X86_REG_ECX,self.obj)
            return self.integer(address)

        self.fixed_clock(500)
        call(0x483f30)
        total = call(0x4f7b40)
        blocked = []
        for delta in (-1,0,1):
            self.fixed_clock(500+total+delta)
            blocked.append(call(0x48bec0)&255)
        return total, blocked

    def pointer(self, x, y):
        """两类窗口共用原鼠标读取入口，坐标存入可重复更新的数据区。"""
        self.write_i(self.vector, x)
        self.write_i(self.vector + 4, y)
        for index, address in enumerate((0xBCF120, 0xBCF130)):
            self.cpu.mem_write(address, b'\xa1' + struct.pack('<I', self.vector + index * 4) + b'\xc3')

    def hit(self, x, y, strict=True, equipment=False):
        """提供窗口坐标和指针，执行完整原命中函数。"""
        self.write_i(self.owner + 4, self.table)
        self.write_i(self.table + 0x14, 334)
        self.write_i(self.table + 0x18, 40)
        self.pointer(x, y)
        self.cpu.reg_write(UC_X86_REG_ECX, self.owner)
        return self.integer(0x974C30) if equipment else self.integer(0x974920, int(strict))

    def personal_hit(self, page, origin, x, y):
        """执行 A05B60 的两页部位判定，只提供窗口、选中页和鼠标坐标。"""
        self.write_i(self.owner + 8, self.table)
        self.write_i(self.table + 0x14, origin[0])
        self.write_i(self.table + 0x18, origin[1])
        self.write_i(self.owner + 0x104, self.obj)
        self.write_i(self.obj + 0x70, page)
        self.pointer(x, y)
        self.cpu.reg_write(UC_X86_REG_ECX, self.owner)
        return self.integer(0xA05B60)

    def decoration(self, attach, sealed, price, mark=True):
        """只拦截图像、混合状态提交，原所有分支保持完整。"""
        self.write_i(self.owner + 0x2c, attach)
        self.write_i(self.owner + 0x30, int(sealed))
        self.write_i(self.owner + 0x48, price)
        self.write_i(self.owner + 0x9c, 999 if mark else 0)
        for address, sprite in [(0x108E3D8, 119), (0x108E3DC, 118), (0x108E3E0, 200),
                                (0x108E3E4, 201), (0x108E3E8, 202)]:
            self.write_i(address, sprite)
        for address, code in [(0xBCBAF0, b'\xc2\x0c\x00'), (0xBA9E40, b'\xc3'), (0xBA9EB0, b'\xc3')]:
            self.cpu.mem_write(address, code)
        output = []

        def submit(cpu, address, size, data):
            """记录实际提交的坐标和图像指针。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            output.append(tuple(self.read_i(sp + n) for n in (4, 8, 12)))

        hook = self.cpu.hook_add(UC_HOOK_CODE, submit, begin=0xBCBAF0, end=0xBCBAF0)
        try:
            self.cpu.reg_write(UC_X86_REG_ECX, self.owner)
            self.integer(0x483750, 10, 20)
            return output
        finally:
            self.cpu.hook_del(hook)

    def occupied_equipment_drop(self):
        """原普通穿戴释放遇到占用且拒绝的落点，记录其重试是否改变查询槽号。"""
        manager, control, character, item, table, kind = [self.vector + n for n in (0x1000,0x4000,0x5000,0x6000,0x7000,0x8000)]
        self.write_i(self.owner+4,control)
        self.write_i(self.owner+8,manager)
        self.write_i(self.owner+0xf0,0)
        self.write_i(control+0xc,77)
        self.cpu.mem_write(control+0x11,b'\x01')
        self.write_i(0x107F0A0,77)
        self.write_i(0x10DC134,character)
        self.write_i(character,table)
        for offset,value in [(0x19a0,2),(0x19a4,2),(0x19a8,27000),(0x19ac,9)]:
            self.write_i(manager+offset,value)
        self.write_i(item,table)
        self.write_i(item+16,27000)
        self.write_i(kind,9)
        for offset,value,tail in [(0x44c,item,b'\xc2\x04\x00'),(0x18,item+8,b'\xc3'),(0xf8,kind,b'\xc3')]:
            stub = self.code + offset * 2
            self.write_i(table+offset,stub)
            self.cpu.mem_write(stub,b'\xb8'+struct.pack('<I',value)+tail)
        for address,value,tail in [(0x974AC0,0,b'\xc3'),(0x974920,3,b'\xc2\x04\x00'),
            (0x974B10,9,b'\xc3'),(0x488A20,0,b'\xc2\x0c\x00'),(0x404320,item,b'\xc2\x04\x00')]:
            self.cpu.mem_write(address,b'\xb8'+struct.pack('<I',value)+tail)
        queries=[]

        def query(cpu,address,size,data):
            """直接保存原循环传给 404320 的槽号。"""
            queries.append(self.read_i(cpu.reg_read(UC_X86_REG_ESP)+4))

        hook=self.cpu.hook_add(UC_HOOK_CODE,query,begin=0x404320,end=0x404320)
        try:
            self.cpu.reg_write(UC_X86_REG_ECX,self.owner)
            return self.integer(0x975400)&255,queries
        finally:
            self.cpu.hook_del(hook)
