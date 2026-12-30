"""在隔离 CPU 上执行 Citris-60 伊凡的构造初始化、追击移速、AI、受击判定及两批绘制。"""
import struct
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EIP,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_game_windows_exe import OriginalGameWindows
from reference_skill_exe import OriginalSkills
from test_monster_health import OriginalHealth


class IvanSpeed(OriginalHealth):
    """使用原整数和浮点字段读写、模式出入回调及移动和攻击速度读取器。"""

    def __init__(self, table, index, params, move, attack):
        """提供 MOB 数值、攻击槽和 +268C 对象。隔离时钟、控制席发包、通知及普通型附加对象创建。"""
        super().__init__()
        self.write(self.obj, table)
        self.write(self.obj + 0x208, self.arr, self.arr + len(params) * 4)
        self.write(self.arr, *params)
        self.write(self.obj + 0x22dc, 4)
        self.write(self.obj + 0x2610, self.rows, self.rows + 0xc0)
        self.write(self.obj + 0x268c, self.tmp)
        self.field(self.rows, 1)
        self.field(self.rows + 0x60, 0)
        self.field(self.tmp + 0x70, 0)
        self.field(self.tmp + 0x78, 0)
        self.field(self.attr + 0x228, move)
        self.field(self.attr + 0x238, attack)
        self.cpu.mem_write(0x4a8e70, bytes.fromhex('31c0c3'))
        self.cpu.mem_write(0xb48ba0, bytes.fromhex('c20c00'))
        self.cpu.hook_add(UC_HOOK_CODE, self.skip_appendage, begin=0x84af0e, end=0x84af0e)
        bp = self.stack + 0x500
        self.write(bp + 8, index)
        self.cpu.reg_write(UC_X86_REG_EBP, bp)
        self.cpu.reg_write(UC_X86_REG_ESI, self.obj)
        self.execute(0x84a161, 0x84a196)
        self.initial = struct.unpack('<30i', self.cpu.mem_read(self.obj + 0x2460, 30 * 4))
        # 7B4B20 构造到 849F60 结束，只有 7B4EC0 的派生类再做伊凡专属覆盖。
        if self.read(table + 4) == 0x848cf0:
            return
        self.execute(0x84ad3a, 0x84ad63)
        self.execute(0x84af00, 0x84aff8)

    def skip_appendage(self, cpu, address, size, user):
        """略过普通型的 5EB1D0 创建和挂载，从原 +1D8 参数读取继续。"""
        cpu.reg_write(UC_X86_REG_EIP, 0x84af79)

    def change_mode(self, mode, base_rate=1.0):
        """执行 5009D0 的离开和进入，再以给定基础倍率重算一次属性，保留原单精度取整顺序。"""
        self.call(self.read(self.read(self.obj) + 0x618), self.obj, mode)
        assert self.read(self.obj + 0x22dc) == mode
        self.field(self.attr + 0x230, base_rate)
        self.field(self.attr + 0x240, 1.0)
        self.call(0x5bb320, self.read(self.obj + 0x268c), self.attr)
        delta = self.call(0x402180, self.tmp + 0x70)
        rate = self.call(0x402180, self.attr + 0x230)
        slots = tuple(self.call(0x402180, self.rows + n) for n in (0, 0x60))
        return (struct.unpack('<i', struct.pack('<I', delta))[0],
                struct.unpack('<f', struct.pack('<I', rate))[0],
                self.call(0x4c94b0, self.attr), self.call(0x4c4570, self.attr), slots)


