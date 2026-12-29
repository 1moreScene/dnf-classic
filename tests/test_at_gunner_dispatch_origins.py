"""在隔离的 Citris-60 x86 映像中联跑战斗写包、收件、分派和感电追加命中。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP,
)

from reference_game_windows_exe import OriginalGameWindows
from test_at_spitfire_dispatch import Dispatch, GROUP, LOCAL, SINGLE


class Delivery(Dispatch):
    """沿用本机链与模拟设备，接入原应用虚表及其 13h、14h、17h 分派。"""

    def __init__(self):
        """席零是本机，空闲席为 -1。网络管理器使用原 BDEC50 返回的对象。"""
        super().__init__({})
        m = self.exe
        device = m.read(m.manager + 0x20)
        head = m.read(m.manager + 0x34)
        m.manager = m.call(0xBDEC50, 0)
        m.write(m.manager, *([-1] * 8), device, 0, 0)
        m.write(m.manager + 0x34, head, 0)
        self.module = module = 0x2100000
        m.cpu.mem_map(module, 0x200000)
        self.vtable = table = module + 0x110000
        m.cpu.mem_write(table, bytes(m.cpu.mem_read(0xD1CB34, 0xA0)))
        m.write(module, table)
        m.write(0x108C6E8, module)
        m.write(0x114F928, module)
        m.write(m.manager + 0x24, module)
        self.scene = module + 0x120000
        self.source, self.target, self.bolt, self.app, self.box = (
            self.scene + i * 0x3000 for i in range(1, 6)
        )
        m.write(module + 0x10A060, self.scene)
        self.registry = self.scene + 0x100
        m.write(self.scene + 0x90, self.registry, self.scene + 0x300)
        self.outgoing, self.delayed, self.steps, self.routed, self.wire = [], [], [], [], []
        self.hp, self.numbers, self.seeds, self.draws = [], [], [], []
        self.calls, self.effects, self.disabled, self.stubs = [], [], [], {}
        self.shutdown, self.detached, self.bullet_flags = [], [], []
        self.dispatch = False
        self.consumed_opcodes = (0x13, 0x14, 0x17)
        # 保持应用包明文，在私有映像中以空操作代替传输前后的变换、计时和日志。
        # 数值容器用测试对象上的原始标量，随机源每次返回同一测试值并记录调用者。
        for address, code in {
            0x92B770: 'c3', 0x92B510: 'c3', 0x947A30: 'c3', 0x9475E0: 'c3',
            0xBC3C70: 'c3', 0xBC3BF0: 'c20800', 0x92B830: 'b834120000c3',
            0x404350: '8b4424048b00890189c8c20400', 0x402180: '8b01c3',
            0x4020F0: 'c3', 0x438B60: 'd901c3', 0x46FF00: 'c3', 0x470250: 'c3',
            0x44FEB0: '8b442404c20400', 0x404590: '8b4424048b00890189c8c20400',
        }.items():
            m.cpu.mem_write(address, bytes.fromhex(code))
        self.install(table, 0x9C, 'c20800')
        for seat in range(8):
            m.write(0x129A048 + seat * 0x810 + 0x80C, 0x400)
        for address in (0xBE2280, 0xBE1E70):
            m.cpu.mem_write(address, bytes.fromhex('c21800'))
            self.watch(address)
        for address in (0xBDF380, 0x942550, 0x9425F8, 0x92B830, 0x4FB37E):
            self.watch(address)
        self.objects = table + 0x1000
        for slot, code in {
            0x25C: 'c20c00', 0x260: 'c20c00', 0x16C: '8b410cc3', 0x240: '8b4110c3',
            0x00: 'c20400', 0x168: 'c20400', 0x5C: 'c20400',
        }.items():
            self.install(self.objects, slot, code)
        for slot in (0x28, 0x2C, 0x40, 0x44, 0x64, 0x68, 0x174, 0x1D4):
            m.write(self.objects + slot, m.read(0xD60034 + slot))
        self.actors = {(0xF000, 1): self.source, (0x211, 2): self.target, (0xF000, 3): self.bolt}
        for (network, instance), obj in self.actors.items():
            m.write(obj, self.objects, 0, 0, self.scene, 2345)
            m.write(obj + 0xB4, 0x11 if obj == self.target else 0x21, network, instance)
            m.write(obj + 0x158, 1)
        self.register()
        m.write(0x10DC134, self.scene)
        for i, value in enumerate((14.5, -5, 20, 30, 40, 50)):
            m.cpu.mem_write(self.box + i * 8, struct.pack('<f', value))

    def register(self):
        """在原 51CC50 使用的场景向量中预置对象，保留按双标识扫描与移除。"""
        vec = self.scene + 0x500
        self.exe.write(vec, *self.actors.values())
        self.exe.write(self.registry + 0x10, vec, vec + len(self.actors) * 4)
        for offset in (0xAC, 0xD4):
            self.exe.write(self.registry + offset + 0x14, self.scene + 0x600)
            self.exe.write(self.registry + offset + 0x24, 1)

    def watch(self, address):
        """观察指定入口，不在每条指令上运行 Python 回调。"""
        self.exe.cpu.hook_add(UC_HOOK_CODE, self.observe, begin=address, end=address)

    def install(self, table, slot, code):
        """给外部对象虚方法准备独立的 thiscall 返回桩。"""
        m = self.exe
        address = table + 0x8000 + len(self.stubs) * 64
        m.write(table + slot, address)
        m.cpu.mem_write(address, bytes.fromhex(code))
        self.stubs[address] = (table, slot)
        self.watch(address)

    def observe(self, cpu, address, size, user):
        """记录应用写包与设备收到的单包或聚合包，停在网络设备入口。"""
        m = self.exe
        sp = cpu.reg_read(UC_X86_REG_ESP)
        self.steps.append(address)
        if address in (0xBDF380, 0xBE2280, 0xBE1E70):
            seat = m.read(sp + 12)
            body = bytes(cpu.mem_read(m.read(sp + 4), m.read(sp + 8)))
            if address == 0xBDF380:
                self.outgoing.append((seat, body))
            else:
                self.wire.append((address, seat, m.read(sp + 16), body))
        elif address == 0x942550:
            body = bytes(cpu.mem_read(m.read(sp + 8), m.read(sp + 12)))
            self.events.append((m.read(sp), body))
        elif address == 0x9425F8:
            opcode = cpu.reg_read(UC_X86_REG_EAX)
            self.routed.append(opcode)
            if not self.dispatch or opcode not in self.consumed_opcodes:
                cpu.reg_write(UC_X86_REG_EIP, 0x946AE0)
        elif address == m.read(self.vtable + 0x9C):
            self.delayed.append((m.read(sp + 4), m.read(sp + 8)))
        elif address == 0x92B830:
            self.draws.append((m.read(sp), m.read(sp + 4)))
        elif self.dispatch:
            self.on_hit(cpu, address, sp)

    def submit(self, kind, opcode, seat=-1, reliable=True):
        """由原 +8 和 +44 提交单字节标记，单独控制发送类型及可靠标志。"""
        m = self.exe
        m.call(0x93F710, self.module, opcode, kind)
        m.call(0x4559C0, self.module, 0xA5)
        m.call(0x93FD00, self.module, int(reliable), seat, 0, 3)

    def hit(self):
        """从 4FAF50 入口发送非 STUCK 的直接命中。"""
        self.exe.call(0x4FAF50, 0, self.source, self.target, self.box, 0, 0)

    def damage(self):
        """从 4BBE00 写入指定样本的伤害和目标现有生命。"""
        self.exe.call(0x4BBE00, 0, self.source, self.target, self.box, 100, 90, 1, 82, 3)

    def state_and_create(self):
        """用原状态与定点创建发送入口，两次提交同一待发状态以检查防重。"""
        m = self.exe
        m.write(self.scene, self.objects)
        self.install(self.objects, 0x708, 'b800f00000c3')
        self.install(self.objects, 0x34, '33c0c3')
        m.cpu.mem_write(0x51E7F0, bytes.fromhex('b801000000c3'))
        m.write(self.target + 0x484, 26)
        m.call(0x4FD040, self.target)
        m.call(0x4FD040, self.target)
        return m.call(0x4FA3A0, 0, self.target, 22005, 1, 100, 200, 20, 1, 0, 0, 0, 0, 0)

    def connect_hits(self, controlled=True):
        """将 13h 派发连到原附加表，以测试对象提供场景、属性和受击计算结果。"""
        self.dispatch = True
        m = self.exe
        table = self.objects
        group, entries = self.app + 0x200, self.app + 0x300
        m.write(self.target + 0x14, group)
        self.install(table, 0x3E8, '8b4114c3')
        for slot, value in ((0x98, 405), (0x9C, 247), (0xA0, 4), (0xF0, 86)):
            self.install(table, slot, 'b8' + struct.pack('<I', value).hex() + 'c3')
        for slot in (0x264, 0x268, 0x26C, 0x270, 0x274, 0x278, 0x410):
            self.install(table, slot, 'c20c00')
        self.install(table, 0x2B8, '33c0c3')
        self.install(table, 0x27C, 'c20c00')
        self.install(table, 0x280, 'c20800')
        self.install(table, 0x284, 'c20800')
        # +308 拒绝受击，借此区分 4FAF50 的两个检查开关。其他属性提供零额外闪避。
        self.install(table, 0x308, '33c0c20400')
        self.install(table, 0x1A8, '8d8100200000c3')
        self.install(table, 0x318, 'b832000000c3')
        self.install(table, 0x1C8, '33c0c3')
        self.install(table, 0x3EC, 'd9eec20400')
        appendage = self.vtable + 0x2000
        self.install(appendage, 0x68, '8b4118c3')
        self.install(appendage, 0x64, 'c20400')
        m.write(appendage + 0x24, m.read(0xDBF860))
        m.write(group + 4, entries, entries + 8)
        m.write(entries, 0, self.app)
        m.write(self.app, appendage, self.target, 100)
        m.write(self.app + 0x18, 1)
        m.write(self.app + 0x70, self.bolt, 0, 0, 2, -1, 100)
        m.write(self.source + 0x1D8, 22005)
        m.write(self.bolt + 0x1D8, 22279)
        m.write(self.target + 12, self.scene if controlled else self.scene + 4)
        m.write(self.target + 0x1F0C, 1)
        # +274 进入 4BBE00 后按 cdecl 回收八个参数，再按 thiscall 返回。
        m.cpu.mem_write(m.stop + 0x300, bytes.fromhex('83c420c20c00'))
        for address, code in (
            (0x4A5770, 'c3'), (0xC5BA03, 'c3'), (0x5532F0, 'c20c00'),
            (0xBC3B90, '8b01c3'), (0x46FF80, 'c20c00'), (0x54A190, 'c20800'),
            (0x441A70, '33c0c20400'), (0x43FBB0, '33c0c3'),
            (0x4F9880, '33c0c3'), (0x4FF260, 'c3'),
        ):
            m.cpu.mem_write(address, bytes.fromhex(code))
        for address in (0x51CC50, 0xC5BA03, 0x46FF80, 0x946CF0, 0x5D3170, 0x4FAF50,
                        0x4BBE00, 0x94464D, 0x4A5770, 0x609D20, 0x4A5DD0, 0x51DAA0):
            self.watch(address)

    def connect_bullet(self, power=25, local=True):
        """把攻击源换成普通枪弹虚表的命中与销毁入口，不替换贯穿和注销判断。"""
        m = self.exe
        for slot, code in (
            (0x32C, '33c0c20800'), (0x368, '8d8134050000c20800'),
            (0x94, '8b4424048b848100010000c20400'), (0x1B0, 'c20400'), (0x290, 'c20400'),
        ):
            self.install(self.objects, slot, code)
        m.cpu.mem_write(0x4498C0, b'\xc3')  # 命中声音入口
        m.cpu.mem_write(0x4C44B0, bytes.fromhex('8b01c3'))  # 目标贯穿抗性
        table = self.vtable + 0x3800
        m.cpu.mem_write(table, bytes(m.cpu.mem_read(self.objects, 0x800)))
        m.write(self.source, table)
        for slot in (0x198, 0x2C0, 0x35C, 0x268, 0x26C, 0x170, 0x2EC, 0x2F4):
            entry = m.read(0xD60034 + slot)
            m.write(table + slot, entry)
            self.watch(entry)
        for address in (0x4F97C0, 0x4AA6D0, 0x4F9350):
            self.watch(address)
        m.write(self.source + 12, self.scene if local else self.scene + 4)
        m.write(self.source + 0x100, 112, 200, 81)
        m.write(self.source + 0x49C, 0x0101)
        m.write(self.source + 0x514, 1)
        m.write(self.source + 0x530, power)
        m.write(self.target + 0x534, 10)

    def second_target(self):
        """为多受体接触添加同属性、不同实例号且没有 EMP 附加的对象。"""
        m = self.exe
        other = self.module + 0x160000
        m.cpu.mem_write(other, bytes(m.cpu.mem_read(self.target, 0x2600)))
        m.write(other + 0xBC, 4)
        m.write(other + 0x14, self.app + 0x500)
        self.actors[0x211, 4] = other
        self.register()
        return other

    def on_hit(self, cpu, address, sp):
        """保留原回调次序、附加触发和 14h 受体控制分支，记录飘字及后续回调。"""
        m = self.exe
        who = cpu.reg_read(UC_X86_REG_ECX)
        if address == 0x4A5770:
            self.numbers.append(tuple(m.read(sp + 4 * i) for i in range(1, 7)))
        elif address == 0x94464D:
            self.seeds.append(cpu.reg_read(UC_X86_REG_EAX))
        elif address == 0x609D20:
            self.disabled.append((who, m.read(sp + 4)))
        elif address == 0x4A5DD0:
            self.shutdown.append((who, m.read(sp + 4)))
        elif address == 0x679B30:
            self.bullet_flags.append(tuple(m.read(who + n) & 255 for n in (0x1BC, 0x158, 0x49C, 0x49D)))
        elif address == 0xC5BA03:
            obj = m.read(sp + 4)
            if m.read(sp + 16) == 0xFE21D0 and obj != self.bolt:
                obj = 0
            cpu.reg_write(UC_X86_REG_EAX, obj)
        elif address == 0x46FF80:
            for i in range(6):
                value = m.read(sp + 4 * (i + 1)) if i < 3 else 0
                cpu.mem_write(who + 8 * i, struct.pack('<f', value))
        elif address in self.stubs:
            _, slot = self.stubs[address]
            if slot == 0x410:
                self.hp.append((who, m.read(sp + 4), m.read(sp + 8), m.read(sp + 12)))
            if slot == 0x168:
                self.detached.append((who, m.read(sp + 4)))
            if 0x25C <= slot <= 0x278:
                self.calls.append((slot, who, m.read(sp + 4)))
            if 0x27C <= slot <= 0x284:
                self.effects.append((slot, who))
            if slot == 0x274 and m.read(who + 12) == self.scene and not (m.read(sp + 12) & 0xFF):
                m.write(sp - 36, m.stop + 0x300, m.read(sp + 4), who, m.read(sp + 8), 100, 90, 1, 82, 3)
                cpu.reg_write(UC_X86_REG_ESP, sp - 36)
                cpu.reg_write(UC_X86_REG_EIP, 0x4BBE00)

    def device_chains(self, singles, groups, disabled=()):
        """恢复两处原设备入口，直接装入各席的消息链，保留原弹出、遍历及复制。"""
        m = self.exe
        self.inputs.clear()
        for address in (0xBE19A0, 0xBE1A90):
            # 撤销 Dispatch 为模拟输入覆写的三个字节，以下仍用原函数。
            m.cpu.mem_write(address, bytes.fromhex('558bec'))
        device = m.read(m.manager + 0x20)
        table, release = m.stop + 0x70, m.stop + 0x80
        m.cpu.mem_write(release, bytes.fromhex('c20400'))
        m.write(table, release)
        m.write(0xD01264, release, release)  # 系统锁
        packet = self.module + 0x140000
        for seat in singles.keys() | groups.keys():
            link = self.module + 0x130000 + seat * 0x1000
            m.write(device + 0x7FC + seat * 4, link)
            m.cpu.mem_write(device + 0x81C + seat, bytes([seat not in disabled]))
            for offset, channel in ((0xAC, singles), (0x3C, groups)):
                packets = channel.get(seat, ())
                head = link + offset * 8
                m.write(link + offset + 0x20, head, len(packets))
                m.write(head, head, head)
                for body in packets:
                    m.write(packet, table)
                    m.cpu.mem_write(packet + 4, body)
                    m.write(packet + 0x804, len(body))
                    m.write(packet + 0x814, seat)
                    tail = m.read(head + 4)
                    node = tail + 16
                    m.write(node, head, tail, packet)
                    m.write(tail, node)
                    m.write(head + 4, node)
                    packet += 0x900


class SilverDelivery(Delivery):
    """普通弹、银弹临时物件与接收方共用一条原始应用链。"""

    def __init__(self, power=25, actor=True, local=True, controlled=True):
        """设置银弹后预留 42006 工厂结果，等原 15h 登记入口才对场景可见。"""
        super().__init__()
        self.connect_hits(controlled)
        self.consumed_opcodes = (*self.consumed_opcodes, 0x15)
        self.connect_bullet(power, local)
        self.created, self.registered, self.tails = [], [], []
        m = self.exe
        self.temporary = self.module + 0x170000
        self.character = self.module + 0x180000
        m.write(self.scene, self.objects)
        m.write(0x108C668, self.module + 0x190000)
        m.write(0xFC5CAC, 0x100, self.module + 0x191000, 0)
        m.write(self.source + 0x890, 30, 0, 123, 0)
        m.write(self.source + 0xC8, self.source + 0x1800)
        m.write(self.source + 0x528, self.character if actor else 0)
        table = m.read(self.source)
        for slot in (0xCC, 0x2B4, 0x34):
            m.write(table + slot, m.read(0xD60034 + slot))
        for slot in (0x2B4, 0x34):
            m.write(self.objects + slot, m.read(0xDF2844 + slot))
        self.install(self.objects, 0x708, 'b800f00000c3')
        self.install(self.objects, 0x308, 'b801000000c20400')
        m.write(self.character, self.objects)
        m.write(self.character + 0xB4, 0x111, 0x111, 5)
        m.write(self.character + 0x158, 1)
        m.write(self.character + 12, self.scene if local else self.scene + 4)
        self.actors[0x111, 5] = self.character
        self.register()
        child = self.vtable + 0x4900
        m.cpu.mem_write(child, bytes(m.cpu.mem_read(table, 0x800)))
        for slot in (0x268, 0x26C, 0x374, 0x110):
            m.write(child + slot, m.read(0xD56F7C + slot))
        for slot, code in (
            (0x364, '8b442404898128050000c20400'), (0x4C, '8b81c8000000c3'),
            (0xC8, 'c20400'), (0x8C, 'c20c00'), (0x1A4, 'c20400'),
        ):
            self.install(child, slot, code)
        m.write(self.temporary, child)
        m.write(self.temporary + 0xB4, 0x21)
        m.write(self.temporary + 0xC8, self.temporary + 0x1800)
        m.write(self.temporary + 0x158, 1)
        m.write(self.temporary + 12, self.scene if local else self.scene + 4)
        for address, code in (
            (0x470BD0, '33c0c20400'), (0x51E7F0, 'b806000000c3'),
            (0x441AC0, 'b8' + struct.pack('<I', self.registry).hex() + 'c20800'),
            (0x610710, 'c3'), (0x51F090, 'c21c00'), (0x522C60, 'c20400'),
            (0x521B70, 'c20400'), (0x641900, 'c20400'), (0x44ADB0, 'c3'),
            (0xC487F8, 'b8' + struct.pack('<I', self.module + 0x192000).hex() + 'c3'),
        ):
            m.cpu.mem_write(address, bytes.fromhex(code))
        for address in (0x6769D0, 0x6BE920, 0x43EE00, 0x4FA3A0, 0x944CEC, 0x610710, 0x51F090,
                        0x94500B, 0x6BE9D0, 0x641900, 0x6BEAA7, 0x6BEACC, 0x6BEE7A, 0x6BE880):
            self.watch(address)

    def on_hit(self, cpu, address, sp):
        """在构造和登记边界提供物件，记录 13h 提交后的尾部读取位置。"""
        m = self.exe
        if address == 0x610710:
            index, value = m.read(sp + 4), m.read(sp + 8)
            self.created.append((index, value))
            m.write(self.temporary + 0x1D8, index)
            cpu.reg_write(UC_X86_REG_EAX, self.temporary)
        elif address == 0x51F090:
            network, instance, obj = (m.read(sp + i) for i in (8, 12, 16))
            self.registered.append((network, instance, obj, m.read(obj + 0x528)))
            m.write(obj + 0xB8, network, instance)
            m.write(obj + 0xD4, self.registry)
            end = m.read(self.registry + 0x14)
            m.write(end, obj)
            m.write(self.registry + 0x14, end + 4)
        elif address == 0x641900:
            data = cpu.reg_read(UC_X86_REG_ECX)
            box = m.read(sp + 4)
            for i, value in enumerate(struct.unpack('<6h', cpu.mem_read(data + 4, 12))):
                cpu.mem_write(box + i * 8, struct.pack('<f', value))
        elif address == 0x6BEACC:
            # 此处已越过 6BEAA7 的提交调用。跳过 ATK 数值的安装，仅保留 +1A4 调用位置。
            size = m.read(0xFC5CBC)
            self.tails.append((size, bytes(cpu.mem_read(m.read(0xFC5CB8) + size, 3))))
            cpu.reg_write(UC_X86_REG_EIP, 0x6BEE6F)
        else:
            super().on_hit(cpu, address, sp)


def app_identity(body):
    """以操作码和实例号区分同一轮中的原弹、雷击和银弹。15h 读取第一组创建者。"""
    return body[1], struct.unpack_from('<H', body, 10 if body[1] == 0x15 else 9)[0]


def aggregate(*bodies):
    """设备中的聚合正文由多段 WORD 长度和独立应用消息组成。"""
    return b''.join(struct.pack('<H', len(body)) + body for body in bodies)


class DispatchOrigins(unittest.TestCase):
    """以原指令核对发送类型、控制端、链上追加、远端优先级和回调时序。"""

    def test_native_callers(self):
        """固定应用虚表、跳转表、关键调用点以及同一操作码使用多种发送类型的实例。"""
        m = OriginalGameWindows()
        for slot, entry in ((4, 0x942550), (8, 0x93F710), (0x44, 0x93FD00), (0x9C, 0x940E80)):
            self.assertEqual(m.read(0xD1CB34 + slot), entry)
        for opcode, entry in ((5, 0x942C54), (0x13, 0x944433), (0x14, 0x94485F),
                              (0x15, 0x944CEC), (0x17, 0x9459A1)):
            self.assertEqual(m.read(0x946AF4 + 4 * opcode), entry)
        for address, callee in (
            (0x4C1B5C, 0x4A8E70), (0x4C1E0E, 0x4BBE00), (0x6C5CFE, 0x4BBE00),
            (0x7FD125, 0x4BBE00), (0x4FB35C, 0x92B830), (0x944683, 0x51CC50),
            (0x9446B5, 0x51CC50), (0x9447B5, 0x946CF0), (0x9447F1, 0x946C70),
            (0x944B2E, 0x4A8E70), (0x944BCC, 0x4A5770), (0x9459E5, 0x51CC50),
            (0x941493, 0xBDED50), (0xBE1A11, 0xBE4700), (0xBE1AFE, 0xBE4AE0),
        ):
            self.assertEqual(bytes(m.cpu.mem_read(address, 5)),
                             b'\xe8' + struct.pack('<i', callee - address - 5))
        for kind, writers in (
            (0, ((0x23, 0x52CC47), (0x2F, 0x4E1734))),
            (1, ((4, 0x5228ED), (7, 0x500685), (0x0C, 0x4BE198), (0x0D, 0x4BECC9),
                 (0x0E, 0x4BFB20), (0x20, 0x500867), (0x2F, 0x4E10FB), (0x33, 0xAFD5F9))),
            (2, ((5, 0x4FD083), (6, 0x4D07BB), (0x13, 0x4FB215), (0x14, 0x4BBE10),
                 (0x15, 0x4FA424), (0x15, 0x4FA719), (0x16, 0x4FAC9C), (0x17, 0x4A5E05),
                 (0x18, 0x4C6BC8), (0x19, 0x4EEFE2), (0x1A, 0x4F8E5B), (0x23, 0x52CD72),
                 (0x2E, 0x4F8456), (0x33, 0xAFD497), (0x36, 0x4F83BF), (0x39, 0x4F860B))),
        ):
            for opcode, address in writers:
                with self.subTest(address=hex(address)):
                    self.assertIn(struct.pack('<I', 0x108C6E8), bytes(m.cpu.mem_read(address - 17, 17)))
                    code = bytes(m.cpu.mem_read(address, 7))
                    self.assertEqual(code[:5], bytes([0x6A, kind, 0x6A, opcode, 0xFF]))
                    self.assertIn(code[5], range(0x50, 0x58))
                    self.assertEqual(code[6], 8)

    def test_send_type_and_connection(self):
        """同一操作码由发送类型决定回送范围，可靠位、席状态和延后入口分别检查。"""
        q = Delivery()
        m = q.exe
        m.write(m.manager + 3 * 4, 3)
        m.write(m.manager + 7 * 4, 7)
        for reliable in (True, False):
            for kind, seat, expected in (
                (0, 0, [0]), (0, 3, [3]), (1, -1, [3, 7]), (2, -1, [0, 3, 7]),
            ):
                q.outgoing.clear()
                q.submit(kind, 0x23, seat, reliable)
                self.assertEqual([s for s, _ in q.outgoing], expected)
                self.assertTrue(all(b[:3] == bytes([kind, 0x23, 0]) for _, b in q.outgoing))
        self.assertFalse(q.routed)
        self.assertEqual(q.pump()[1], 0)
        self.assertEqual(q.routed, [0x23] * 4)
        for state, expected in ((1, []), (3, [0, 7]), (0, [0, 3, 7])):
            m.write(q.module + 0x10A0C8 + 3 * 4, state)
            q.outgoing.clear()
            q.submit(2, 5)
            self.assertEqual([s for s, _ in q.outgoing], expected)
        m.write(q.module + 0x10A064, 1)
        q.outgoing.clear()
        q.submit(1, 4, reliable=False)
        q.submit(2, 5)
        q.submit(0, 0x23, 3)
        q.submit(0, 0x23, 0)
        self.assertEqual(q.delayed, [(0, 0xFFFFFFFF), (1, 0xFFFFFFFF), (1, 3)])
        self.assertEqual([(s, b[1]) for s, b in q.outgoing], [(0, 5), (0, 0x23)])

    def test_state_create_hit_remove(self):
        """同轮初始四条，伤害和雷击共享追加的两次机会，下一轮才显示雷击伤害。"""
        q = Delivery()
        q.connect_hits()
        m = q.exe
        self.assertEqual(q.state_and_create(), 1)
        q.hit()
        m.call(0x4A5DD0, q.source, 0)
        m.call(0x4A5DD0, q.source, 0)
        self.assertEqual(q.routed, [])
        self.assertEqual(q.disabled, [])
        self.assertEqual(q.seeds, [])
        self.assertEqual(q.draws, [(0x4FB361, 0)])
        self.assertEqual(q.calls, [(0x25C, q.source, q.target), (0x260, q.target, q.source)])
        self.assertEqual([b[1] for _, b in q.outgoing], [5, 0x15, 0x13, 0x17])
        self.assertEqual(m.cpu.mem_read(q.source + 0x1BC, 1), b'\x01')
        # 4FA3B3 已经拒绝以待注销物件为直接创建者，现有身份仍可接收在途命中。
        self.assertEqual(m.call(0x4FA3A0, 0, q.source, 22005, 1, 100, 200, 20, 1, 0, 0, 0, 0, 0), 0xFFFF)
        self.assertEqual(len(q.outgoing), 4)
        events, remaining = q.pump()
        self.assertEqual(remaining, 1)
        self.assertEqual(q.routed, [5, 0x15, 0x13, 0x17, 0x14, 0x13])
        self.assertEqual(events, tuple((LOCAL, body) for _, body in q.outgoing[:-1]))
        self.assertTrue(all(body[0] == 2 for _, body in q.outgoing))
        self.assertEqual(q.disabled, [(q.source, 0)])
        self.assertEqual(q.seeds, [3006308132, 2280140454])
        self.assertLess(q.steps.index(0x94464D), q.steps.index(0x51CC50))
        self.assertLess(q.steps.index(0x4BBE00), q.steps.index(0x946CF0))
        self.assertLess(q.steps.index(0x946CF0), q.steps.index(0x5D3170))
        self.assertEqual(q.draws, [(0x4FB361, 0), (0x4FB1B4, 0), (0x4FB361, 0),
                                   (0x944B7C, 0), (0x944BAB, 0)])
        expected = []
        for source in (q.source, q.bolt):
            for attack, defend in ((0x25C, 0x260), (0x264, 0x270), (0x268, 0x274), (0x26C, 0x278)):
                expected.extend([(attack, source, q.target), (defend, q.target, source)])
        self.assertEqual(q.calls, expected)
        self.assertEqual(m.read(q.app + 0x78), 1)
        self.assertEqual(m.read(q.app + 0x80), 100)
        self.assertEqual(q.numbers, [(q.target, 19, 247, 85, 100, 16)])
        self.assertEqual(q.effects, [(0x284, q.target), (0x27C, q.source), (0x280, q.source)])
        self.assertEqual(m.read(q.target + 0x1F10), 90)
        self.assertEqual(q.hp, [])
        self.assertEqual(q.pump(), (((LOCAL, q.outgoing[-1][1]),), 0))
        self.assertEqual(q.routed[-1], 0x14)
        self.assertEqual(q.numbers[-1], (q.target, 395, 247, 87, 100, 16))
        self.assertEqual(len(q.numbers), 2)
        self.assertEqual(q.effects[3:], [(0x284, q.target), (0x27C, q.bolt), (0x280, q.bolt)])
        self.assertEqual(m.read(q.target + 0x1F10), 180)
        self.assertEqual(q.hp, [])

    def test_stuck_before_seed(self):
        """资格检查拒绝时不抽取随机数。强制 STUCK 样本仍发 13h 并执行六次接触通知。"""
        q = Delivery()
        q.connect_hits()
        m = q.exe
        m.cpu.mem_write(q.source + 0x2000 + 0x108, struct.pack('<f', 100))
        m.call(0x4FAF50, 0, q.source, q.target, q.box, 1, 1)
        self.assertEqual(q.draws, [])
        self.assertEqual(q.outgoing, [])
        m.call(0x4FAF50, 0, q.source, q.target, q.box, 0, 1)
        self.assertEqual(q.draws, [(0x4FB1B4, 0), (0x4FB361, 0)])
        self.assertEqual(q.outgoing[-1][1][-3:], struct.pack('<BH', 1, 0x1234))
        self.assertEqual(q.pump()[1], 0)
        self.assertEqual(q.routed, [0x13])
        self.assertEqual(len(q.calls), 8)
        self.assertEqual(q.seeds, [3006308132])
        self.assertEqual(m.read(q.app + 0x78), 0)
        self.assertEqual(q.numbers, [])

    def test_same_tick_two_hits(self):
        """同一时刻两次接触仅触发一次附加，第二次普通报告和追加报告都跨轮。"""
        q = Delivery()
        q.connect_hits()
        q.hit()
        q.hit()
        self.assertEqual(q.pump()[1], 2)
        self.assertEqual(q.routed, [0x13, 0x13, 0x14, 0x13])
        self.assertEqual(q.exe.read(q.app + 0x78), 1)
        self.assertEqual(q.pump()[1], 0)
        self.assertEqual(q.routed[-2:], [0x14, 0x14])
        self.assertEqual([int.from_bytes(body[9:11], 'little') for _, body in q.events], [1, 3])

    def test_silver_temporary_creation(self):
        """普通弹收件发 15h，银弹直击在 15h 收件内提交，排在受体附加雷击之后。"""
        main, report = (0x13, 1), (0x14, 1)
        bolt, thunder = (0x13, 3), (0x14, 3)
        shot, damage, end = (0x13, 6), (0x14, 6), (0x17, 6)
        for actor, power in ((True, 25), (False, 25), (True, 100)):
            with self.subTest(actor=actor, power=power):
                q = SilverDelivery(power, actor)
                q.hit()
                m = q.exe
                self.assertEqual(m.read(m.read(0xDF2840) + 12), 0xFCD95C)
                self.assertEqual(m.read(0xDF2844 + 0x2B4), 0x7A7E30)
                self.assertEqual(m.read(0xD60034 + 0x2B4), 0x43EE00)
                self.assertEqual(m.read(0xD60034 + 0x198), 0x43ED20)
                birth = (0x15, 5 if actor else 1)
                if power == 25:
                    rounds = (([main, birth, (0x17, 1)], 3),
                              ([report, bolt, shot, thunder, end], 1), ([damage], 0))
                else:
                    rounds = (([main, birth, report], 2),
                              ([bolt, shot, thunder, end], 1), ([damage], 0))
                for i, (expected, left) in enumerate(rounds):
                    events, remaining = q.pump()
                    self.assertEqual([app_identity(body) for _, body in events], expected)
                    self.assertEqual(remaining, left)
                    if i == 0:
                        self.assertEqual([app_identity(body) for _, body in q.outgoing[-2:]], [bolt, shot])
                        order = [0x679B30, 0x6769D0, 0x6BE920, 0x43EE00, 0x4FA3A0, 0x4F97C0,
                                 0x4BBE00, 0x5D3170, 0x944CEC, 0x610710, 0x51F090, 0x94500B,
                                 0x6BE9D0, 0x641900, 0x6BEAA7, 0x6BEACC, 0x6BEE7A]
                        actual = [q.steps.index(entry) for entry in order]
                        self.assertEqual(actual, sorted(actual))
                        inside = q.steps[q.steps.index(0x6BEAA7):q.steps.index(0x6BEACC)]
                        self.assertIn(0x4FAF50, inside)
                        self.assertIn(0xBDF380, inside)
                    m.call(0x51DE10, q.registry)
                self.assertEqual(q.created, [(42006, 0)])
                creator = q.character if actor else q.source
                self.assertEqual(q.registered, [(0xF000, 6, q.temporary, creator)])
                self.assertEqual(q.tails, [(18, bytes.fromhex('017b00'))])
                self.assertEqual(q.draws[:8], [(pc, 0) for pc in (
                    0x4FB361, 0x679C92, 0x679CBF, 0x4F9840, 0x4FB1B4, 0x4FB361, 0x4FB1B4, 0x4FB361,
                )])
                self.assertEqual(q.steps.count(0x6BE880), 1)
                self.assertEqual(m.read(q.app + 0x78), 1)
                self.assertEqual(len(q.numbers), 3)

    def test_silver_target_permission(self):
        """受体 +308 拒绝临时命中时已创建 42006，6BEAA7 不会无条件产生 13h。"""
        q = SilverDelivery()
        q.install(q.objects, 0x308, '33c0c20400')
        q.hit()
        self.assertEqual(q.pump()[1], 2)
        self.assertEqual(q.created, [(42006, 0)])
        self.assertEqual(q.steps.count(0x6BEAA7), 1)
        self.assertEqual([app_identity(body) for _, body in q.outgoing],
                         [(0x13, 1), (0x15, 5), (0x17, 1), (0x14, 1), (0x13, 3)])

    def test_silver_two_clients(self):
        """隔离的两份映像在设备边界移交聚合包，核对枪弹与受体异席时各自的提交顺序。"""
        owner = SilverDelivery(local=True, controlled=False)
        target = SilverDelivery(local=False, controlled=True)
        owner.exe.write(owner.exe.manager + 4, 1)
        target.exe.write(target.exe.manager, 0)
        target.exe.write(target.exe.read(target.exe.manager + 0x20) + 0x830, 1)
        target.hit()
        main, report, bolt, thunder = (0x13, 1), (0x14, 1), (0x13, 3), (0x14, 3)
        birth, remove, shot, end, damage = (0x15, 5), (0x17, 1), (0x13, 6), (0x17, 6), (0x14, 6)
        for q, expected, left in (
            (target, [main, report, bolt], 1),
            (owner, [main, report, bolt, thunder], 2),
            (owner, [birth, remove, shot, end], 0),
            (target, [thunder, birth, remove, shot, end], 1),
            (target, [damage], 0),
            (owner, [damage], 0),
        ):
            events, remaining = q.pump()
            self.assertEqual([app_identity(body) for _, body in events], expected)
            self.assertEqual(remaining, left)
            q.exe.call(0x51DE10, q.registry)
            q.exe.call(0xBDEEA0, q.exe.manager)
            for address, destination, source, group in q.wire:
                self.assertEqual((address, destination, source), (0xBE1E70, int(q is owner), int(q is target)))
                other = target if q is owner else owner
                other.inputs[0xBE1A90].append(group)
            q.wire.clear()
        self.assertEqual([app_identity(b) for seat, b in owner.outgoing if seat == 1],
                         [birth, remove, shot, end])
        self.assertEqual([app_identity(b) for seat, b in target.outgoing if seat == 0],
                         [main, report, bolt, thunder, damage])
        self.assertEqual(owner.steps.count(0x6BEAA7), 1)
        self.assertNotIn(0x6BEAA7, target.steps)
        self.assertEqual(owner.numbers, target.numbers)
        self.assertEqual(len(owner.numbers), 3)
        self.assertEqual(target.hp, [])
        self.assertEqual(owner.hp[-1], (owner.target, 2345, 0, 1))

    def test_gun_bullet_piercing_and_removal(self):
        """原 +268 在受体 +274 前请求 17h。停弹与继续贯穿使用相同随机数。"""
        for power, stop in ((25, True), (100, False)):
            with self.subTest(power=power):
                q = Delivery()
                q.connect_hits()
                q.connect_bullet(power)
                m = q.exe
                q.hit()
                self.assertEqual(q.pump()[1], 1)
                self.assertEqual(q.routed, [0x13, 0x17, 0x14] if stop else [0x13, 0x14, 0x13])
                self.assertEqual(q.draws[:4], [(0x4FB361, 0), (0x4F9840, 0),
                                              (0x4FB1B4, 0), (0x4FB361, 0)])
                self.assertEqual(q.shutdown, [(q.source, 0)] if stop else [])
                self.assertEqual(q.disabled, q.shutdown)
                order = [0x679B30, 0x4AA6D0, 0x4F9350, 0x4F97C0]
                if stop:
                    order += [0x4ABA40, 0x4A5DD0, 0x43E480, 0x43E4A0]
                order += [0x4BBE00, 0x676480, 0x946CF0, 0x5D3170]
                observed = [q.steps.index(entry) for entry in order]
                self.assertEqual(observed, sorted(observed))
                self.assertEqual(m.call(0x51CC50, q.registry, 0xF000, 1), q.source)
                self.assertEqual(m.read(q.source + 0x158) & 255, int(not stop))
                self.assertEqual(q.effects, [(0x284, q.target), (0x27C, q.source), (0x280, q.source)])
                m.call(0x51DE10, q.registry)
                self.assertEqual(m.call(0x51CC50, q.registry, 0xF000, 1), 0 if stop else q.source)
                self.assertEqual(q.pump()[1], 0)
                self.assertEqual([body[1] for _, body in q.events], [0x13, 0x14] if stop else [0x14])
                self.assertEqual(len(q.numbers), 2)

    def test_gun_bullet_two_prepared_targets(self):
        """第一份命中关闭攻击与受击开关，第二份已提交的 13h 仍贯穿判定但不重复投递 17h。"""
        q = Delivery()
        q.connect_hits()
        q.connect_bullet()
        m = q.exe
        other = q.second_target()
        q.hit()
        m.call(0x4FAF50, 0, q.source, other, q.box, 0, 0)
        self.assertEqual(q.pump()[1], 2)
        self.assertEqual(q.routed, [0x13, 0x13, 0x17, 0x14])
        self.assertEqual(q.bullet_flags, [(0, 1, 1, 1), (1, 1, 0, 0)])
        self.assertEqual(q.steps.count(0x4F97C0), 2)
        self.assertEqual(q.shutdown, [(q.source, 0)] * 2)
        self.assertEqual(q.disabled, [(q.source, 0)])
        self.assertEqual([body[1] for _, body in q.outgoing], [0x13, 0x13, 0x17, 0x14, 0x13, 0x14])
        self.assertEqual(q.detached, [])
        m.call(0x51DE10, q.registry)
        self.assertEqual(q.detached, [(who, q.source) for who in (q.source, q.target, q.bolt, other)])
        self.assertEqual(q.pump()[1], 0)
        self.assertEqual(q.routed[4:], [0x13, 0x14, 0x14])
        self.assertEqual([args[0] for args in q.numbers], [q.target, other, q.target])
        self.assertEqual(q.effects[3:5], [(0x284, other), (0x284, q.target)])

    def test_gun_bullet_network_after_17(self):
        """同包内 17h 后的 13h 能查询已关闭的弹体。场景清理后再到同一 13h 才查找失败。"""
        sender = Delivery()
        sender.hit()
        sender.exe.call(0x4A5DD0, sender.source, 0)
        hit, remove = [body for _, body in sender.outgoing]
        q = Delivery()
        q.connect_hits(controlled=False)
        q.connect_bullet(local=False)
        q.inputs[0xBE1A90].append(aggregate(remove, hit))
        self.assertEqual(q.pump()[1], 0)
        self.assertEqual(q.routed, [0x17, 0x13])
        self.assertEqual(q.bullet_flags, [(0, 0, 1, 1)])
        self.assertEqual(q.steps.count(0x676480), 1)
        self.assertNotIn(0x4F97C0, q.steps)
        self.assertEqual(q.outgoing, [])
        q.exe.call(0x51DE10, q.registry)
        q.inputs[0xBE1A90].append(aggregate(hit))
        self.assertEqual(q.pump()[1], 0)
        self.assertEqual(q.routed, [0x17, 0x13, 0x13])
        self.assertEqual(q.steps.count(0x679B30), 1)
        self.assertEqual(q.seeds, [3006308132] * 2)

    def test_gun_bullet_split_authority(self):
        """枪弹控制席和受体控制席不同，各自只提交有权生成的消息。"""
        sender = Delivery()
        sender.hit()
        for controls_bullet in (True, False):
            q = Delivery()
            q.connect_hits(controlled=not controls_bullet)
            q.connect_bullet(local=controls_bullet)
            q.inputs[0xBE19A0].append(sender.outgoing[0][1])
            expected = [0x17] if controls_bullet else [0x14, 0x13]
            self.assertEqual(q.pump()[1], len(expected))
            self.assertEqual([body[1] for _, body in q.outgoing], expected)
            self.assertEqual(q.steps.count(0x4F97C0), int(controls_bullet))
            self.assertEqual(q.exe.read(q.app + 0x78), 1)

    def test_gun_bullet_stuck(self):
        """普通弹 STUCK 仍执行 +268，零贯穿不抽样并提交 17h，不触发附加雷击。"""
        q = Delivery()
        q.connect_hits()
        q.connect_bullet(power=0)
        m = q.exe
        m.cpu.mem_write(q.source + 0x2000 + 0x108, struct.pack('<f', 100))
        m.call(0x4FAF50, 0, q.source, q.target, q.box, 0, 1)
        self.assertEqual(q.pump()[1], 0)
        self.assertEqual(q.routed, [0x13, 0x17])
        self.assertEqual(q.steps.count(0x4F97C0), 1)
        self.assertEqual(q.draws, [(0x4FB1B4, 0), (0x4FB361, 0)])
        self.assertEqual(q.shutdown, [(q.source, 0)])
        self.assertEqual(m.read(q.app + 0x78), 0)

    def test_receiver_control_and_lookup(self):
        """非控制席只推进附加计时和次数。源失效时仍可应用 14h，受体失效时停止。"""
        q = Delivery()
        q.connect_hits(controlled=False)
        q.hit()
        self.assertEqual(q.pump()[1], 0)
        self.assertEqual(q.routed, [0x13])
        self.assertEqual(q.exe.read(q.app + 0x78), 1)
        self.assertEqual(q.exe.read(q.app + 0x80), 100)
        self.assertEqual(q.numbers, [])
        q.damage()
        self.assertEqual(q.hp, [])
        self.assertEqual(q.pump()[1], 0)
        self.assertEqual(q.hp, [(q.target, 2345, q.source, 1)])
        self.assertEqual(len(q.numbers), 1)
        for key in ((0xF000, 1), (0x211, 2)):
            q.hit()
            q.damage()
            before = len(q.calls)
            q.actors.pop(key)
            q.register()
            self.assertEqual(q.pump()[1], 0)
            self.assertEqual(len(q.calls), before)
            self.assertEqual(len(q.numbers), 2)
            self.assertEqual(len(q.hp), 2)
            self.assertEqual(q.hp[-1], (q.target, 2345, 0, 1))
        self.assertEqual(q.seeds, [3006308132] * 3)

    def test_device_priority_and_return_to_local(self):
        """真实设备链逐席弹出，单包在聚合之前，网络回调产生的两条本机消息留给下一轮。"""
        sender = Delivery()
        sender.hit()
        hit = sender.outgoing[-1][1]
        for opcode in (5, 0x15, 0x18, 0x19, 0x1A, 0x39):
            sender.submit(2, opcode)
        a, b, c, d, e, f = [body for _, body in sender.outgoing[1:]]
        for single in (True, False):
            with self.subTest(single=single):
                q = Delivery()
                q.connect_hits()
                q.submit(2, 0x19)
                local = q.outgoing[-1][1]
                q.device_chains(
                    {7: [c], 2: [hit if single else a, b], 1: [f]},
                    {5: [aggregate(f)], 3: [aggregate(d, e), aggregate(a if single else hit)]},
                    disabled=(1,),
                )
                events, remaining = q.pump()
                self.assertEqual(events, (
                    (LOCAL, local), (SINGLE, hit if single else a), (SINGLE, b), (SINGLE, c),
                    (GROUP, d), (GROUP, e), (GROUP, a if single else hit), (GROUP, f),
                ))
                self.assertEqual(remaining, 2)
                self.assertEqual(q.numbers, [])
                self.assertEqual(q.pump()[1], 0)
                self.assertEqual(q.routed[-3:], [0x14, 0x13, 0x14])
                self.assertTrue(all(entry == LOCAL for entry, _ in q.events))
                self.assertEqual(len(q.numbers), 2)

    def test_two_isolated_clients(self):
        """两份独立映像间传递原聚合正文，核对控制席与观察席的 13h、14h 顺序。"""
        owner, observer = Delivery(), Delivery()
        owner.connect_hits()
        observer.connect_hits(controlled=False)
        owner.exe.write(owner.exe.manager + 4, 1)
        observer.exe.write(observer.exe.manager, 0)
        observer.exe.write(observer.exe.read(observer.exe.manager + 0x20) + 0x830, 1)
        owner.hit()
        owner.submit(1, 4, reliable=False)
        self.assertEqual(owner.pump()[1], 1)
        self.assertEqual(owner.routed, [0x13, 0x14, 0x13])
        self.assertEqual(len(owner.wire), 1)
        owner.exe.call(0xBDEEA0, owner.exe.manager)
        self.assertEqual(len(owner.wire), 2)
        (_, _, _, single), (_, _, _, group) = owner.wire
        self.assertEqual([row[:3] for row in owner.wire], [(0xBE2280, 1, 0), (0xBE1E70, 1, 0)])
        reports = [body for seat, body in owner.outgoing if seat == 1 and body[0] == 2]
        self.assertEqual([body[1] for body in reports], [0x13, 0x14, 0x13, 0x14])
        self.assertEqual(group, aggregate(*reports))
        observer.device_chains({0: [single]}, {0: [group]})
        self.assertEqual(observer.pump()[1], 0)
        self.assertEqual(observer.routed, [4, 0x13, 0x14, 0x13, 0x14])
        self.assertEqual(observer.seeds, owner.seeds)
        self.assertEqual(observer.hp, [(observer.target, 2345, source, 1)
                                      for source in (observer.source, observer.bolt)])
        self.assertEqual(observer.outgoing, [])
        self.assertEqual(len(owner.numbers), 1)
        self.assertEqual(owner.pump()[1], 0)
        self.assertEqual(owner.hp, [])
        self.assertEqual(owner.numbers, observer.numbers)


if __name__ == '__main__':
    unittest.main()
