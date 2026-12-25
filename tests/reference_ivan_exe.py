"""在隔离 CPU 上执行 Citris-60 伊凡的构造初始化、AI、受击判定及两批绘制。"""
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESP
from reference_game_windows_exe import OriginalGameWindows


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

    def notify(self, command, level, *, kind=0, local=True, age=1000):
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
        m.call(0x849060, obj, obj + 0xd000)
        return self.events.copy()

    def attack_slot(self, slot):
        """执行 849E50 和 849B90，分别捕获延时和即时通知。"""
        self.attack = slot
        self.events.clear()
        self.m.call(0x849e50, self.obj, 8, 0, 0, 0)
        return self.events.copy()
