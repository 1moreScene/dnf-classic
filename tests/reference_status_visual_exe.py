"""在独立 PE32 映像中复核冰层缩放、摇杆锚点和角色失明两次提交的坐标。"""
import struct

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP
from reference_skill_exe import OriginalSkills


class OriginalStatusVisual(OriginalSkills):
    """注入角色坐标、房间焦点与帧表，计算部分仍由 Citris-60 原指令执行。"""

    def __init__(self):
        """准备无镜头滚动的场景、原 +398 受击动作读取和两个摇杆动画接收器。"""
        super().__init__()
        self.world = self.allocate(0x200)
        self.room = self.allocate(0x100)
        self.hud = self.allocate(0x640)
        self.damage = self.allocate(0x200)
        self.frame = self.allocate(0x8c)
        self.sprite = self.allocate(0x80)
        self.status = self.allocate(0x100)
        self.frames = []
        self.draws = []
        self.write_i(0x10dc134, self.actor)
        self.write_i(0x108c6e8, self.actor)
        self.write_i(self.room+0x48, self.actor)
        self.write_i(self.room+0x90, self.world)
        self.write_i(self.status+0x30, self.actor)
        self.write_i(self.actor+0x1b00, self.damage)
        self.write_i(self.actor_table+0x398, 0x4bb3e0)
        self.install_frame(self.damage, self.frame)
        self.write_i(self.frame, self.sprite)
        self.write_i(0x1164314, self.key)
        for offset, value in [(0x28, self.actor), (0x60, self.world), (0x8c, self.room), (0x498, 1)]:
            self.constant(offset, value)
        for address, code in [(0xad9bc0, 'c20400'), (0xadabe0, 'c3'), (0xad9230, 'c21000'),
                              (0x401e80, 'c3'), (0xade260, '8bc1 c20c00'), (0xbcc1a0, 'c22400')]:
            self.cpu.mem_write(address, bytes.fromhex(code))
        for address in [0x401e80, 0xbcc1a0, 0xad9230]:
            self.cpu.hook_add(UC_HOOK_CODE, self.observe, begin=address, end=address)
        for i in range(3):
            self.write_i(0x10a2c00+4*i, self.sprite+i)

    def constant(self, slot, value):
        """只替换不带参数的外部虚接口。"""
        address = self.code+0x3000+slot*2
        self.write_i(self.actor_table+slot, address)
        storage = self.code+0x4000+slot
        self.write_i(storage, value)
        self.cpu.mem_write(address, b'\xa1'+struct.pack('<I', storage)+b'\xc3')

    def position(self, x, y, z):
        """提供原世界坐标，51BE10 和 51BE50 自行处理投影和离地高度。"""
        for slot, value in zip([0x98, 0x9c, 0xa0], [x, y, z]):
            self.constant(slot, value)

    def particle_position(self, start, point, current, gravity, age):
        """执行原相对位置登记、父坐标更新、运动块回写和重力位移。省略自主移动与碰撞。"""
        movement = self.allocate(0x140)
        motion = self.allocate(0xb4)
        self.write_i(movement + 8, self.table)
        self.write_i(movement + 0x78, motion)
        self.write_i(movement + 0x7c, 1)
        self.write_i(motion, 0xd22d94)
        self.write_i(motion + 0x4c, gravity)
        self.write_i(0x20c7020, age)
        self.cpu.mem_write(self.vector, struct.pack('<3f', *point))
        self.position(*start)
        self.call(0x521b70, [self.actor], receiver=movement)
        self.position(*current)
        self.cpu.reg_write(UC_X86_REG_ECX, movement)
        self.cpu.reg_write(UC_X86_REG_ESP, 0x200f000)
        for begin, end in [(0x522d60, 0x522dfa), (0x5231bc, 0x523228)]:
            self.cpu.emu_start(begin, end, count=2000)
            assert self.cpu.reg_read(UC_X86_REG_EIP) == end
        return struct.unpack('<3i', self.cpu.mem_read(motion + 0xa0, 12))

    def install_frame(self, animation, frame):
        """填入原单帧向量，供 AD8030、AD7B20 遍历。"""
        self.write_i(animation+0x60, frame)
        self.write_i(animation+0x64, frame+0x8c)
        self.write_i(animation+0xf8, -1)

    def observe(self, cpu, address, size, data):
        """为三个冰层分配独立的帧存储，记录最终绘制调用的实参。"""
        stack = cpu.reg_read(UC_X86_REG_ESP)
        if address == 0x401e80:
            animation = self.allocate(self.read_i(stack+4))
            frame = self.allocate(0x8c)
            self.install_frame(animation, frame)
            self.frames.append(frame)
            cpu.reg_write(UC_X86_REG_EAX, animation)
        elif address == 0xad9230:
            self.draws.append([self.read_i(stack+8), self.read_i(stack+12)])
        else:
            x, y, sprite, sx, sy = struct.unpack('<iiIII', cpu.mem_read(stack+4, 20))
            assert sx == sy
            self.draws.append([sprite-self.sprite, x, y, sx])

    def freeze(self, width, height, sx, sy):
        """执行原构造和三次缩放，反读每层写入后的单精度位模式。"""
        self.frames.clear()
        self.cpu.mem_write(self.sprite+0x1c, struct.pack('<HH', width, height))
        for i, scale in enumerate([sx, sy]):
            bits, = struct.unpack('<I', struct.pack('<f', scale))
            at = self.frame+0x10+4*i
            self.write_i(at, (bits ^ self.key)+at)
        self.call(0x523d10, [], receiver=self.status)
        rates = [[((self.read_i(p)-p) & 0xffffffff) ^ self.key
                  for p in (f+0x10, f+0x14)] for f in self.frames]
        assert len(rates) == 3 and rates[0] == rates[1] == rates[2]
        return rates[0]

    def shake(self, position, reset=True):
        """执行两层摇杆的初次定位或保持已有坐标。"""
        self.position(*position)
        if reset:
            self.cpu.mem_write(self.hud+0x619, b'\x00')
        self.draws.clear()
        self.call(0xa422e0, [], receiver=self.hud)
        assert len(self.draws) == 2 and self.draws[0] == self.draws[1]
        return self.draws[0]

    def blind(self, position, power, front):
        """截取 BCC1A0 调用之前的中心帧、补边帧、投影坐标和缩放。"""
        self.position(*position)
        self.draws.clear()
        self.call(0x523a20, [int(not front), power])
        return list(self.draws)

    def drawable(self, width, height, x, y, canvas_width, canvas_height):
        """以已加载纹理条件执行 B967B0，覆盖空帧判断和正常帧对照。"""
        self.cpu.mem_write(self.sprite+4, b'\x01')
        self.write_i(self.sprite+0x48, 1)
        self.cpu.mem_write(self.sprite+0x1c, struct.pack('<HHhhHH', width, height, x, y,
                                                        canvas_width, canvas_height))
        return bool(self.call(0xb967b0, [], receiver=self.sprite) & 255)
