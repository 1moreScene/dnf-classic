"""重放同一活动物件上多份 CNThrowWebPullAppendage 和 CNThrowWebHoldAppendage。"""
import struct
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX,
    UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_super_armor_lifecycle_exe import LifecycleOracle


class WebOracle(LifecycleOracle):
    """复用同哈希的原附加管理器，保留状态请求、控制权门、发送、目标登记和插值。"""

    def __init__(self, delay, controls=True):
        """建立两个独立来源和一名受体，输入对象访问器、动作时钟和地图的通行结果。"""
        super().__init__()
        m = self.m
        self.delay = delay
        self.sources = [m.manager+0x10000, m.manager+0x16000]
        self.queue, self.writes, self.movements = [], [], []
        self.blocked = set()
        self.holds = []
        self.sends = {}
        m.write(self.actor+4, 0, 0, 0, 1, 600, 220)
        m.write(self.actor+0xb4, 0x211)
        m.write(self.actor+0x480, 1, -1)
        m.write(0x10dc134, 1)
        m.write(self.table+0x2c, 0x4a5ca0)
        m.write(self.table+0x2a0, 0x4fc5b0, 0x4fd040)
        for i, source in enumerate(self.sources):
            m.write(source, self.table, 43, int(i == 0), source+0x4000, 0, 400, 230)
            m.write(source+0xd4, self.manager)
            v = source+0x4100
            m.write(source+0x39cc, v, v, v+0x100)
        for i, (slot, code) in enumerate([
                (0x23c, '8b4104c3'), (0xcc, '8b4108c3'), (0x100, '8b410cc3'),
                (0x434, '8b4110c20400'), (0x98, '8b4114c3'), (0x9c, '8b4118c3'),
                (0x88, '8b5424048b44240889449114c20800'), (0xb8, 'c20c00'),
                (0x40, 'b811020000c3'), (0x44, 'b816000000c3'),
                (0x16c, 'b801000000c3' if controls else '31c0c3'), (0x6a0, 'c20400')]):
            stub = m.stop+0x400+i*0x20
            m.write(self.table+slot, stub)
            m.cpu.mem_write(stub, bytes.fromhex(code))
        # 6ECC33 的查找结果、RTTI、静态列、内存分配和基础构造在边界提供。
        for address, code in [(0x470bd0, '31c0c20400'), (0x4d9a80, '8b4118c3'),
                              (0xad6f00, '8b411cc20400'), (0x51cc50, 'c20800'),
                              (0xc5ba03, '8b442404c3'), (0x562570, 'c20800'),
                              (0x401e80, 'c3'), (0x4725a0, 'c3'), (0x405070, 'c3')]:
            m.cpu.mem_write(address, bytes.fromhex(code))
        channel, writer = m.manager+0x21000, m.manager+0x21200
        m.write(0x108c6e8, writer)
        m.write(0x114f928, channel)
        m.write(channel, channel+4)
        m.write(writer, writer+4)
        for i, (ptr, count) in enumerate([(writer+12, 2), (writer+0x28, 1),
                                          (writer+0x24, 1), (channel+0x48, 4)]):
            stub = m.stop+0x800+i*0x20
            m.write(ptr, stub)
            m.cpu.mem_write(stub, struct.pack('<BH', 0xc2, count*4))
            self.sends[stub] = count

    def record(self, cpu, address, size, user):
        """保留 4FC5B0 的实际队列和 4FD040 的虚接口写入值。"""
        super().record(cpu, address, size, user)
        m = self.m
        sp, ecx = cpu.reg_read(UC_X86_REG_ESP), cpu.reg_read(UC_X86_REG_ECX)
        if address == m.read(self.table+0xb8):
            point = [m.read(sp+4), m.read(sp+8)]
            self.movements.append(point)
            cpu.reg_write(UC_X86_REG_EAX, int(point[0] not in self.blocked))
        elif address == 0x4fc5b0:
            self.queue.append([m.read(sp+4), m.read(sp+12)])
        elif address == 0x51cc50:
            assert [m.read(sp+4), m.read(sp+8)] == [0x211, 22]
            cpu.reg_write(UC_X86_REG_EAX, self.actor)
        elif address == 0x562570:
            assert m.read(sp+4) == 0
            cpu.reg_write(UC_X86_REG_EAX, self.delay)
        elif address == 0x401e80:
            assert m.read(sp+4) == 0xa0
            app = m.manager+0x26000+len(self.holds)*0x200
            self.holds.append(app)
            self.duration[app+0x40] = 0
            cpu.reg_write(UC_X86_REG_EAX, app)
        elif address == 0xbc3bf0 and ecx-0x70 in self.holds:
            self.duration[ecx+0x28] = m.read(sp+4)
        elif address in self.sends:
            self.writes.append([m.read(sp+4+i*4) for i in range(self.sends[address])])

    def attach(self, i):
        """使用原 5D03A0 锁定落点，578F40 按类别零挂到受体列表末尾。"""
        app, source = self.m.manager+0xa000+i*0x200, self.sources[i]
        self.m.write(app, 0xdcf834)
        self.duration[app+0x40] = 0
        self.call(0x5d03a0, app, source)
        self.call(0x578f40, app, self.actor, source, 0, 0, 0, -1, 0)

    def leave(self, i, now):
        """执行原 6ECC33 的逐项查找、6FB2D0、5D0460 和分类零附加。"""
        self.now = now
        m, source = self.m, self.sources[i]
        m.cpu.reg_write(UC_X86_REG_ESI, source)
        m.cpu.reg_write(UC_X86_REG_EBP, m.stack+0x400)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.cpu.emu_start(0x6ecc33, 0x6edbbe, count=20000)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x6edbbe
        m.write(source+4, 0)

    def run_frame(self, now, state, frame, elapsed, blocked=(), previous=None):
        """05 的上次状态由调用者提供，分别检查 +4 更新、+10 牵引和单次出队的结果。"""
        m = self.m
        self.queue.clear()
        self.writes.clear()
        self.movements.clear()
        self.blocked = set(blocked)
        m.write(self.actor+4, state)
        m.write(self.actor+0x480, 1, -1)
        if previous:
            m.write(self.actor+0x484, previous[0])
            m.write(self.actor+0x498, previous[1])
        for source in self.sources:
            clock = m.read(source+12)
            m.write(clock+0xf8, frame)
            m.write(clock+0x18, elapsed, 200)
        self.tick(now)
        self.call(0x4c5cd0, self.manager)
        for _ in range(2):
            self.call(0x4fd040, self.actor)
        assert m.read(self.actor+4) == state
        return dict(now=now, state=state, frame=frame, elapsed=elapsed, blocked=list(blocked),
                    previous=list(previous or ()), requests=self.queue.copy(), writes=self.writes.copy(),
                    points=self.movements.copy(), xy=[m.read(self.actor+20), m.read(self.actor+24)],
                    records=[(m.read(s+0x39d0)-m.read(s+0x39cc))//8 for s in self.sources],
                    holds=sum(app in self.instances() for app in self.holds))


def web_cases(delay):
    """两个来源同时命中、反序命中、单次阻挡、已有状态九和不同控制权的原指令结果。"""
    result = {}
    for name, order, controls, blocked in [
            ('forward', (0, 1), True, ()), ('reverse', (1, 0), True, ()),
            ('observer', (0, 1), False, ()), ('blocked', (0, 1), True, (475,))]:
        o = WebOracle(delay, controls)
        for i in order:
            o.attach(i)
        trace = result[name] = [o.run_frame(0, 0, 7, 100),
                                o.run_frame(50, 9, 7, 150, blocked),
                                o.run_frame(100, 9, 8, 200)]
        o.leave(0, 120)
        o.leave(1, 170)
        trace.append(o.run_frame(120+delay-1, 9, 9, 240))
        trace.append(o.run_frame(120+delay, 9, 9, 240))
        trace.append(o.run_frame(170+delay, 0, 9, 240))
        trace.append(o.run_frame(180+delay, 9, 9, 240))
    o = WebOracle(delay)
    o.attach(0)
    trace = result['late'] = [o.run_frame(0, 0, 6, 0)]
    o.attach(1)
    trace.append(o.run_frame(10, 9, 6, 0))
    o.leave(0, 20)
    trace.append(o.run_frame(20+delay, 9, 6, 0))
    trace.append(o.run_frame(30+delay, 0, 7, 100))
    o.leave(1, 40+delay)
    trace.append(o.run_frame(40+2*delay, 9, 7, 100, previous=(4, 2)))
    # 05 尚未送达时，两次 +10 均调用 5D0750，退出后每项生成一份独立的定时附加。
    o = WebOracle(delay)
    o.attach(0)
    trace = result['pending'] = [o.run_frame(0, 0, 6, 0), o.run_frame(10, 0, 6, 0)]
    o.leave(0, 20)
    o.departed(o.sources[0])
    trace.append(o.run_frame(20+delay-1, 9, 9, 240))
    trace.append(o.run_frame(20+delay, 9, 9, 240))
    # 来源在另一个来源已写入坐标后才抵达帧 7，捕获后者实际坐标。
    o = WebOracle(delay)
    o.attach(0)
    trace = result['staggered'] = [o.run_frame(0, 0, 7, 100)]
    o.attach(1)
    trace.append(o.run_frame(50, 9, 7, 150))
    trace.append(o.run_frame(75, 9, 7, 175))
    return result