class IvanDefense(OriginalSkills):
    """复用双份整数池。保留原虚表、402180、5067A0、受击及抓取判定的完整指令。"""

    def __init__(self):
        """提供活体、可抓、具备受击和倒地动作的目标，附加状态和攻击属性列表为空。"""
        super().__init__()
        self.source = self.actor + 0x4000
        self.info = self.source + 0x234  # +1A8 → 43E3B0
        self.output = self.actor + 0x6000
        head = self.actor + 0x5000
        self.write_i(self.info + 0x40, head)
        self.write_i(head, head)
        self.write_i(self.actor + 0x1b90, self.actor + 0x5100)
        self.write_i(self.actor + 0x1b00, self.actor + 0x5200)
        self.write_i(self.actor + 0x1b08, self.actor + 0x5300)
        self.write_i(self.actor + 0x1f0, 1)
        self.write_i(self.actor + 0x480, 1)
        self.protect(self.actor + 0x1f58, 1)
        self.protect(self.actor + 0x1e18, 0)
        self.protect(self.actor + 0x1e20, 0)

    def select(self, index, table):
        """仅执行 84AD00 中按模板编号写入 +3064 的分支，在分配服装前停止。"""
        self.write_i(self.actor, table)
        self.write_i(self.source, table)
        self.protect(self.actor + 0x211c, 0)
        bp = self.actor + 0x7000
        self.write_i(bp + 8, index)
        self.cpu.reg_write(UC_X86_REG_ESI, self.actor)
        self.cpu.reg_write(UC_X86_REG_EBP, bp)
        self.cpu.emu_start(0x84ad3a, 0x84ad63, count=16)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0x84ad63
        return self.read_i(self.actor + 0x3064)

    def response(self, percent):
        """调用实际 +32C，独立读取返回的防御类型和传址的伤害百分比。"""
        self.write_i(self.output, percent)
        entry = self.read_i(self.read_i(self.actor) + 0x32c)
        kind = self.call(entry, [self.output, self.source], self.actor)
        return kind, self.read_i(self.output)

    def reaction(self, kind, ignore):
        """4BE4D2 重新查询 +32C，4BE4F3 按 ATK 的 +194 判断能否打断霸体。"""
        self.write_i(self.info + 0xec, kind)
        self.protect(self.info + 0x194, ignore)
        return self.call(0x4be410, [self.output, self.output + 4, self.source], self.actor)

    def can_grab(self):
        """带攻击来源执行 4BC280，包含 4BC2DD 对防御类型和百分比的复查。"""
        return self.call(0x4bc280, [self.source, 1], self.actor) & 0xff


