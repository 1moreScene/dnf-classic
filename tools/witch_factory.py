"""用本地 PE32 回放技艺融合两座装置的按键、定时、1Ah 和冰块破碎。"""
import json
from pathlib import Path
import struct
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / 'tools'), str(ROOT / 'tests')]
from mage_evidence import EXE_HASH, Archive, load_pe, registry, sha
from witch_rasa_evidence import BASE, SKL, Rasa, signed
from unicorn.x86_const import (UC_X86_REG_EBX, UC_X86_REG_EDI, UC_X86_REG_EBP,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)

TABLE = {23063: 0xD86EF0, 23065: 0xD87288, 23066: 0xD87620}
RANGES = {
    'input': (0x7428DA, 0x7429D3), 'rate': (0x4E4970, 0x4E4A80),
    'ratio': (0x72C480, 0x72C4C0), 'byte': (0x5E0940, 0x5E0973),
    'timer': (0xB2FA40, 0xB2FB10), 'packet': (0x5C37C0, 0x5C37F4),
    'send': (0x4F8E50, 0x4F8EBB), 'launch': (0x72ED12, 0x72EE21),
    'lantern': (0x698BF0, 0x6993BF), 'frost': (0x694180, 0x694CD2),
    'scale': (0xAD5CF3, 0xAD5D64), 'explosion': (0x6B8810, 0x6B8931),
}


def as_float(bits):
    """按原位模式解读动画缩放和速度。"""
    return struct.unpack('<f', struct.pack('<I', bits & 0xFFFFFFFF))[0]


