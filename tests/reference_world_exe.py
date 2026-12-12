"""隔离执行原 CNRDMap::4905E0 及其实际格子、区域消费者，不替换地图算法。"""
from __future__ import annotations
import struct
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP
from reference_physics_exe import OriginalPhysics


class OriginalWorld(OriginalPhysics):
    """只用内存中的真实图块容器和对象虚接口，不启动任何客户端进程。"""
    def __init__(self):
        """提供坐标与属性虚接口；原地图函数及其所有辅助函数均保留原机器码。"""
        super().__init__()
        self.map = 0x2070000
        self.actor = 0x2071000
        self.actor_table = 0x2072000
        self.actor_code = 0x2062000
        self.fields = {0x98: 4, 0x9c: 8, 0x210: 12, 0x214: 12, 0x208: 16,
                       0x20c: 20, 0x1d0: 24, 0x218: 28, 0x21c: 32, 0x220: 36, 0x224: 40}
        for index, (slot, field) in enumerate(self.fields.items()):
            code = self.actor_code + index * 0x20
            self.cpu.mem_write(code, b'\x8b\x81' + struct.pack('<I', field) + b'\xc3')
            self.write_i(self.actor_table + slot, code)
        # 本夹具把完整来源类型门控的结果以 0x11 标志提供；不测试被动对象类型门控。
        flag_code = self.actor_code + 0x200
        self.cpu.mem_write(flag_code, bytes.fromhex('31c0 837c240411 7506 8b812c000000 c20400'))
        self.write_i(self.actor_table + 0x2c, flag_code)

    def allocate(self, data):
        """在私有工作内存中顺序保存容器或元素，不调用来源客户端分配器。"""
        address = self.next_address
        self.cpu.mem_write(address, bytes(data))
        self.next_address += (len(data) + 15) & -16
        if self.next_address >= 0x2100000:
            raise ValueError('world fixture too large')
        return address

    def write_vector(self, address, records):
        """构造原 nstl::vector 的分配器字、起始、结束与容量指针。"""
        start = self.allocate(records) if records else 0
        self.cpu.mem_write(address, struct.pack('<IIII', 0, start, start + len(records) if start else 0,
                                                 start + len(records) if start else 0))

    def tiles(self, address, tiles):
        """每个图块保留原 0x24 字节布局，每行保留十四个通行类型和原行容器布局。"""
        records = bytearray()
        for tile in tiles:
            rows = bytearray()
            for row in tile:
                start = self.allocate(struct.pack('<14i', *row))
                rows.extend(struct.pack('<IIII', 0, start, start + 56, start + 56))
            start = self.allocate(rows) if rows else 0
            record = bytearray(0x24)
            struct.pack_into('<IIII', record, 0x14, 0, start, start + len(rows) if start else 0,
                             start + len(rows) if start else 0)
            records.extend(record)
        self.write_vector(address, records)

    def can_place(self, case):
        """在原有容器结构上执行完整 4905E0；期待值不由 Python 重写其判断。"""
        self.next_address = 0x2080000
        self.cpu.mem_write(self.map, bytes(0x300))
        self.cpu.mem_write(self.actor, bytes(0x100))
        self.write_i(self.actor, self.actor_table)
        source = case['object']
        x, y, z = source['position']
        width, depth = source['width'], source['depth']
        left, top = x - int(width / 2), y - int(depth / 2)
        values = [x, y, z, width, depth, source['team'], left, left + width, top, top + depth,
                  int(source['bounded_by_map'])]
        self.cpu.mem_write(self.actor + 4, struct.pack('<11i', *values))
        declaration = case['map']
        self.tiles(self.map + 0x214, declaration['tiles'])
        self.tiles(self.map + 0x224, declaration['extended_tiles'])
        areas = b''.join(struct.pack('<4i', *area) for area in declaration['virtual_movable_area'])
        self.write_vector(self.map + 0x160, areas)
        stack = 0x200f000
        self.cpu.mem_write(stack, struct.pack('<II', self.stop, self.actor))
        self.cpu.reg_write(UC_X86_REG_ESP, stack)
        self.cpu.reg_write(UC_X86_REG_ECX, self.map)
        self.cpu.emu_start(0x4905e0, self.stop, count=300000)
        return bool(self.cpu.reg_read(UC_X86_REG_EAX) & 0xff)