class Ivan:
    """只替换基类、对象查询、随机时钟及提交边界，保留原分支、插值和三角函数。"""

    def __init__(self):
        """构造共享虚表和攻击来源，+1C0 保留原 4F8D30 的对象标志及运动实例判定。"""
        m = self.m = OriginalGameWindows()
        self.events = []
        obj = self.obj = m.manager
        table, self.source, self.owner, motion = [obj + n for n in (0x4000, 0x6000, 0x7000, 0x8000)]
        m.write(obj, table)
        m.write(self.source, table)
        m.write(self.owner, table)
        m.write(self.source + 0xc8, motion)
        m.write(obj + 0xd8, obj + 0x9000)
        m.write(table + 0x1c0, 0x4f8d30)
        # DFE364 的 +634 计算两列，+638 按差值写回，+6E4 修改选敌参数。
        for slot in (0x634, 0x638, 0x6e4):
            m.write(table + slot, m.read(0xdfe364 + slot))
        self.slots = {}
        for slot, size in ((0x23c, 0), (0x618, 4), (0x100, 0), (0x2b8, 0), (0x98, 0),
                           (0x240, 0), (0x244, 0), (0x56c, 8), (0x2c, 4),
                           (0x6e0, 8), (0x118, 16), (0x2cc, 52), (0x60, 0), (0x67c, 0)):
            pc = m.stop + 0x10 + slot
            self.slots[pc] = slot
            m.write(table + slot, pc)
            self.stub(pc, size)
        for pc, size in ((0x50c3f0, 16), (0x571010, 4), (0x50b180, 0), (0x92b830, 0), (0x4c35d0, 8), (0xb48b70, 16),
                         (0x5052d0, 16), (0xad7f30, 28), (0xad8760, 40), (0xbc3b90, 0),
                         (0x848530, 12), (0x4a8fc0, 0), (0xb48ba0, 12), (0xc5ba03, 0),
                         (0x505b80, 4), (0x404540, 4), (0x501530, 8), (0x4a8e70, 0),
                         (0x548e20, 8), (0x50ef20, 16), (0x402180, 0), (0xb48bc0, 12)):
            self.stub(pc, size)
        m.call(0x8483b0, obj)
        m.call(0x848820, obj)

    def stub(self, pc, size):
        """按原被调者的栈清理约定记录输入。"""
        self.m.cpu.mem_write(pc, bytes((0xc2, size, 0)))
        self.m.cpu.hook_add(UC_HOOK_CODE, self.capture, begin=pc, end=pc)

    def capture(self, cpu, pc, size, data):
        """提供抽取值、角色类型和对象属性，记录原函数发出的模式、通知和两类绘制。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        this = cpu.reg_read(UC_X86_REG_ECX)
        m = self.m
        slot = self.slots.get(pc)
        result = 0
        if slot == 0x618:
            self.events.append(('mode', m.read(sp + 4)))
        elif slot == 0x60:
            result = self.obj
        elif slot == 0x2cc:
            self.events.append(('create', *(m.read(sp + i * 4) for i in (1, 2, 7))))
        elif slot == 0x67c:
            self.events.append(('retire',))
        elif pc == 0x548e20:
            self.events.append(('shake', m.read(sp + 4), m.read(sp + 8)))
        elif pc == 0xb48bc0:
            self.events.append(('immediate', m.read(sp + 4)))
        elif pc == 0x402180:
            result = self.attack
        elif pc == 0x50c3f0:
            result = self.nearby
        elif pc == 0x571010:
            result = self.members
        elif pc == 0x4a8fc0:
            result = self.protected
        elif pc == 0x4a8e70:
            result = self.local
        elif slot == 0x2b8:
            result = self.owner
        elif slot == 0x98:
            result = self.distance if this == self.owner else 0
        elif slot == 0x240:
            result = self.hp
        elif slot == 0x244:
            result = 100
        elif slot == 0x2c:
            result = int(m.read(sp + 4) == 0x21)
        elif slot == 0x100:
            result = m.read(self.obj + 0xd8)
        elif pc == 0xc5ba03:
            result = {0xfdf378: self.fighter, 0xfe3074: self.ball}[m.read(sp + 16)]
        elif pc == 0x92b830:
            result = next(self.rolls, 99)
        elif pc == 0xbc3b90:
            result = self.age
        elif pc == 0xb48b70:
            self.events.append(('notify', *(m.read(sp + i * 4) for i in range(1, 5))))
        elif pc == 0xad8760:
            self.events.append(('outfit', *(m.read(sp + i * 4) for i in range(2, 11))))
        elif pc == 0xad7f30:
            self.events.append(('body', *(m.read(sp + i * 4) for i in range(1, 8))))
        cpu.reg_write(UC_X86_REG_EAX, int(result))

    def run(self, captain, *, hit=False, hp=100, distance=0, projectile=False, fighter=False,
            ball=False, mode=4, layer=None, age=0, target=True, protected=False,
            nearby=0, members=1, initialized=True):
        """使用同一目标分别执行自动判定、受击判定或指定批次绘制。"""
        self.events.clear()
        self.age, self.distance, self.hp, self.fighter, self.ball = age, distance, hp, fighter, ball
        self.protected = protected
        self.rolls = iter([0, 7] if layer is not None else [])
        m, obj = self.m, self.obj
        m.write(obj + 0x3064, int(captain), 220, 50)
        m.write(obj + 0x8078, int(projectile))
        m.write(obj + 0x2430, self.owner if target else 0)
        m.write(obj + 0x22dc, mode)
        # 510C5C 初始为 -1。不得将这两列当作速度直接清零。
        m.write(obj + 0x261c, 0xffffffff, 0xffffffff)
        if initialized and layer is None and not hit:
            self.nearby, self.members = nearby, members
            row = obj + 0xe000
            m.call(m.read(m.read(obj) + 0x634), obj, row, row + 4)
            m.call(m.read(m.read(obj) + 0x638), obj, m.read(row), m.read(row + 4),
                   0xffffffff, 0xffffffff)
        if layer is not None:
            m.call(0x848870, obj, layer, 100, 200, 0)
        elif hit:
            m.call(0x848b20, obj, self.source, 0, 0)
        else:
            m.call(0x849a20, obj)
        return self.events.copy()

    def notify(self, command, level, *, kind=0, local=True, age=1000, parent=False):
        """执行 849060 和父类 848CF0，仅替换外部接口及双份状态池。"""
        self.age, self.local, self.rolls = age, local, iter([])
        self.events.clear()
        m, obj = self.m, self.obj
        manager = obj + 0xa000
        m.write(0x1298bc8, manager)
        m.write(manager + 0x44, obj + 0xb000, obj + 0xc000)
        m.write(obj + 0x305c, level)
        m.write(obj + 0x2268, kind)
        m.write(obj + 0x301c, 0)
        m.write(obj + 0xd000, command)
        m.call(0x848cf0 if parent else 0x849060, obj, obj + 0xd000)
        return self.events.copy()

    def attack_slot(self, slot):
        """执行 849E50 和 849B90，分别捕获延时和即时通知。"""
        self.attack = slot
        self.events.clear()
        self.m.call(0x849e50, self.obj, 8, 0, 0, 0)
        return self.events.copy()
