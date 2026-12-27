"""在隔离的原 PE32 中检查技艺融合 23062 的收发、受体挂接与直击时序。"""
import json
import math
import re
from pathlib import Path
import struct
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / 'tools'), str(ROOT / 'tests')]
from mage_evidence import EXE_HASH, Archive, load_pe, sha
from reference_game_windows_exe import OriginalGameWindows
from reference_mage_exe import static_columns, level_columns
from town_area_resources import parse
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_ESP, UC_X86_REG_EAX, UC_X86_REG_ECX,
                               UC_X86_REG_EIP, UC_X86_REG_EBP, UC_X86_REG_ESI)

OUT = ROOT / 'docs/pvf-script/evidence/witch-rasa.json'
SKL = 'skill/mage/fusioncraft.skl'
BASE = 'passiveobject/character/mage/'
RANGES = {
    'send_23062': (0x72EB12, 0x72ED12), 'create': (0x693190, 0x693337),
    'state': (0x693340, 0x6937BD), 'on_attack': (0x6937C0, 0x693882),
    'targets': (0x693890, 0x693A86), 'write_1a': (0x4F8E50, 0x4F8EBB),
    'update': (0x693BF0, 0x693E50), 'receive_remove': (0x693E50, 0x693FC8),
    'appendage': (0x693FD0, 0x69403D), 'hold': (0x5D74B0, 0x5D78CD),
    'direct_hit': (0x4FAF50, 0x4FB388), 'point': (0x46FF80, 0x4700CC),
    'init': (0x693A90, 0x693BE6), 'explosion': (0x6B93A0, 0x6B9453),
    'particles': (0x6B8810, 0x6B8931), 'frame_time': (0xAD6F00, 0xAD6F96),
    'ptl_time': (0x93DCE0, 0x93DD2A), 'ptl_origin': (0x450D20, 0x450D97),
    'timer': (0xB2FA10, 0xB2FB10), 'random_xy': (0x6490E0, 0x64927E),
}


def signed(value):
    """按 PE32 有符号数解释偏移和负计时。"""
    return struct.unpack('<i', struct.pack('<I', value))[0]


def delays(raw):
    """提取原 ANI 中逐帧的延时。"""
    return [next((p['value']['value'] for p in frame['parameters'] if p['tag'] == '[DELAY]'), None)
            for frame in parse(raw)['frames']]