class Factory(Rasa):
    """沿用 23062 的场景、虚表和写包边界，保留本装置的真实虚函数入口。"""

    def __init__(self, pvf):
        """准备独立的施术者计时和输入队列，隔离命令、技能数值及发射设备。"""
        super().__init__(pvf)
        self.actor = self.manager + 0x30000
        self.write(self.actor, self.manager)
        self.write(self.actor + 0x2F04, 1, self.actor + 0x5000)
        self.write(self.actor + 0x5000, self.actor + 0x5100)
        self.controls = {self.actor}
        self.stage = 45
        self.actor_now = 0
        self.keys = []
        self.attack = self.skill = False
        self.direction = 1
        self.z = 20
        self.speed, self.motion_added, self.sounds, self.shots = [], [], [], []
        self.particles, self.drops, self.freed, self.base_hits = [], [], [], []
        self.finished = []
        self.slot(0x75C, 0, lambda c, a: self.actor)
        self.slot(0x48, 2, self.attack_key)
        self.slot(0x760, 2, self.skill_key)
        self.stub(0x402180, 0, lambda c, a: self.stage)
        self.stub(0x56B360, 0, lambda c, a: 0 if self.skill else -1)
        self.stub(0xBC3B90, 0, lambda c, a: self.actor_now if c == self.actor + 0x20 else self.now)
        self.slot(0x6A0, 1, lambda c, a: self.actor + 0x7000)
        self.slot(0x670, 1, lambda c, a: 1)
        self.stub(0x562570, 2, lambda c, a: self.static[a[0]])
        self.stub(0x4A9D80, 2)
        self.stub(0x4AAE90, 0)
        self.stub(0x4ABD50, 0)
        self.stub(0x4AA9E0, 4, lambda c, a: self.write(c + 0x7F4, a[0]))
        self.stub(0x4AA6D0, 3, lambda c, a: self.base_hits.append(a[2] & 255))
        self.stub(0xADABE0, 0)
        self.stub(0xADE170, 1, lambda c, a: self.speed.append([self.now, self.index(c), as_float(a[0])]))
        self.slot(0x80, 1, lambda c, a: self.motion + a[0] * 0x200)
        self.slot(0xA0, 0, lambda c, a: self.z)
        self.slot(0xCC, 0, lambda c, a: self.direction)
        self.slot(0x198, 0, lambda c, a: self.actor)
        self.slot(0x23C, 0, lambda c, a: self.stage)
        self.slot(0x104, 10, lambda c, a: self.motion_added.append([self.index(a[1]), signed(a[0])]))
        self.slot(0x108, 1)
        self.slot(0xFC, 1, lambda c, a: self.motion_added.append([self.index(a[0]), None]))
        self.slot(0x118, 4, lambda c, a: self.sounds.append([self.now, self.text_at(a[0]), signed(a[1])]))
        self.slot(0x11C, 1, lambda c, a: self.sounds.append([self.now, None, a[0]]))
        self.slot(0x44, 4, self.dispatch_message, net=True)
        self.stub(0x72C400, 4, self.shoot)
        self.stub(0x72EE90, 3, self.shoot)
        self.stub(0x401E80, 1, lambda c, a: self.manager + 0x40000 + len(self.particles) * 0x200, cdecl=True)
        self.stub(0x4B07E0, 3, self.generator)
        self.stub(0x456850, 2, self.generator)
        self.stub(0xB305F0, 4, lambda c, a: self.buffer, cdecl=True)
        self.stub(0x520160, 5, self.map_layer)
        self.slot(0, 1, lambda c, a: self.freed.append([self.particles.index(c), a[0]]))
        self.slot(0xC, 1)
        self.slot(0x60, 0, lambda c, a: self.scene)
        self.slot(0x5C, 1, self.emit)
        self.slot(0x170, 1, lambda c, a: self.finished.append(self.now))
        for offset in (0x1C, 0x28, 0x38):
            self.write(self.manager + offset, self.read(0xD1CC0C + offset))
        self.started = {}

    def index(self, pointer):
        """从虚表返回的动作地址提取动作下标。"""
        return (pointer - self.motion) // 0x200

    def attack_key(self, c, a):
        """记录角色攻击指令和实际按下参数。"""
        assert a == [self.actor + 0x22DC, 1]
        self.keys.append('attack')
        return int(self.attack)

    def skill_key(self, c, a):
        """记录再次发动所查询的技能号和命令组。"""
        assert a == [109, 0]
        self.keys.append('109')
        return self.actor

    def dispatch_message(self, c, a):
        """校验场景发包边界实际收到的来源、派发选项和调用时刻。"""
        assert a == [1, 0xFFFFFFFF, self.obj, 3]
        self.packets[-1].update(time=self.now, source=self.kind)

    def shoot(self, c, a):
        """采集 72C400 或 72EE90 的 this 和出生点，派生动作另有原指令回放。"""
        assert c == self.actor
        self.shots.append([self.now, *map(signed, a)])

    def generator(self, c, a):
        """在 PTL 构造器边界建立只提供位置和时钟的替身。"""
        self.write(c, self.manager)
        self.particles.append(c)
        if len(a) == 3:
            self.path = self.text_at(a[1])
        return c

    def emit(self, c, a):
        """在 +5C 返回空向量，保留 +28 的原位置和各发射器独立时钟。"""
        self.write(a[0], 0, 0, 0)
        self.write(c + 0x108, self.now - self.started.setdefault(c, self.now))
        self.drops.append([self.now, self.particles.index(c),
                           *[signed(self.read(c + i)) for i in (0x20, 0x24, 0x28)],
                           self.cpu.mem_read(c + 0x78, 1)[0]])

    def map_layer(self, c, a):
        """验证空粒子列表仍交给原层 2 的调用边界。"""
        assert c == self.scene and a[:3] == [self.obj, 2, 0] and a[4] == 0

    def invoke(self, offset, *args):
        """按原装置虚表中的槽地址调用，避免写死转发关系。"""
        return self.call(self.read(TABLE[self.kind] + offset), self.obj, *args)

    def press(self, now, attack, skill, phase=1):
        """执行原状态 45 的查询顺序及 4BA1E0 入队，返回本次实际查询的命令。"""
        self.actor_now, self.attack, self.skill = now, attack, skill
        self.write(self.actor + 0x3C4C, phase)
        self.keys = []
        for reg, value in [(UC_X86_REG_EBX, -1), (UC_X86_REG_EDI, 0), (UC_X86_REG_ESI, self.actor),
                           (UC_X86_REG_EBP, self.stack), (UC_X86_REG_ESP, self.stack - 0x400)]:
            self.cpu.reg_write(reg, value)
        self.cpu.emu_start(0x7428DA, 0x7429D3, count=300)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x7429D3
        return self.keys

    def ratio(self, now):
        """经 4E4970、72C480 的浮点及截断后，执行实际字节写入。"""
        self.actor_now = now
        value = self.call(0x72C480, self.actor)
        self.write(0xFC5CB4, 0)
        self.call(0x5E0940, 0xFC5CAC, value)
        assert self.read(0xFC5CB4) == 1
        return [now, self.read(self.actor + 0x2F0C), signed(value), self.cpu.mem_read(self.buffer, 1)[0]]

    def init(self, kind):
        """执行 72ED12 的两种分支，并把实际生成的整数和附加 WORD 交给装置。"""
        self.kind = kind
        for reg, value in [(UC_X86_REG_EBP, self.stack), (UC_X86_REG_ESP, self.stack - 0x100),
                           (UC_X86_REG_ESI, self.actor)]:
            self.cpu.reg_write(reg, value)
        self.write(self.stack - 8, 1 if kind == 23063 else 2, 0)
        self.write(self.stack + 8, 100)
        self.cpu.emu_start(0x72EB12, 0x72EE61, count=400)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x72EE61
        sp = self.cpu.reg_read(UC_X86_REG_ESP)
        assert self.read(sp + 4) == kind
        self.call(0x6992B0 if kind == 23063 else 0x694AB0, self.obj, self.read(sp + 8))
        self.invoke(0x368, self.read(sp + 36), self.read(sp + 32))
        self.invoke(0x22C, 3, 0, 0, 0)
        return [self.read(self.obj + i) for i in [0x87C, 0x880, 0x884]]

    def receive(self, value):
        """通过物件的 +2A4 消费 1Ah 的一个 BYTE 并读回周期、基准和计数。"""
        self.write(self.buffer, value)
        self.invoke(0x2A4, 0, self.buffer, 1)
        assert self.read(0xFC5CBC) == 1
        return [self.read(self.obj + i) for i in (0x884, 0x890, 0x894)]

    def advance(self, times):
        """依序投递装置时钟，不自动回送装置生成的 1Ah。"""
        for self.now in times:
            self.invoke(0x188)

    def pulse(self, elapsed):
        """执行 698C10，解出当前帧 +6C 的纵向倍率。"""
        self.now = elapsed + self.read(self.obj + 0x890)
        self.invoke(8)
        values = []
        for i in range(1, 5):
            addr = self.motion + 0x200 * i + 0x80
            values.append(as_float((self.read(addr) - addr) ^ self.read(0x1164314))
                          if self.read(addr) else None)
        return values

    def pulse_output(self):
        """沿当前缓存经 AD5C70 追到 54A6C0 的两个倍率，捕获参数后停止在绘图器入口。"""
        scales = []
        self.write(0x116A524, self.scene)
        self.stub(0xBA9E40, 2, cdecl=True)
        self.stub(0xBA9EB0, 1, cdecl=True)
        self.stub(0x54A6C0, 10, lambda c, a: scales.append([as_float(v) for v in a[3:5]]), cdecl=True)
        motion = self.motion + 0x200
        cache = motion + 0x6C
        self.write(cache, self.buffer)
        self.write(cache + 0x10, cache + 0x10 + 0x3F800000)
        for mirror in [0, 1]:
            self.call(0xAD5C70, motion, self.scene, 0, 0, mirror, cache)
        return scales

    def projectile(self, variant, first):
        """交错执行空中、命中或 STUCK、落地和再次回调，检验唯一发射器被清除。"""
        self.kind = 23066
        self.write(self.buffer, variant)
        self.invoke(0x368, self.buffer, 1)
        self.advance([0])
        if first == 'land':
            self.z = -2
            self.advance([1])
        self.invoke(0x25C, self.actor, self.buffer, int(first == 'stuck'))
        self.z = 0
        self.advance([2])
        self.invoke(0x25C, self.actor, self.buffer, 0)
        return dict(variant=variant, first=first, actions=self.motion_added, drops=self.drops,
                    freed=self.freed, remaining=self.read(self.obj + 0x87C), base=self.base_hits)

    def shutdown(self, kind, direction):
        """进入状态 4 后运行两组错时循环，直至原 +170 首次请求销毁。"""
        self.init(kind)
        self.direction = direction
        self.invoke(0x22C, 4, 0, 0, 0)
        table = self.obj + (0x89C if kind == 23063 else 0x8B0)
        scales = [as_float(self.read(self.read(table + i) + 4)) for i in [0, 4]]
        for t in [0, 69, 70, 79, 80, 169, 170, 279, 280, 369, 370]:
            self.advance([t])
            if self.finished:
                break
        first = [next(row for row in self.drops if row[1] == i) for i in range(9)]
        return dict(kind=kind, direction=direction, scales=scales, path=self.path,
                    first=first, deleted=self.finished, sounds=self.sounds)


