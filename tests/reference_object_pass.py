"""隔离运行 Citris-60 的 OBJ 通行类型、角色候选坐标和物件列表查询。"""
import struct

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_FPCW)
from reference_world_exe import OriginalWorld


class ObjectPassMachine(OriginalWorld):
    """保留原角色和物件虚表，提供解码后的属性、列表、坐标存储和已知类型转换结果。"""

    def __init__(self):
        """复用物理夹具的向量存储与地图夹具的真实 TIL 行容器。"""
        super().__init__()
        self.listing = 0x2073000
        self.room = 0x2074000
        self.member = 0x2075000
        self.declaration = 0x2076000
        self.stack = 0x200f000
        self.write_i(self.owner, 0xdf02ac)
        self.write_i(self.owner + 0xb4, 0x111)
        self.write_i(self.owner + 0xc8, self.obj)
        self.write_i(self.obj + 8, self.table)
        self.write_i(self.owner + 0xd4, self.listing)
        self.write_i(self.listing + 0x114, self.room)
        self.write_i(self.room + 0x40, self.map)
        self.next_address = 0x2080000
        self.write_vector(self.listing + 0xc, struct.pack('<I', self.owner))
        self.start = self.next_address
        # 宽度容器的读取和 RTTI 的输入都是已知值。保留 4F81E0 返回后的真实判定。
        self.cpu.mem_write(0x40e870, bytes.fromhex('8b442404 3b05') + struct.pack('<I', self.declaration + 0x40)
                           + bytes.fromhex('0f94c0 c20400'))
        self.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        self.cpu.mem_write(0xc5ba03, bytes.fromhex('8b442404 c3'))
        # 固定物件的坐标表。角色继续经原 4A5D00 写入并由原 4F82D7 恢复。
        self.cpu.mem_write(self.actor_table, bytes(self.cpu.mem_read(0xd4cb04, 0x398)))
        self.write_i(self.actor_table + 0x94, self.actor_code)
        self.cpu.mem_write(self.actor_code, bytes.fromhex('8b442404 8b848100030000 c20400'))

    def pass_type(self, text):
        """将脚本值与原版字符串比较，执行原赋值分支，保留未知字符串的缺省值。"""
        self.cpu.reg_write(UC_X86_REG_ESI, self.declaration)
        self.cpu.reg_write(UC_X86_REG_EBP, self.stack + 0x200)
        self.cpu.reg_write(UC_X86_REG_EDI, 0)
        self.write_i(self.declaration + 0x18, -1)
        self.cpu.emu_start(0x90db94, 0x90db96, count=1)
        self.cpu.emu_start(0x90dba5, 0x90dbb8, count=8)
        if text is not None:
            values = [0xe9ba7c, 0xe9ba4c, 0xe9ba30, 0xe9ba04, 0xe9b9d8]
            pointer = next((p for p in values if self.cpu.mem_read(p, 80).decode('utf-16-le').split('\0')[0] == text), 0)
            # 仅替代字符串容器比较，地址均取原程序的 UTF-16 字面量。
            self.write_i(self.declaration + 0x40, pointer)
            self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
            self.cpu.emu_start(0x900794, 0x901869, count=80)
            assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x901869
        return self.read_i(self.declaration + 0x18)

    def install(self, case):
        """模拟已入场玩家及每个 OBJ 实例，各自保留队伍、尺寸、坐标和通行类型。"""
        self.next_address = self.start
        source = case['object']
        self.cpu.mem_write(self.vector, struct.pack('<3f', *source['position']))
        self.write_i(self.owner + 0x1e0, source['width'])
        self.write_i(self.owner + 0x1e8, source['depth'])
        self.write_i(self.owner + 0x1f0, case.get('floating_height', 0))
        self.write_i(self.owner + 0x47c, source['team'])
        objects = bytearray()
        for i, other in enumerate(case.get('obstacles', [])):
            obj = self.member + i * 0x800
            objects += struct.pack('<I', obj)
            self.write_i(obj, self.actor_table)
            self.write_i(obj + 0xb4, 0x21)
            self.write_i(obj + 0x1e0, other['width'])
            self.write_i(obj + 0x1e8, other['depth'])
            self.write_i(obj + 0x47c, other['team'])
            self.cpu.mem_write(obj + 0x300, struct.pack('<3i', *other['position']))
            self.pass_type(other['pass_type'])
            self.cpu.reg_write(UC_X86_REG_EDI, self.declaration)
            self.cpu.reg_write(UC_X86_REG_ESI, obj)
            self.cpu.emu_start(0x4ac84f, 0x4ac858, count=2)
        self.write_vector(self.listing + 0x8c, objects)
        self.tiles(self.map + 0x214, case['map']['tiles'])
        self.tiles(self.map + 0x224, case['map']['extended_tiles'])
        areas = b''.join(struct.pack('<4i', *a) for a in case['map']['virtual_movable_area'])
        self.write_vector(self.map + 0x160, areas)

    def can_move(self, case):
        """从角色虚表 +B8 进入，在 4F81E0 内实际执行 51C640、4FBA80、4F8700 和 4905E0。"""
        self.install(case)
        x, y, _ = case['object']['position']
        self.cpu.mem_write(self.stack, struct.pack('<IiiI', self.stop, x, y, self.stack + 0x100))
        self.cpu.reg_write(UC_X86_REG_ECX, self.owner)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.emu_start(self.read_i(self.read_i(self.owner) + 0xb8), self.stop, count=50000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        return bool(self.cpu.reg_read(UC_X86_REG_EAX) & 255)

    def step(self, case, axis, velocity, elapsed):
        """从 520B50 逐坐标移动到达障碍边界，读取执行完 4C8A70 后的实际坐标。"""
        self.install(case)
        self.write_i(self.obj + 0x74, self.owner)
        self.cpu.mem_write(self.vector + 12, bytes(12))
        self.cpu.mem_write(self.vector + 12 + axis * 4, struct.pack('<f', velocity))
        self.write_i(self.obj + 48 + axis * 4, -1)
        self.cpu.mem_write(self.stack, struct.pack('<III', self.stop, axis, elapsed))
        self.cpu.reg_write(UC_X86_REG_ECX, self.obj)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        self.cpu.emu_start(0x520b50, self.stop, count=2000000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        return struct.unpack('<3f', self.cpu.mem_read(self.vector, 12))