class Rasa(OriginalGameWindows):
    """保留技能指令与公共计时器，外置场景查询、设备与网络写入边界。"""

    def __init__(self, pvf):
        """设置场景、同版技能数据、成对数值槽和一个已有受体的散列表。"""
        super().__init__()
        self.pvf = pvf
        self.static = static_columns(pvf, SKL)
        self.callbacks = {}
        self.cpu.hook_add(UC_HOOK_CODE, self.dispatch)
        b = self.manager
        self.obj, self.scene, self.actor = b + 0x1000, b + 0x3000, b + 0x4000
        self.targets = [b + 0x2000 + 0x100 * i for i in range(8)]
        self.ids = dict(zip(self.targets, (0x220009, 0x10002, 0x70008, 0x20003,
                                          0x80001, 0x10007, 0x90003, 0x20005)))
        self.sink = b + 0x5000
        self.buffer = b + 0x7000
        self.node = b + 0x8000
        self.motion = b + 0x10000
        self.app = b + 0x15000
        self.now = 0
        self.controls = {self.obj}
        for ptr in [self.obj, self.actor, *self.targets]:
            self.write(ptr, b)
        self.write(self.obj + 0xD4, self.scene)
        self.write(0xFC5CAC, 4096, self.buffer, 0)
        self.write(0x108C6E8, self.sink)
        self.write(0x114F928, self.sink)
        self.write(self.sink, self.sink + 0x100)
        self.write(0x1298BC8, b + 0x6000, 0)
        self.columns = (b + 0x6100, b + 0x6300)
        self.write(b + 0x6044, *self.columns)
        h = self.obj + 0x89C
        end, buckets = self.node + 0x100, self.node + 0x200
        self.write(h + 8, end)
        self.write(h + 0x14, buckets)
        self.write(h + 0x20, 0, 1)
        self.write(buckets, self.node, end)
        self.write(self.node, end, end, self.targets[6], 0)
        self.write(end, self.node, self.node)
        self.write(self.obj + 0x28C, 7)
        self.slot(0x40, 0, lambda c, a: self.ids.get(c, 0x1234) & 0xFFFF)
        self.slot(0x44, 0, lambda c, a: self.ids.get(c, 0x56780000) >> 16)
        self.slot(0x48, 0, lambda c, a: self.ids[c])
        self.slot(0x2C, 1, lambda c, a: int(a == [0x11] and c != self.targets[2]))
        self.slot(8, 2, self.distance)
        self.slot(0xA0, 0, lambda c, a: 51 if c == self.targets[4] else 50)
        self.slot(0x98, 0, lambda c, a: 172)
        self.slot(0x9C, 0, lambda c, a: 231)
        self.slot(0xF0, 0, lambda c, a: self.height)
        self.slot(0x23C, 0, lambda c, a: 45 if c == self.actor else self.read(c + 0x7F4))
        self.stub(0x4FB700, 1, lambda c, a: int(a[0] != self.targets[3]))
        self.stub(0x4A8E70, 0, lambda c, a: int(c in self.controls))
        self.stub(0xC5BA03, 5, lambda c, a: a[0], cdecl=True)
        self.stub(0xBC3B90, 0, lambda c, a: self.now)
        self.packets = []
        self.slot(8, 2, lambda c, a: self.packets.append(dict(header=a, words=[])), net=True)
        self.slot(0x24, 1, lambda c, a: self.packets[-1]['words'].append(a[0] & 65535), net=True)
        self.slot(0x20, 1, lambda c, a: self.packets[-1].update(byte=a[0] & 255), net=True)
        self.slot(0x38, 2, lambda c, a: self.packets[-1].update(
            payload=bytes(self.cpu.mem_read(*a)).hex(), size=a[1]), net=True)
        self.slot(0x44, 4, lambda c, a: self.packets[-1].update(
            dispatch=[a[0], signed(a[1]), '23062' if a[2] == self.obj else a[2], a[3]]), net=True)

    def distance(self, c, a):
        """验证距离虚调用的对象顺序和第二个参数。"""
        assert c == self.obj and a[1] == 0
        return 251 if a[0] == self.targets[5] else 250

    def dispatch(self, cpu, ip, size, user):
        """在外部函数入口采集 this、栈参数，未替换的指令保持执行。"""
        if ip not in self.callbacks:
            return
        count, fun = self.callbacks[ip]
        sp = cpu.reg_read(UC_X86_REG_ESP)
        a = [self.read(sp + i * 4 + 4) for i in range(count)]
        result = fun(cpu.reg_read(UC_X86_REG_ECX), a)
        if result is not None:
            cpu.reg_write(UC_X86_REG_EAX, result)

    def stub(self, ip, count, fun=None, cdecl=False):
        """只按边界的真实调用约定返回，由原调用者执行后续分支。"""
        self.cpu.mem_write(ip, b'\xc3' if cdecl or not count else struct.pack('<BH', 0xC2, count * 4))
        if fun:
            self.callbacks[ip] = (count, fun)

    def slot(self, offset, count, fun=None, net=False):
        """向模拟目标或网络写入器的虚表填入一个独立调用槽。"""
        table = self.sink + 0x100 if net else self.manager
        ip = self.stop + (0x2000 if net else 0x1000) + offset
        self.write(table + offset, ip)
        self.stub(ip, count, fun)

    def call(self, entry, receiver, *args):
        """检查原指令确已返回，防止误把耗尽指令预算当作执行成功。"""
        try:
            result = super().call(entry, receiver, *args)
            assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
            return result
        except Exception as ex:
            raise RuntimeError(f'{entry:X} at {self.cpu.reg_read(UC_X86_REG_EIP):X}') from ex

    def stat(self, index, floating=False):
        """读回双副本中的原值，并验证两份写入一致。"""
        bits = [self.read(addr + index * 4) ^ (addr + index * 4) for addr in self.columns]
        assert bits[0] == bits[1]
        return struct.unpack('<f', struct.pack('<I', bits[0]))[0] if floating else bits[0]

    def create(self, level):
        """执行 72EB12 的第零分支，截取传给 4FA3A0 的长度和字节，再交给 693190。"""
        row = level_columns(self.pvf, SKL, level)
        self.slot(0x6A0, 1, lambda c, a: self.manager + 0x600)
        self.slot(0x670, 1, lambda c, a: level)
        self.slot(0x1DC, 0, lambda c, a: 0)
        self.stub(0x562570, 2, lambda c, a: self.static[a[0]])
        self.stub(0x562690, 8, lambda c, a: row[a[0]])
        self.stub(0x562760, 6, lambda c, a: row[a[0]])
        self.cpu.reg_write(UC_X86_REG_EBP, self.stack)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack - 0x100)
        self.cpu.reg_write(UC_X86_REG_ESI, self.actor)
        self.write(self.stack - 8, 0, 99)
        self.write(self.stack + 8, 128)
        self.cpu.emu_start(0x72EB12, 0x72EE61, count=1000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x72EE61
        sp = self.cpu.reg_read(UC_X86_REG_ESP)
        obj_id, damage = self.read(sp + 4), self.read(sp + 8)
        size, data = self.read(sp + 32), self.read(sp + 36)
        self.stub(0x4A9D80, 2)
        self.slot(0x1A4, 1)
        self.slot(0x238, 4)
        self.write(self.obj + 0x620, 18, 18, 18)
        for index, off in enumerate([0x630, 0x648, 0x678], 4):
            self.write(self.obj + off, index)
        self.call(0x693190, self.obj, data, size)
        return dict(level=level, obj_id=obj_id, columns=row[:4], attack=damage,
                    data=bytes(self.cpu.mem_read(data, size)).hex(),
                    fields=[self.read(self.obj + off) for off in (0x87C, 0x880, 0x620)],
                    status=[self.stat(4, True), self.stat(5), self.stat(6)])

    def selection(self):
        """执行源控制、目标筛选、已登记检查、1Ah 发送和无候选短路。"""
        rows = {}
        for key, local, present, targets in [
                ('remote', False, True, self.targets), ('no_scene', True, False, self.targets),
                ('rejected', True, True, self.targets[2:7]), ('ordered', True, True, self.targets)]:
            self.controls = {self.obj} if local else set()
            self.write(self.obj + 0xD4, self.scene if present else 0)
            base = self.scene + 0x200
            self.write(self.scene + 0x90, base, base + 4 * len(targets))
            self.write(base, *targets)
            self.packets = []
            self.call(0x693890, self.obj)
            rows[key] = self.packets
        return rows

    def receipt(self, payload):
        """执行接收循环，第二个身份查询失败，记录构造参数、挂接与计数器写入。"""
        attached, inserts, queries = [], [], []
        lookup = {value: ptr for ptr, value in self.ids.items() if ptr != self.targets[1]}

        def find(c, a):
            """模拟场景查询失败时返回空指针。"""
            assert c == self.scene
            queries.append(a[0])
            return lookup.get(a[0], 0)

        def register(c, a):
            """提供一个新节点，检验原接收端在返回后清零计数器。"""
            assert c == self.obj + 0x89C
            node = self.node + 0x300 + len(inserts) * 0x20
            self.write(node + 12, 19)
            self.write(a[0], node)
            inserts.append(node)
            return a[0]

        def attach(c, a):
            """采集真实挂接槽的技能间隔、参数顺序及来源。"""
            assert a[1] == self.obj
            attached.append([self.ids[a[0]], self.read(c + 0x70), *map(signed, a[2:])])

        self.stub(0x51CCE0, 1, find)
        self.stub(0x401E80, 1, lambda c, a: self.app + 0x100 * len(attached), cdecl=True)
        self.stub(0x4725A0, 0)
        self.stub(0x4FFD30, 2, register)
        self.stub(self.stop + 0x3000, 7, attach)
        self.write(0xDC5344 + 0x50, self.stop + 0x3000)
        self.cpu.mem_write(self.buffer, bytes.fromhex(payload))
        self.call(0x693E50, self.obj, 0, self.buffer, len(payload) // 2)
        return dict(queries=queries, consumed=self.read(0xFC5CBC), attached=attached,
                    counts=[self.read(ptr + 12) for ptr in inserts])

    def status(self):
        """在基类攻击回调入口读取真实目标计数和概率，覆盖未登记及 STUCK。"""
        rows = []

        def record(c, a):
            """保存 693875 的 thiscall 参数和活动异常槽。"""
            assert c == self.obj
            rows.append([a[0] == self.targets[6], a[2] & 255, self.stat(7, True),
                         self.read(self.node + 12)])

        self.stub(0x4AA6D0, 3, record)
        for addr in self.columns:
            self.write(addr + 28, (addr + 28) ^ 0x41000000)
        for target, stuck in [(6, 1), (6, 0), (6, 1), (6, 0), (0, 0)]:
            self.call(0x6937C0, self.obj, self.targets[target], self.buffer, stuck)
        return rows.copy()

    def dynamic(self, schedules):
        """执行状态 3 入口、目标扫描与三幅独立雷电的延时结束和重挂。"""
        events, scans, times, stopped, randoms = [], [], [], [], []
        self.packets = []
        draws = iter([5, 6, 14, 12000, 145, 26565, 45, 20000, 330])

        def random(c, a):
            """向原 92B830 的调用点提供可重跑的非负样本。"""
            value = next(draws)
            randoms.append([self.now, a[0], value])
            return value

        def attach(c, a):
            """记录虚表 +104 消费到的完整动效参数。"""
            slot = (a[1] - self.motion) // 0x200
            events.append([self.now, slot, a[0], *map(signed, a[2:])])
            self.write(a[1] + 0x168, 0)

        for i in range(3):
            frame = self.manager + 0x32000 + i * 0x1000
            motion = self.motion + (11 + i) * 0x200
            times_ms = schedules[f'thunder{i + 1}']
            self.write(motion + 0x60, frame, frame + len(times_ms) * 0x8C)
            self.write(motion + 0x104, 0x42C80000)
            for j, delay in enumerate(times_ms):
                addr = frame + j * 0x8C + 0x2C
                self.write(addr, addr + delay)
        # 沿用 test_temple_map 按 BD3000 的步长和精度准备正弦、余弦表。
        step = struct.unpack('<d', self.cpu.mem_read(0xD49950, 8))[0]
        for i, fun in enumerate((math.sin, math.cos)):
            ptr = self.manager + 0x36000 + i * 0x800
            self.write(0x1291AFC + i * 4, ptr)
            self.cpu.mem_write(ptr, struct.pack('<360f', *(fun(j * step) for j in range(360))))
        self.stub(0x4AA9E0, 4, lambda c, a: self.write(c + 0x7F4, a[0]))
        self.stub(0x4AAE90, 0)
        self.stub(0x92B830, 1, random, cdecl=True)
        self.stub(0xADB2A0, 1, lambda c, a: times.append([(c - self.motion) // 0x200, a[0]]))
        self.stub(0xADABE0, 0)
        self.slot(0x80, 1, lambda c, a: self.motion + a[0] * 0x200)
        self.slot(0x198, 0, lambda c, a: self.actor)
        self.slot(0x104, 10, attach)
        self.slot(0x108, 1, lambda c, a: stopped.append([self.now, (a[0] - self.motion) // 0x200]))
        audio = []
        self.slot(0x118, 4, lambda c, a: audio.append([self.text_at(a[0]), *map(signed, a[1:])]))
        self.callbacks[0x693890] = (0, lambda c, a: scans.append(self.now))
        # 为 6490E0 预留空向量容量，三角数表仍由原函数逐项填充。
        buf = self.manager + 0x30000
        self.write(0x10DD1E4, buf, buf, buf + 0x1000, 1)
        self.write(self.obj + 0x7F4, 0)
        self.call(0x693340, self.obj, 3, 0, 0, 0)
        self.controls = set()
        for time, ends in [(11, []), (260, [11]), (261, []), (690, [12, 13]),
                           (691, []), (939, []), (940, [])]:
            self.now = time
            for slot in ends:
                self.write(self.motion + 0x200 * slot + 0x168, 0x20)
            self.call(0x693BF0, self.obj)
        return dict(scans=scans, interval=self.read(self.obj + 0x888), offsets=times,
                    added=events, removed=stopped.copy(), draws=randoms, audio=audio, packets=self.packets)

    def direct(self):
        """执行 4FAF50，保留两次对象解析、+308、STUCK、双回调及 13h 序列化。"""
        target = self.targets[6]
        gates, landed, points = [], [], []
        allocated = 0
        self.allow = True
        self.roll = 300
        self.write(self.node + 12, 0)

        def init_value(c, a):
            """只分配点结构的数值索引，原构造器填写六个浮点数。"""
            nonlocal allocated
            index = 10 + allocated % 6
            allocated += 1
            self.write(c, c + index, index)
            return c

        def check(c, a):
            """记录受体 +308 的参数，拒绝用例仅改变这个谓词的返回值。"""
            assert c == target and a[0] == self.obj
            gates.append(self.now)
            return int(self.allow)

        def hit(c, a):
            """追踪直击入口，接触点从原 46FF80 写入的数值槽读出。"""
            assert a[:2] == [self.obj, target]
            self.packets = []
            points.append([self.now, *[self.stat(10 + i, True) for i in range(3)], *a[3:]])

        def random(c, a):
            """STUCK 使用可控的两侧取样值，13h 末尾使用另一个样本。"""
            return self.roll if self.read(self.cpu.reg_read(UC_X86_REG_ESP)) == 0x4FB1B4 else 0xABCD

        self.slot(0x308, 1, check)
        self.slot(0x1D4, 0, lambda c, a: c)
        self.slot(0x1A8, 0, lambda c, a: self.actor)
        self.slot(0x318, 0, lambda c, a: 50)
        self.slot(0x1C8, 0, lambda c, a: 0)
        self.slot(0x2B8, 0, lambda c, a: 0)
        self.slot(0x3EC, 1)
        self.cpu.mem_write(self.read(self.manager + 0x3EC), b'\xd9\xee\xc2\x04\x00')
        self.write(self.manager + 0x25C, self.read(0xD86B58 + 0x25C))
        self.slot(0x260, 3, lambda c, a: landed.append([self.now, a[2] & 255, self.stat(7, True),
                                                        self.read(self.node + 12)]))
        self.slot(0x34, 2, lambda c, a: self.packets[-1].setdefault('fields', []).append(
            bytes(self.cpu.mem_read(*a)).hex()), net=True)
        self.stub(0x404180, 0, init_value)
        self.stub(0x470250, 0)
        self.stub(0x402180, 0, lambda c, a: 0)
        self.stub(0x4F9880, 2, lambda c, a: 0, cdecl=True)
        self.stub(0x441A70, 1, lambda c, a: 0)
        self.stub(0x43FBB0, 0, lambda c, a: 0)
        self.stub(0x4FF260, 0)
        self.stub(0x92B830, 1, random, cdecl=True)
        self.callbacks[0x4FAF50] = (5, hit)
        self.write(self.actor + 0x108, self.actor + 0x108 + 9, 9)
        for addr in self.columns:
            self.write(addr + 36, addr + 36)
            self.write(addr + 28, (addr + 28) ^ 0x41000000)
        return dict(gates=gates, received=landed, points=points)

    def hold(self, delays):
        """执行附加对象的分组、首帧时间、控制席切换、重播和消退。"""
        target = self.targets[6]
        frame = self.manager + 0x19000
        hold = self.manager + 0x20000
        groups, removed, restarts, drawn = [], [], [], []
        self.stub(0x578EA0, 0)
        self.stub(0xAD8030, 1, lambda c, a: frame)
        self.stub(0xADE260, 3, lambda c, a: c)
        self.stub(0x401E80, 1, lambda c, a: hold + 0x200 * (len(groups) % 6), cdecl=True)
        self.stub(0xB305F0, 4, lambda c, a: groups.append(a[2:]), cdecl=True)
        self.stub(0xAD9230, 4, lambda c, a: drawn.append([(c - hold) // 0x200, *map(signed, a[1:])]))
        self.slot(0x64, 1, lambda c, a: removed.append(self.now))

        def restart(c, a):
            """模拟重播时清除已结束位，保留调用时刻和实参。"""
            restarts.append([self.now, (c - hold) // 0x200, a[0]])
            self.write(c + 0x168, 0)

        def setup(height):
            """重新构造附加对象，逐轮检验 100 和 200 的端点。"""
            self.height = height
            self.write(self.obj + 0x7F4, 3)
            self.call(0x693FD0, self.app, self.read(self.obj + 0x87C))
            self.write(self.app, self.manager, target)
            self.write(self.app + 0x38, self.obj)
            self.write(frame + 0x2C, frame + 0x2C + delays[0])
            self.call(0x5D7620, self.app)

        self.stub(0xAD9BC0, 1, restart)
        for h in (100, 200, 201, 101):
            setup(h)
        for front in (0, 1):
            self.call(0x5D7510, self.app, front, 240, 300, 0)
        events = self.direct()
        events.update(initial=signed(self.read(self.app + 0x7C)), draws=drawn, groups=groups[:24])
        packets = []
        for t, local, allowed, roll in [
                (69, True, True, 300), (70, False, True, 300), (71, True, True, 300),
                (499, True, True, 300), (500, True, True, 300), (569, True, True, 300),
                (570, True, False, 300), (1070, True, True, 299), (2070, True, True, 300),
                (2070, True, True, 300), (2070, True, True, 300)]:
            self.controls = {target} if local else {self.obj}
            self.now, self.allow, self.roll = t, allowed, roll
            if t == 499:
                self.write(hold + 0x168, 0x20)
            self.packets = []
            self.call(0x5D7720, self.app)
            packets.extend(self.packets)
        events.update(restarts=restarts, packets=packets, removed=removed)
        for source in (self.obj, 0):
            setup(101)
            self.write(self.app + 0x38, source)
            self.write(self.obj + 0x7F4, 4)
            for self.now in [70, 169, 170]:
                self.call(0x5D7720, self.app)
        return events

    def exit_effects(self):
        """运行状态 4 的双向偏移与四组粒子时钟，到第一组的 200 边界销毁。"""
        base = self.manager + 0x40000
        particles, coords, removed, layers, audio = [], [], [], [], []
        init = []

        def construct(c, a):
            """只用虚表代替 PTL 解析器，保留四个生成器的真实构造顺序。"""
            self.write(c, self.manager)
            particles.append(c)
            return c

        def output(c, a):
            """模拟空的发射结果，记录每次请求的时刻、组内位置和翻转标记。"""
            self.write(a[0], 0, 0, 0)
            self.write(c + 0x108, self.now - self.started.setdefault(c, self.now))
            pos = [self.read(c + offset) for offset in (0x20, 0x24, 0x28)]
            coords.append([self.now, particles.index(c), *map(signed, pos),
                           self.cpu.mem_read(c + 0x78, 1)[0]])

        self.stub(0x401E80, 1, lambda c, a: base + len(particles) * 0x200, cdecl=True)
        self.stub(0x4B07E0, 3, construct)
        self.stub(0x456850, 2, construct)
        self.stub(0xB305F0, 4, lambda c, a: init.append(a[2:]), cdecl=True)
        self.stub(0x520160, 5, lambda c, a: layers.append(a[1]))
        self.slot(0xA8, 1, lambda c, a: init.append(a))
        self.slot(0xC, 1)
        for offset in (0x1C, 0x28, 0x38):
            self.write(self.manager + offset, self.read(0xD1CC0C + offset))
        self.slot(0x5C, 1, output)
        self.slot(0x60, 0, lambda c, a: self.scene)
        self.slot(0xCC, 0, lambda c, a: self.dir)
        self.slot(0x118, 4, lambda c, a: audio.append([self.text_at(a[0]), signed(a[1])]))
        self.slot(0x11C, 1, lambda c, a: audio.append(a))
        self.slot(0x170, 1, lambda c, a: removed.append(self.now))
        self.write(self.obj + 0x5DC, 22)
        self.call(0x693A90, self.obj, level_columns(self.pvf, SKL, 1)[0])
        groups = [self.read(self.obj + 0x8C8 + 4 * i) for i in range(4)]
        scales = [struct.unpack('<f', self.cpu.mem_read(group + 4, 4))[0] for group in groups]
        assert len(particles) == 17
        gates = []
        for self.dir in (0, 1):
            self.now = 0
            self.started = {}
            for ptr in particles:
                self.write(ptr + 0x108, 0)
            self.write(self.obj + 0x7F4, 3)
            self.call(0x693340, self.obj, 4, 0, 0, 0)
            for self.now in (0, 49, 50, 99, 100, 149, 150, 349, 350):
                self.call(0x693BF0, self.obj)
                gates.append([self.dir, self.now, len(coords)])
        return dict(scales=scales, init=init, audio=audio, gates=gates, removed=removed,
                    layer_2=layers.count(2), coords=coords)

    def text_at(self, ptr):
        """读取原数据段的宽字符字符串。"""
        return self.cpu.mem_read(ptr, 200).decode('utf-16le', 'replace').split('\0')[0]


def build():
    """固定来源版本，生成脚本摘要、原指令范围和可重放的调用输出。"""
    raw, _, _, off = load_pe(ROOT / 'raw-exe/DNF.exe')
    assert sha(raw) == EXE_HASH
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    m = Rasa(pvf)
    paths = [SKL, BASE + 'fluorerasa.obj', BASE + 'attackinfo/fluorerasa.atk',
             BASE + m.text_at(0xDC5408).lower()]
    paths.extend((m.text_at(0xDCA140) % (m.text_at(0xDC3C84), i)).lower() for i in range(1, 5))
    paths.extend((m.text_at(0xD48E00) % (i, j)).lower() for i in range(1, 4) for j in range(1, 7))
    paths.extend(BASE + f'animation/fluorerasa/{kind}{i}.ani'
                 for kind, count in [('appear', 5), ('stay', 6), ('thunder', 3)]
                 for i in range(1, count + 1))
    schedules = {Path(p).stem: delays(pvf.read(p)) for p in paths if p.endswith('.ani')}
    create = [m.create(level) for level in [1, 2, 20]]
    m.create(1)
    selection = m.selection()
    receipt = m.receipt(selection['ordered'][0]['payload'])
    status = m.status()
    dynamic = m.dynamic(schedules)
    hold = m.hold(schedules['hold2-1'])
    exit_data = m.exit_effects()
    return dict(exe_sha256=sha(raw), pvf_sha256=sha(pvf.data), pvf_version=pvf.version,
                ranges={k: [hex(a), hex(b), sha(raw[off(a):off(b)])] for k, (a, b) in RANGES.items()},
                files={p: sha(pvf.read(p)) for p in paths}, delays=schedules,
                create=create, selection=selection, receipt=receipt, status=status,
                dynamic=dynamic, hold=hold, exit=exit_data)


if __name__ == '__main__':
    rendered = json.dumps(build(), indent=2, ensure_ascii=False)
    rendered = re.sub(r'\[\s*([^\[\]{}]+?)\s*\]', lambda m: '[' + ' '.join(m[1].split()) + ']', rendered)
    OUT.write_text(rendered + '\n', encoding='utf-8')
