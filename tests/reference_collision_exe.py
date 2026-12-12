"""原 4FA010/AD6440 机器码的独立命中参考；仅替换加密数值容器存取及生命周期。"""
from __future__ import annotations
import struct
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP, UC_X86_REG_FPCW
from reference_physics_exe import OriginalPhysics


class OriginalCollision(OriginalPhysics):
    """使用原世界变换、框循环、首命中选择与交集算法，不重写原判断。"""
    def __init__(self):
        """把加密浮点容器替换为同布局八字节普通容器，保留全部算术消费者。"""
        super().__init__()
        self.cpu.mem_write(0x438b60, bytes.fromhex('d901 c3'))
        # 404540/404590 均把参数所指值赋给 ECX 容器，只替换保护存储。
        assign = bytes.fromhex('8b442404 8b10 8911 c20400')
        self.cpu.mem_write(0x404540, assign)
        self.cpu.mem_write(0x404590, assign)
        # 原 46F2F0 是保护容器的 +=，只保留原单精度写回接口。
        self.cpu.mem_write(0x46f2f0, bytes.fromhex('d901 8b442404 d800 d919 c20400'))
        # 临时六数值容器的构造与析构不再涉及保护池或分配器。
        self.cpu.mem_write(0x46ff00, bytes.fromhex('57 8bf9 31c0 b90c000000 f3ab 5f c3'))
        self.cpu.mem_write(0x470250, b'\xc3')
        self.first = 0x2070000
        self.second = 0x2071000
        self.output = 0x2072000
        self.attacker = 0x2073000
        self.target = 0x2074000
        self.animation_a = 0x2075000
        self.animation_b = 0x2076000
        self.actor_table = 0x2077000
        for index, (slot, offset) in enumerate(((0x98, 4), (0x9c, 8), (0xa0, 12), (0xcc, 16), (0x2f0, 20), (0x2f8, 20))):
            address = 0x2063000 + index * 0x20
            self.cpu.mem_write(address, b'\x8b\x81' + struct.pack('<I', offset) + b'\xc3')
            self.write_i(self.actor_table + slot, address)

    def store_box(self, address, box):
        """六个值按原每个八字节保护容器的步距存储。"""
        self.cpu.mem_write(address, b''.join(struct.pack('<fI', value, 0) for value in box['origin'] + box['size']))

    def run(self, entry, arguments):
        """调用原 cdecl 消费者并读取 AL 命中位及写出的原交集。"""
        self.cpu.mem_write(self.output, bytes(48))
        stack = 0x200f000
        self.cpu.mem_write(stack, struct.pack('<' + 'I' * (len(arguments) + 1), self.stop, *arguments))
        self.cpu.reg_write(UC_X86_REG_ESP, stack)
        self.cpu.reg_write(UC_X86_REG_ECX, 0)
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        self.cpu.emu_start(entry, self.stop, count=200000)
        if not self.cpu.reg_read(UC_X86_REG_EAX) & 0xff:
            return None
        values = [struct.unpack('<f', self.cpu.mem_read(self.output + index * 8, 4))[0] for index in range(6)]
        return dict(origin=values[:3], size=values[3:])

    def intersect(self, case):
        """直接执行 AD6440 的边界比较及可选交集写回。"""
        self.store_box(self.first, case['left'])
        self.store_box(self.second, case['right'])
        return self.run(0xad6440, [self.first, self.second, self.output])

    def animation(self, case):
        """执行整个 4FA010，包含左右镜像、三轴位移与多框声明顺序。"""
        next_address = 0x2080000
        for actor, position, right in ((self.attacker, case['attacker_position'], case['attacker_facing_right']),
                                       (self.target, case['target_position'], case['target_facing_right'])):
            self.cpu.mem_write(actor, struct.pack('<I5i', self.actor_table, *position, int(right), 1))
        for animation, offset, boxes in ((self.animation_a, 0xa0, case['attack']),
                                         (self.animation_b, 0xb0, case['damage'])):
            self.cpu.mem_write(animation, bytes(0x200))
            start = next_address if boxes else 0
            for bounds in boxes:
                self.store_box(next_address, dict(origin=bounds[:3], size=bounds[3:]))
                next_address += 48
            end = next_address if boxes else 0
            self.cpu.mem_write(animation + offset, struct.pack('<4I', 0, start, end, end))
        return self.run(0x4fa010, [self.attacker, self.animation_a, self.target, self.animation_b, self.output])
