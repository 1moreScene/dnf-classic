"""在同版本 EXE 的私有映像内执行牵引步进和强制位移插值，隔离地图和角色存储。"""
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EIP,
                               UC_X86_REG_ESP, UC_X86_REG_FPCW)
from reference_physics_exe import OriginalPhysics


class OriginalPosition(OriginalPhysics):
    """沿用公共物理验证器的只读映像、控制字和坐标存储。"""

    def __init__(self):
        """只替换角色坐标访问与时钟重启，通行接口记录原版传入的两个候选坐标。"""
        super().__init__()
        self.write_i(self.obj + 4, self.owner)
        self.write_i(self.owner, self.owner_table)
        self.put = self.code + 0x300
        self.write_i(self.owner_table + 0x8c, self.put)
        self.cpu.mem_write(self.put, bytes.fromhex('c20c00'))
        self.cpu.hook_add(UC_HOOK_CODE, self.record, begin=self.put, end=self.put)
        for i in range(3):
            addr = self.code + 0x340 + 0x10*i
            self.write_i(self.owner_table + 0x98 + 4*i, addr)
            self.cpu.mem_write(addr, bytes.fromhex('a1') + struct.pack('<I', self.vector + 4*i) + bytes.fromhex('c3'))
        self.cpu.mem_write(0xbc3c70, bytes.fromhex('c3'))
        self.cpu.mem_write(0xbc3bf0, bytes.fromhex('c20800'))

    def record(self, cpu, pc, size, data):
        """记录原 +8C 请求，不改变原函数后续访问的对象位置。"""
        self.result = list(struct.unpack('<3i', cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP)+4, 12)))

    def callback(self, cpu, pc, size, data):
        """原 +B8 的返回值由本次障碍条件决定。"""
        if pc == self.check_xy:
            self.checked = list(struct.unpack('<2i', cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP)+4, 8)))
            cpu.reg_write(UC_X86_REG_EAX, int(self.passable))

    def execute(self, entry, *args):
        """将整数按原栈布局传入并验证返回地址，限制模拟运行的指令数。"""
        stack = self.obj - 0x1000
        self.cpu.mem_write(stack, struct.pack('<I'+'i'*len(args), self.stop, *args))
        self.cpu.reg_write(UC_X86_REG_ESP, stack)
        self.cpu.reg_write(UC_X86_REG_ECX, self.obj)
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        self.cpu.emu_start(entry, self.stop, count=10000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        return self.cpu.reg_read(UC_X86_REG_EAX)

    def pull(self, elapsed, passable=True, fixed=False):
        """从 5BC0A0 入口执行真实速度和锚点，含类别 24 的提前返回。"""
        self.passable = passable
        self.checked = self.result = None
        self.cpu.mem_write(self.vector, struct.pack('<3i', 10, 20, 7))
        self.cpu.mem_write(self.obj + 0x74, struct.pack('<2f2i', 5, 2, 120, 40))
        self.write_i(self.vector + 32, 24)
        self.write_i(self.owner + 0x1f8, self.vector + 32)
        self.write_i(self.owner + 0x1fc, self.vector + 32 + (4 if fixed else 0))
        self.execute(0x5bc0a0, elapsed)
        return self.result

    def distance(self, x, y, team=100, dead=False, mask=0x211, limits=(100, 150), confused=False):
        """执行 AFED70 的 31 分支和 4FC970、4FB700，保留真实类型掩码、队伍及距离判断。"""
        me, target = self.owner, self.owner + 0x4000
        room, checked, operands = self.vector + 0x200, self.vector + 0x400, self.vector + 0x500
        mem = self.cpu.mem_write
        self.write_i(self.obj+0x7c, me)
        self.write_i(me+0xd4, room)
        self.write_i(room+0x90, room+0x100)
        self.write_i(room+0x94, room+0x104)
        self.write_i(room+0x100, target)
        self.write_i(checked, 0x31)
        self.write_i(checked+0x28, operands)
        self.write_i(checked+0x2c, operands+8)
        mem(operands, struct.pack('<2i', *limits))
        # 本次两个实参都是已知的碰撞对象，模拟转换、受保护整数、本机关卡与空的附加回调。
        mem(0xc5ba03, bytes.fromhex('8b442404 c3'))
        mem(0x402180, bytes.fromhex('8b01 c3'))
        self.write_i(0x108bdd8,room)
        self.write_i(me+0x528, me+0x8000)
        actor=me+0x8000
        for obj in (me, target, actor):
            self.write_i(obj,self.owner_table)
        self.write_i(me+0x90, 0)
        self.write_i(target+0x90, team)
        self.write_i(target+0xb4,mask)
        self.write_i(target+0x2134,int(dead))
        self.write_i(actor+0x300,int(confused))
        mem(target+0x10, struct.pack('<ii',x,y))
        for offset, address in [(0x60,0x4083f0),(0x2c,0x4a5ca0),(0x51c,0x7a6f80)]:
            self.write_i(self.owner_table+offset,address)
        for off, op in [(0x98,'8b4110 c3'), (0x9c,'8b4114 c3'), (0x1d0,'8b8190000000 c3'),
                        (0x2b8,'8b8128050000 c3'),(0x434,'8b8100030000 c20400'),(0x3e8,'31c0 c3')]:
            entry=self.code+0x500+off
            self.write_i(self.owner_table+off,entry)
            mem(entry,bytes.fromhex(op))
        mem(0x4ff2c0,bytes.fromhex('c20800'))
        return self.execute(0xafed70, checked, room+0x180) & 1

    def trigger(self):
        """原 AE3670 写开关，AE36C0 重置执行记录，AE3620 读回首项及越界返回值。"""
        slot = self.vector + 0x600
        self.write_i(self.obj+0x90, slot)
        self.write_i(self.obj+0x94, slot+0x38)
        self.write_i(slot+0x10, 3)
        self.cpu.mem_write(slot+0x18,bytes([1,1]))
        result = [self.execute(0xae3620,0)&1]
        self.execute(0xae3670,0,0)
        result.append(self.execute(0xae3620,0)&1)
        self.execute(0xae36c0,0)
        result.extend([self.execute(0xae3620,0)&1,self.execute(0xae3620,1)&1])
        assert self.cpu.mem_read(slot+0x10,4) == bytes(4)
        assert self.cpu.mem_read(slot+0x19,1) == bytes(1)
        self.execute(0xae3670,0,1)
        result.append(self.execute(0xae3620,0)&1)
        return result
