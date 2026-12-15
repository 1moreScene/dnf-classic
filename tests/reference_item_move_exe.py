"""执行原 974920、974C30、483750，鼠标和最终图像提交为隔离边界。"""
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESP
from reference_dungeon_exe import DungeonMachine


class OriginalItemMove(DungeonMachine):
    """保留原格子循环、分支和图标叠加顺序。"""

    def hit(self, x, y, strict=True, equipment=False):
        """提供窗口坐标和指针，执行完整原命中函数。"""
        self.write_i(self.owner + 4, self.table)
        self.write_i(self.table + 0x14, 334)
        self.write_i(self.table + 0x18, 40)
        self.write_i(self.vector, x)
        self.write_i(self.vector + 4, y)
        for index, address in enumerate((0xBCF120, 0xBCF130)):
            self.cpu.mem_write(address, b'\xa1' + struct.pack('<I', self.vector + index * 4) + b'\xc3')
        self.cpu.reg_write(UC_X86_REG_ECX, self.owner)
        return self.integer(0x974C30) if equipment else self.integer(0x974920, int(strict))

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
