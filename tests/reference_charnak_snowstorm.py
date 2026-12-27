"""用原落雪 ATK、物件与角色虚表执行 4C0150 到 0E 的施加链。"""
import struct

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP

from reference_active_status_exe import OriginalActiveStatus


class SnowfallStatus(OriginalActiveStatus):
    """隔离属性存储、控制权、随机抽取及网络写入。保留类别与来源、概率、时长和 0E 参数分派。"""

    def __init__(self, pvf):
        """沿用 8A19D0 的实际 ATK 安装，+234 直接从 48053 的原虚表取得。"""
        super().__init__()
        path = 'passiveobject/common/attackinfo/coldboysnowfall.atk'
        lines = pvf.read(path).decode('ascii').splitlines()
        fields = self.install([int(s) if s.isdigit() else s.strip('`') for s in lines if s])
        self.slot = self.snapshot()['active_status'][0]
        # 原夹具把浮点读取边界投影到槽首四字节，值仍取刚才安装的原字段。
        self.write_i(self.attack + 0x54, fields['0x54'])
        self.owner = self.actor + 0x3000
        self.snow = self.attack - 0x234
        self.write_i(self.snow, 0xD9132C)
        self.write_i(self.snow + 0x528, self.owner)
        self.write_i(self.owner, self.slot_table)
        self.write_i(self.owner + 0xB4, 0x111)
        self.write_i(self.owner + 0xB8, 0x111)
        self.protect(self.owner + 0xBC, 10000)
        self.write_i(self.actor + 0xB4, 0x111)
        self.write_i(self.actor + 0xB8, 0x111)
        self.protect(self.actor + 0xBC, 11)
        self.protect(0x20B7018, 0)
        self.cpu.mem_write(0x108C9A8, struct.pack('<f', 100.))
        for offset in (0x50, 0x178):
            self.cpu.mem_write(self.attributes + offset, struct.pack('<f', 1.))
        self.equipment(0, 0)
        # 目标无旧异常，来源等级 52。+42C 记录安装请求，继续由 4BF9E0 构造完整的 0E。
        self.write_i(self.actor_table + 0x434, self.code + 0x4400)
        self.cpu.mem_write(self.code + 0x4400, bytes.fromhex('31c0 c20400'))
        self.cpu.mem_write(self.code + 0x4440, bytes.fromhex('b834000000 c3'))
        self.write_i(self.slot_table + 0x1DC, self.code + 0x4440)
        for offset in (0x40, 0x44, 0x1DC, 0x424, 0x428, 0x544, 0x5A0):
            self.write_i(self.actor_table + offset, self.read_i(0xDF1844 + offset))
        for offset in (0x2C, 0x40, 0x44, 0x2B8):
            self.write_i(self.slot_table + offset, self.read_i(0xDF389C + offset))
        self.write_i(self.slot_table + 0x368, self.read_i(self.actor_table + 0x368))
        self.write_i(self.actor_table + 0x42C, self.code + 0x4480)
        self.cpu.mem_write(self.code + 0x4480, bytes.fromhex('c21c00'))
        # C5BA03 的输入只可能是经 +2B8 取得的活动角色或空指针。44FEB0 只隔离临时存储。
        for address, code in [(0x4A8E70, 'c3'), (0xC5BA03, '8b442404 c3'),
                              (0x44FEB0, '8b442404 c20400'), (0x92B830, 'c3')]:
            self.cpu.mem_write(address, bytes.fromhex(code))
        net = self.owner + 0x1000
        self.write_i(0x108C6E8, net)
        self.write_i(0x114F928, net)
        self.write_i(net, net + 4)
        slots = {8: 2, 0x20: 1, 0x24: 1, 0x44: 4}
        for offset, count in slots.items():
            self.write_i(net + 4 + offset, self.code + 0x4600 + offset)
            self.cpu.mem_write(self.code + 0x4600 + offset, b'\xc2' + struct.pack('<H', count * 4))
        for at in (0x4BA9B0, 0x4A8E70, 0x92B830, 0x4BD2B2, self.code + 0x4480,
                   *(self.code + 0x4600 + s for s in slots)):
            self.cpu.hook_add(UC_HOOK_CODE, self.observe, begin=at, end=at)

    def equipment(self, level, duration):
        """4BFA74、4BFA8F 取来源的冰冻等级加值与时长百分比。"""
        self.protect(self.attributes + 0x430, level)
        self.protect(self.attributes + 0x4C0, duration)

    def observe(self, cpu, address, size, data):
        """记录 +424、+42C、最终比较前的概率、各个包字段和提交标记。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        values = struct.unpack('<8I', cpu.mem_read(sp + 4, 32))
        if address == 0x4A8E70:
            cpu.reg_write(UC_X86_REG_EAX, int(self.control))
        elif address == 0x92B830:
            cpu.reg_write(UC_X86_REG_EAX, self.roll)
        elif address == 0x4BD2B2:
            self.chance, = struct.unpack('<f', cpu.mem_read(sp + 24, 4))
        elif address == 0x4BA9B0:
            self.initial = values
        elif address == self.code + 0x4480:
            self.applied = values[:7]
        elif address == self.code + 0x4608:
            self.header = values[:2]
        elif address == self.code + 0x4644:
            self.flushed = True
        else:
            self.packet.append(values[0] & (255 if address == self.code + 0x4620 else 65535))

    def hit(self, level, intelligence, resistance, roll, control=True):
        """原 4C0150 遍历三个碰撞槽，原入口自行决定是否抽取、换算、调用 +42C 和发包。"""
        self.control = control
        self.roll = roll
        self.chance = self.header = self.initial = self.applied = None
        self.flushed = False
        self.packet = []
        self.protect(self.attributes, level)
        self.protect(self.attributes + 0x48, intelligence)
        self.protect(self.attributes + 0xF0, resistance)
        self.call(self.read_i(self.actor_table + 0x5A0), [self.snow], receiver=self.actor)
        return self.packet