def cadence(pvf, kind):
    """使首发时释放两次输入，延后回送，确认不提前改变下一次发射计划。"""
    m = Factory(pvf)
    parameters = m.init(kind)
    m.press(10, True, True)
    m.press(110, False, True)
    m.actor_now = 700
    m.direction = 0
    first = 500 if kind == 23065 else 0
    m.advance([0, 49, *range(50, first + 1, 50)])
    timer_before = m.read(m.obj + 0x884)
    frame = m.packets[0]
    after = m.receive(int(frame['payload'], 16))
    m.direction = 1
    m.actor_now = 1800
    m.advance([first + after[0] - 1, first + after[0]])
    m.controls = {m.obj}
    m.advance([first + 2 * after[0]])
    m.controls = {m.actor}
    m.advance([first + 2 * after[0] + 1, first + 3 * after[0]])
    return dict(parameters=parameters, before=timer_before, after=after, actions=m.motion_added,
                packets=m.packets, sounds=m.sounds, shots=m.shots, speeds=m.speed)


def build():
    """直接返回结构化原指令结果，脚本只写标准输出。"""
    raw, _, _, off = load_pe(ROOT / 'raw-exe/DNF.exe')
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    assert sha(raw) == EXE_HASH
    scripts = [obj['path'] for obj in registry(pvf, 'passiveobject/passiveobject.lst')
               if obj['id'] in TABLE]
    scripts += [SKL] + [BASE + 'particle/' + s + '.ptl' for s in
                       ('lanternfactorydestroy', 'frostspindestroy', 'frostspinobjectdestroy')]
    m = Factory(pvf)
    keys = [m.press(10, True, True, 2), m.press(20, False, False),
            m.press(30, True, True), m.press(80, False, True)]
    samples = [m.ratio(t) for t in [80, 300, 999, 1000, 1030, 1031, 1080, 1081]]
    pulses = Factory(pvf)
    pulses.init(23063)
    pulses.advance([0])
    pulses.pulse(50)
    draw = pulses.pulse_output()
    return dict(exe=sha(raw), pvf=sha(pvf.data), version=pvf.version,
                ranges={k: [hex(a), hex(b), sha(raw[off(a):off(b)])] for k, (a, b) in RANGES.items()},
                files={p: sha(pvf.read(p)) for p in scripts}, keys=keys, samples=samples,
                draw=draw, pulse=[pulses.pulse(t) for t in [0, 50, 100, 150, 200]],
                lantern=cadence(pvf, 23063), frost=cadence(pvf, 23065),
                projectile=[Factory(pvf).projectile(i, first) for i in range(3)
                            for first in ['attack', 'stuck', 'land']],
                exit=[Factory(pvf).shutdown(i, d) for i in (23063, 23065) for d in (0, 1)])


if __name__ == '__main__':
    print(json.dumps(build(), ensure_ascii=False, indent=2))
