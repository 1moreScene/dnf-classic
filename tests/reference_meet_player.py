"""在 Citris-60 私有映像中执行对象分派、当前帧相交、计时和颜色写入。"""
import struct
from collections import defaultdict

from capstone import Cs, CS_ARCH_X86, CS_MODE_32
from unicorn import UC_HOOK_CODE, UC_HOOK_MEM_WRITE
from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP

from reference_dungeon_exe import DungeonMachine


def factory_ids():
    """枚举全部 16 位编号，真实工厂分支在分配点暂停，检查构造完成后是否强制设置 +7E5。"""
    machine = DungeonMachine()
    cpu = machine.cpu

    def stop(engine, address, size, data):
        """隔离堆分配和未命中特殊构造时的普通登记表查询。"""
        engine.emu_stop()

    for address in (0x401E80, 0x439EA0):
        cpu.hook_add(UC_HOOK_CODE, stop, begin=address, end=address)
    branches = defaultdict(list)
    sp = machine.bp - 0x2000
    for number in range(65536):
        machine.write_i(sp, machine.stop)
        machine.write_i(sp + 4, number)
        cpu.reg_write(UC_X86_REG_ESP, sp)
        cpu.emu_start(0x610710, machine.stop, count=120)
        ip = cpu.reg_read(UC_X86_REG_EIP)
        if ip == 0x401E80:
            branches[machine.read_i(cpu.reg_read(UC_X86_REG_ESP))].append(number)
        else:
            assert ip in (0x439EA0, machine.stop), (number, hex(ip))
    enabled = []
    decoder = Cs(CS_ARCH_X86, CS_MODE_32)
    for ret, numbers in branches.items():
        for pc, _, op, args in decoder.disasm_lite(bytes(cpu.mem_read(ret, 86)), ret):
            if pc in (0x610855, 0x61086D) or (op == 'jmp' and args in ('0x61086d', '0x610855')):
                enabled.extend(numbers)
                break
            if op in ('ret', 'jmp'):
                break
    return sorted(enabled)


def creation_trace(index, declared):
    """执行真实工厂和构造的透明位读写，跳过其他成员初始化、字符串和资源管理器。"""
    m = DungeonMachine()
    cpu = m.cpu
    trace = []

    def record(engine, access, address, size, value, data):
        """保留每一次写入透明标志的原地址和值，避免仅比较最后一个值。"""
        trace.append((engine.reg_read(UC_X86_REG_EIP), value))

    def skip(engine, address, size, data):
        """跳过与判定无关的成员初始化，保留函数返回、声明复制、虚调用和工厂后处理。"""
        if address == 0x4AC1DE:
            engine.reg_write(UC_X86_REG_ESP, engine.reg_read(UC_X86_REG_ESP) + 8)
        engine.reg_write(UC_X86_REG_EIP, data)

    def pointer(value):
        """提供私有内存地址的四字节表示。"""
        return struct.pack('<I', value)

    cpu.hook_add(UC_HOOK_MEM_WRITE, record, begin=m.obj + 0x7e5, end=m.obj + 0x7e5)
    cpu.reg_write(UC_X86_REG_ESI, m.vector)
    cpu.emu_start(0x90DD53, 0x90DD63, count=4)
    if declared is not None:
        cpu.mem_write(0x4048D0, bytes.fromhex('b001 c3'))
        cpu.mem_write(0x899580, b'\xb8' + pointer(declared) + b'\xc3')
        cpu.reg_write(UC_X86_REG_ESP, m.bp - 0x2000)
        cpu.emu_start(0x901819, 0x901869, count=50)
    assert cpu.mem_read(m.vector + 0x17a, 1)[0] == (255 if declared is None else int(declared != 0))
    for address in [0x43E250, 0x43D840, 0x43DBA0, 0x4044C0]:
        cpu.mem_write(address, b'\xc3')
    cpu.mem_write(0xC5B4EB, bytes.fromhex('c21400'))
    cpu.mem_write(0x401E80, b'\xb8' + pointer(m.obj) + b'\xc3')
    cpu.mem_write(0x439EA0, bytes.fromhex('b801000000 c20400'))
    cpu.mem_write(0x439B70, bytes.fromhex('8b442404 c700') + pointer(m.table + 0x400) + bytes.fromhex('c20800'))
    cpu.mem_write(0xBD7B40, b'\xb8' + pointer(m.vector) + bytes.fromhex('c20800'))
    for start, end in [(0x4AC1DE, 0x4AC2C3), (0x4AC716, 0x4ACEE8), (0x4ACF2C, 0x4AC729)]:
        cpu.hook_add(UC_HOOK_CODE, skip, end, start, start)
    assert m.integer(0x610710, index, 0) == m.obj
    return trace


