"""直接执行同版防具精通的选择、累计、脚本取列和属性写回。"""
import struct
from reference_skill_exe import OriginalSkills

TAGS = [8, 0x18, 0x28, 0x38, 0x48, 0x58, 0x258, 0x2b8]
RATES = [0x20, 0x220, 0x230, 0x240, 0x250, 0x318, 0x320, 0x338]


class OriginalMastery(OriginalSkills):
    """隔离原函数。SKL 查表、场景物品及已初始化的附加对象由内存夹具提供。"""

    def __init__(self):
        """保留原保护字段双副本和计算指令，浮点读取也走原整数保护入口。"""
        super().__init__()
        self.appendage = self.allocate(0x450)
        self.weapon_app = self.allocate(0x100)
        self.attack = self.allocate(0x200)
        self.cpu.mem_write(0x562690, bytes.fromhex('8b442404 8b0481 c22000'))
        self.cpu.mem_write(0x407070, bytes.fromhex('8b442404 8b00 ba') +
                           struct.pack('<I', self.code + 0x1c00) + bytes.fromhex('8902 895104 83c204 895108 c20400'))
        self.cpu.mem_write(0xc5ba03, bytes.fromhex('8b442404 c3'))
        # 原 43A310 清空参数后，只记录 476490 收到的保护字段地址。
        self.cpu.mem_write(0x476490, bytes.fromhex('8b442404 894104 c20400'))
        self.write_i(self.actor_table + 0x644, 0x4dcbd0)
        self.levels = self.allocate(0x400)
        self.data = 0x2023000
        self.gear = self.allocate(0x1000)
        self.write_i(self.actor + 0x2e58, self.appendage)
        self.write_i(self.appendage, 0xd28b1c)
        self.write_i(self.appendage + 4, self.actor)
        self.write_i(0xd28b1c + 0x68, self.code + 0x1800)
        self.cpu.mem_write(self.code + 0x1800, bytes.fromhex('b801000000 c3'))
        self.write_i(self.actor_table + 0x670, self.code + 0x1900)
        self.cpu.mem_write(self.code + 0x1900, bytes.fromhex('8b442404 8b0485') +
                           struct.pack('<I', self.levels) + bytes.fromhex('c20400'))
        self.cpu.mem_write(0x438b60, b'\x51\xe8' + struct.pack('<i', 0x402180-0x438b66)
                           + bytes.fromhex('890424 d90424 59 c3'))
        self.cpu.mem_write(0x5658e0, bytes.fromhex('8b442408 c1e006 05') +
                           struct.pack('<I', self.data) + b'\xc3')
        self.cpu.mem_write(0x562570, bytes.fromhex('8b442404 8b0481 c20800'))
        self.write_i(0x10dd130, 1)
        self.protect(0x10dd128, 0x41200000)
        for i in range(5):
            self.protect(0x10dd134 + i*8, 0)
        for i in [*range(0x70, 0xc8, 8), *range(0xdc, 0x44c, 8)]:
            self.protect(self.appendage+i, 0)
        self.write_i(self.slot_table + 0xf8, 0x4f7890)
        self.write_i(self.slot_table + 0x10c, self.code+0x1910)
        self.cpu.mem_write(self.code+0x1910, bytes.fromhex('8d8180010000 c3'))
        self.write_i(self.slot_table + 0x118, self.code+0x1930)
        self.cpu.mem_write(self.code+0x1930, bytes.fromhex('8b4104 c3'))

    def evaluate(self, job, static, learned, worn):
        """用五个实际位置和独立的强化、品级、损坏标志执行原入口。"""
        for i in TAGS+RATES+[0x358]:
            self.protect(self.attributes+i, 0)
        self.cpu.mem_write(self.levels, bytes(0x400))
        self.write_i(self.actor+0x2410, job)
        for skill, values in static.items():
            self.cpu.mem_write(self.data+64*skill, struct.pack('<16i', *(values+[0]*(16-len(values)))))
        for skill in learned:
            self.write_i(self.levels+4*skill, 1)
        self.call(0x5bcd60, [job], self.appendage)
        for i, entry in enumerate(worn):
            addr = self.gear + i*0x200
            self.write_i(0x20c5000 + (11+i)*4, addr if entry else 0)
            if entry:
                kind, grade, upgrade, broken = entry
                self.write_i(addr, self.slot_table)
                self.write_i(addr+4, broken)
                self.protect(addr+0x128, kind)
                self.protect(addr+0x24, grade)
                self.protect(addr+0x188, upgrade)
        self.call(0x5bc2c0, [], self.appendage)
        self.call(0x4e24f0, [], self.actor)
        self.call(0x5be160, [self.attributes], self.appendage)
        return [self.call(0x402180, [], self.attributes+i) for i in TAGS+RATES]

    def weapon(self, job, kind, skill, level, row):
        """执行原武器类型向量构造、属性和单次攻击消费者，参数容器仅截取写入地址。"""
        app, atk = self.weapon_app, self.attack
        self.write_i(app+4, self.actor)
        self.cpu.mem_write(app+0x70, bytes(16))
        setup = {0x80: 18, 0xc0: 0x3f800000, 0xe0: job, 0xe8: skill}
        for i in range(0x80, 0xf8, 8):
            self.protect(app+i, setup.get(i, 0))
        self.cpu.mem_write(self.data+64*skill, struct.pack('<16i', *(row+[0]*(16-len(row)))))
        self.call(0x5c13f0, [level], app)
        self.write_i(self.actor+0x1dd4, self.gear)
        self.write_i(0x20c5000+9*4, self.gear)
        self.write_i(self.gear, self.slot_table)
        self.write_i(self.gear+4, 0)
        self.protect(self.gear+0x128, kind)
        for i in [0x240, 0x358, 0x2b0, 0x2d0]:
            self.protect(self.attributes+i, 0)
        self.call(0x5c10b0, [self.attributes], app)
        for i in [0x1c, 0x54, 0x6c, 0x9c, 0x100, 0x108, 0x188]:
            self.protect(atk+i, {0x1c: 1, 0x188: 0x3f800000}.get(i, 0))
        self.write_i(atk+0x48, 18)
        self.cpu.mem_write(atk+0xb4, bytes(16))
        self.call(0x5c11d0, [atk], app)
        result = [self.call(0x402180, [], self.attributes+i) for i in [0x2b0, 0x2d0, 0x240]]
        result += [self.call(0x402180, [], atk+i) for i in [0x100, 0x108]]
        status, = struct.unpack('<I', self.cpu.mem_read(atk+0x48, 4))
        if status == 18:
            return result, None
        param, = struct.unpack('<I', self.cpu.mem_read(atk+0xb8, 4))
        return result, [status, *[self.call(0x402180, [], atk+i) for i in [0x54, 0x6c, 0x9c]],
                        self.call(0x402180, [], param)]