class MeetPlayer(DungeonMachine):
    """使用真实对象虚表和颜色写入，只提供已解码的帧、XYZ 与毫秒时钟。"""

    def __init__(self):
        """不进入旁观模式，帧已就绪。保留原类型检查、区域比较、插值、取整与递归写色。"""
        super().__init__()
        self.cpu.mem_write(0x441A70, bytes.fromhex('31c0 c20400'))
        self.cpu.mem_write(0xADABE0, b'\xc3')
        self.write_i(0x10DC134, self.owner)
        self.write_i(0x1164314, 0)
        self.write_i(0xD0128C, self.code + 0x400)
        self.cpu.mem_write(self.code + 0x400, b'\xa1' + struct.pack('<I', self.vector + 0x400) + b'\xc3')
        for i in range(3):
            self.cpu.mem_write(0x408480 + 16*i, b'\x8b\x81' + struct.pack('<I', 0x300 + i*4) + b'\xc3')

    def install(self, obj, frame):
        """布置当前 ANI 帧和 IMG 裁剪元数据，缩放按原帧字段的存储方式写入。"""
        x, y, z, dx, dy, tx, ty, w, h, sx, sy, flip = frame
        ani, image = obj + 0x900, obj + 0xb00
        self.write_i(obj, 0xD4CB04)
        self.write_i(obj + 0xb4, 0x21)
        self.write_i(obj + 0xd4, self.vector)
        self.write_i(obj + 0xd8, ani)
        self.cpu.mem_write(obj + 0x300, struct.pack('<iii', x, y, z))
        self.write_i(ani + 0x6c, image)
        self.cpu.mem_write(image + 0x1c, struct.pack('<HHhh', w, h, tx, ty))
        self.cpu.mem_write(ani + 0x74, struct.pack('<ii', dx, dy))
        for offset, scale in [(0x7c, sx), (0x80, sy)]:
            bits, = struct.unpack('<I', struct.pack('<f', scale))
            self.write_i(ani + offset, bits + ani + offset)
        self.write_i(ani + 0xc0, flip)

    def start(self, frames):
        """初始化对象列表，分别持有时钟、透明状态和当前颜色。"""
        self.objects = [0x2070000 + 0x1000*i for i in range(len(frames))]
        self.write_i(self.vector + 0x90, self.vector + 0x200)
        self.write_i(self.vector + 0x94, self.vector + 0x200 + 4*len(frames))
        for i, (obj, frame) in enumerate(zip(self.objects, frames)):
            self.install(obj, frame)
            self.write_i(self.vector + 0x200 + 4*i, obj)
            self.write_i(obj + 0x7e5, 1)
            self.write_i(obj + 0x7e8, 3)
            self.write_i(obj + 0x7f0, 255)
            self.write_i(obj + 0x988, 0xff123456)

    def step(self, now, player):
        """通过 +14 执行原列表更新，截取最终写给帧的颜色而非只比对缓存的 alpha。"""
        self.install(self.owner, player)
        self.write_i(self.vector + 0x400, now)
        colors = []
        for obj in self.objects:
            sp = self.bp - 0x2000
            self.write_i(sp, self.stop)
            self.cpu.reg_write(UC_X86_REG_ESP, sp)
            self.cpu.reg_write(UC_X86_REG_ECX, obj)
            self.cpu.emu_start(self.read_i(self.read_i(obj) + 0x14), self.stop, count=20000)
            assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
            color = self.read_i(obj + 0x988)
            assert color & 0xffffff == 0x123456
            colors.append(color >> 24 & 255)
        return [self.read_i(0x1091F8C), colors]
