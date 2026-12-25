"""以本地映像的数表、能力、难度、角色修正和血条入口核对 Rust 样本。"""
import json
import re
import struct
import unittest

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP,
                               UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_FPCW)
from test_monster_control import DATA, OriginalMaster
from test_dungeon import Archive, PVF

FIXTURE = DATA.with_name("monster-health.json")


class OriginalHealth(OriginalMaster):
    """用两份独立数值存储区运行 926BE0、925B60、9289E0、925800、925790。"""

    def __init__(self):
        """替换世界、模板和已装入的数据容器，保留原版字段读取、写回和整数转换。"""
        super().__init__()
        self.attr, self.mob, self.rows, self.tmp = 0x2060000, 0x2061000, 0x2062000, 0x206a000
        self.a, self.b = 0x2090000, 0x20a0000
        self.write(0x1298bc8, self.module, 0)
        self.write(self.module + 0x44, self.a, self.b)
        self.cpu.reg_write(UC_X86_REG_FPCW, 0x27f)
        # 恢复父类为控制者测试替换的 402180，读取与写回都走真实的双份字段。
        from exe_disasm import load_pe, ROOT
        raw, _, _, off = load_pe(ROOT / 'raw-exe/DNF.exe')
        self.cpu.mem_write(0x402180, raw[off(0x402180):off(0x402180) + 0x61])
        self.cpu.mem_write(0x43fbb0, bytes.fromhex('31c0c3'))
        self.write(self.table + 0x368, self.tmp)
        self.cpu.mem_write(self.tmp, b'\xb8' + struct.pack('<I', self.attr) + bytes.fromhex('c20400'))
        self.slot = 0

    def field(self, addr, value):
        """安装一个整数或单精度字段，供原指令读取和覆盖。"""
        if isinstance(value, float):
            value = struct.unpack('<I', struct.pack('<f', value))[0]
        self.write(addr, addr + self.slot, self.slot)
        for base in self.a, self.b:
            p = base + self.slot * 4
            self.write(p, p ^ value)
        self.slot += 1

    def execute(self, start, end, *args):
        """运行到指定的分支交汇点，不执行之后与样本无关的属性。"""
        self.write(self.stack, self.stop, *args)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.emu_start(start, end, count=100000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == end

    def base(self, rows, table, level, limits, *, dungeon=-1, declared=None):
        """实际查找 MOB 指定表中的等级行，读出 HP。输入按 90B4E0 的字段顺序。"""
        self.write(0x114d7c8, self.tmp + 0x100)
        self.write(self.tmp + 0x104 + table * 16, self.rows, self.rows + len(rows)*192)
        for n, row in enumerate(rows):
            for j, col in enumerate((0, 5, 6, 1, 2, 3, 4, 7, 8, 9, 10)):
                self.field(self.rows + n * 192 + j * 8, row[col])
        self.field(self.mob + 0x3ec, table if declared is None else declared)
        self.field(self.mob + 0x444, limits[0])
        self.field(self.mob + 0x44c, limits[1])
        for j in range(0, 0x570, 8):
            self.field(self.attr + j, 1.0 if j == 16 else 0)
        # 已初始化空属性，从 7A3330 后开始，停在 MP 复制之前。
        self.cpu.reg_write(UC_X86_REG_EBP, self.stack + 0x800)
        self.cpu.reg_write(UC_X86_REG_EDI, self.attr)
        self.write(self.stack + 0x808, self.mob, self.attr, level, dungeon)
        self.execute(0x926bf3, 0x926e61)
        return self.hp()

    def hp(self):
        """读取 +244，含最终属性层的倍率和向零转换。"""
        return self.call(0x7a6d60, self.obj)

    def modify(self, mods, boss):
        """执行属性编号和运算符分派，保留 HP MAX BOSS 对 HP MAX 的替换。"""
        v = self.tmp + 0x400
        self.write(self.obj + 0x2420, v, v + len(mods)*24)
        for j, row in enumerate(mods):
            for k, val in enumerate(row):
                self.field(v + 24*j + k*8, val)
        self.call(0x925b60, 0, self.obj + 0x241c, self.attr, int(boss))
        return self.hp()

    def difficulty(self, difficulty, level, global_rate, level_rate, override=None):
        """有 DGN 行时运行 928A30，否则让 929097 自行回退至等级行。"""
        v = self.tmp + 0x1000
        self.field(0x114eb90 + difficulty*8, global_rate)
        if override is None:
            self.write(0x114ee54 + 16*difficulty, v + 0x100, v + 0x100 + 16*level)
            self.write(v + 0x100 + (level-1)*16 + 4, v + 0x800, v + 0x868)
            self.field(v + 0x820, level_rate)
            end = 0x928154
        else:
            self.write(v + 4, v + 0x100, v + 0x1d0)
            self.write(v + 0x144, v + 0x800, v + 0x820)
            self.field(v + 0x800 + difficulty*8, override)
            end = 0x928aa8
        self.execute(0x9289e0, end, difficulty, self.attr, level, v)
        return self.hp()

    def role(self, kind, undead):
        """分别执行精英与领主的基础生命修正，再按最终类别重算读取一次。"""
        if kind == 3:
            self.call(0x925790, 0, self.attr)
        elif kind in (1, 2):
            self.execute(0x925800, 0x925950, 4, kind, self.tmp, self.attr)
        if undead:
            self.call(0x4bd2f0, self.obj, 7, self.attr)
        return self.hp()

    def party(self, members):
        """按四个席位计数并运行 4953C1 的完整多人分支，返回两项写入及实际生命。"""
        v = self.tmp + 0x2000
        self.write(v + 16, *([self.obj]*members + [0]*(4-members)))
        count = self.call(0x571010, v, 0)
        self.field(self.obj + 0x2558, 300)
        self.write(self.obj + 0x25b0, 60)
        self.cpu.reg_write(UC_X86_REG_EBP, self.stack + 0x800)
        self.write(self.stack + 0x800 - 0x34, count)
        self.cpu.reg_write(UC_X86_REG_ESI, self.obj)
        self.cpu.reg_write(UC_X86_REG_EAX, count)
        self.execute(0x4953c1, 0x49545b)
        return [count, self.call(0x402180, self.obj + 0x2558), self.read(self.obj + 0x25b0), self.hp()]

    def extent(self, basis, current):
        """模拟地下城模块的 +8C，直接执行原基准等级、最大宽度和当前宽度分支。"""
        v = self.tmp + 0x3000
        self.write(0x108bdd8, v)
        self.field(v + 0x18, 3)
        self.write(v + 0x94, v + 0x100)
        self.field(v + 0x1b8, basis)
        self.write(self.module + 0x100 + 0x8c, v + 0x400)
        self.cpu.mem_write(v + 0x400, b'\xb8' + struct.pack('<I', v) + b'\xc3')
        self.write(v + 0x84c, 475)
        self.write(v + 0x520, self.obj)
        self.write(v + 0x5c8, v + 0x900)
        self.write(v + 0x900, v + 0x900)
        self.write(self.table + 0x240, v + 0x410)
        self.cpu.mem_write(v + 0x410, b'\xb8' + struct.pack('<I', current) + b'\xc3')
        self.cpu.reg_write(UC_X86_REG_EBP, self.stack + 0x800)
        self.cpu.reg_write(UC_X86_REG_EDI, self.obj)
        self.cpu.reg_write(UC_X86_REG_ESI, v)
        self.execute(0xa4ee1b, 0xa4eeec, self.stack + 0x808)
        return [self.read(v + x) for x in (0x5c0, 0x5bc, 0x5d0)]


    def frame(self, kind, width):
        """记录 A4F5F9 到 A4F6FD 的裁剪矩形、底图和端盖绘制参数。"""
        from unicorn import UC_HOOK_CODE
        c = self.cpu
        out = []

        def observe(cpu, address, size, user):
            """只采集进入图像后端时的实参，IMG 引用由帧号表示。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            out.append([self.read(sp+4*i) for i in range(1, 5 if address == 0x401280 else 4)])

        for address, code in ((0x401280, 'c3'), (0x4012d0, 'c3'), (0xbac6e0, '8b442404c20400'),
                              (0xbcbaf0, 'c20c00')):
            c.mem_write(address, bytes.fromhex(code))
        for address in (0x401280, 0xbcbaf0):
            c.hook_add(UC_HOOK_CODE, observe, begin=address, end=address)
        v = self.tmp+0x3000
        self.write(v+0x524, kind)
        self.write(v+0x5bc, width)
        c.reg_write(UC_X86_REG_ESI, v)
        self.execute(0xa4f5f9, 0xa4f6fd)
        return out


def abilities(text):
    """从独立读取的 MOB 声明中按 FED140 的顺序取十进制参数和操作符。"""
    names = ['ATTACK_SPEED', 'MOVE_SPEED', 'PHYSICAL_ATTACK', 'PHYSICAL_DEFENSE',
             'MAGICAL_ATTACK', 'MAGICAL_DEFENSE', 'EQUIPMENT_PHYSICAL_ATTACK',
             'EQUIPMENT_PHYSICAL_DEFENSE', 'EQUIPMENT_MAGICAL_ATTACK',
             'EQUIPMENT_MAGICAL_DEFENSE', 'HP MAX', 'HIT_RECOVERY', 'STUCK', 'HP MAX BOSS']
    rows = re.findall(r'\x60\[([^\]]+)\]\x60\s+\x60([*+])\x60\s+(-?\d+)',
                      text.split('[ability category]')[1].split('[/ability category]')[0])
    return [(names.index(tag), int(op == '*'), int(n)) for tag, op, n in rows]


def samples():
    """真实脚本和通知字段组合。覆盖低于模板等级、不死族、两档精英及领主专用数值。"""
    pvf = Archive.open(PVF)

    def read(path):
        """按脚本编码读取本地 PVF。"""
        return pvf.read(path).decode('cp949', 'replace')

    paths = {int(i): 'monster/' + path for i, path in
             re.findall(r'(\d+)\s+\x60([^\x60]+)\x60', read('monster/monster.lst'))}
    raw = list(map(int, read('monster/monsterbaseparameter.tbl').split()))
    rows = [raw[i:i+11] for i in range(0, len(raw), 11)]
    rates = read('monster/monsterapcdifficultybonus.tbl')
    common = list(map(float, rates.split('[normal]')[0].split()))
    custom = read('dungeon/impossible/goblinkingdom.dgn').split('[monster difficulty bonus]')[1].split()
    result = []
    for index, level, kind, difficulty, basis, override in [
        (1, 1, 0, 0, 1, False), (1, 1, 1, 0, 1, False), (1, 1, 2, 0, 1, False),
        (2, 1, 3, 0, 1, False), (11, 2, 3, 0, 2, False), (400, 38, 1, 1, 37, False),
        (56038, 30, 0, 2, 30, False), (56038, 30, 3, 3, 30, False), (400, 39, 3, 1, 38, True),
    ]:
        mob = read(paths[index])
        limits = list(map(int, mob.split('[level]')[1].split()[:2]))
        mode = ['normal', 'expert', 'master', 'king'][difficulty]
        level_row = rates.split(f'[{mode}]')[1].split()[(level-1)*14:level*14]
        assert int(level_row[0]) == level
        s = OriginalHealth()
        base = s.base(rows, 0, level, limits)
        modified = s.modify(abilities(mob), kind == 3)
        dgn = float(custom[16+difficulty]) if override else None
        scaled = s.difficulty(difficulty, level, common[16+difficulty], float(level_row[5]), dgn)
        hp = s.role(kind, '[undead]' in mob.split('[category]')[1].split('[/category]')[0])
        party = [s.party(count) for count in range(1, 5)] if index == 1 and kind == 0 else []
        gauge = s.extent(basis, hp//2)
        frame = s.frame(kind, gauge[1])
        result.append(dict(index=index, level=level, kind=kind, difficulty=difficulty, basis=basis, override=dgn,
                           base=base, modified=modified, scaled=scaled, hp=hp, party=party, gauge=gauge, frame=frame))
    return result


class MonsterHealth(unittest.TestCase):
    """共享样本反复通过同版本原指令，Rust 则直接从 PVF 生成结果。"""

    def test_boss_name(self):
        """保留怪物虚表、身高、类型分支及绘制实参，仅替代字符串格式化和图形后端。"""
        s = OriginalHealth()
        cpu = s.cpu
        s.write(s.obj, 0xdfc77c)
        s.field(s.obj + 0x2134, 0)
        s.write(s.obj + 0x15c, 64)
        s.write(s.obj + 0x2268, 3)
        cpu.reg_write(UC_X86_REG_EBX, s.obj)
        s.execute(0x51142a, 0x511481)
        self.assertEqual(cpu.mem_read(s.obj + 0x2410, 8), bytes.fromhex('00 01 b400 0100 01 00'))
        entry = s.read(s.read(s.obj) + 0x574)
        self.assertEqual(entry, 0x503ef0)
        cpu.reg_write(UC_X86_REG_ECX, s.obj)
        s.execute(entry, 0x503fcb, 320, 320)
        self.assertEqual(cpu.reg_read(UC_X86_REG_ECX), s.obj + 0x1dc)
        # 跳过取名与 %s 格式化，以非空字符串进入原版样式和文字调用。
        self.assertEqual(cpu.mem_read(0xd0b7b8, 6), '%s\0'.encode('utf-16le'))
        buf = cpu.reg_read(UC_X86_REG_EBP) - 0xe4
        s.write(buf, 1)
        s.write(0x116a524, s.tmp)
        s.write(s.tmp, s.tmp + 0x100)
        cpu.emu_start(0x503fea, 0x5040dc, count=32)
        sp = cpu.reg_read(UC_X86_REG_ESP)
        self.assertEqual(s.read(sp), s.obj + 0x2410)
        cpu.reg_write(UC_X86_REG_ESP, sp + 4)
        cpu.emu_start(0x5040df, 0x5040f7, count=32)
        sp = cpu.reg_read(UC_X86_REG_ESP)
        self.assertEqual(struct.unpack('<ii4sI', cpu.mem_read(sp, 16)),
                         (245, 226, bytes.fromhex('ff00f0ff'), buf))

    def test_original(self):
        """核实基础表、修正顺序、组队写入和血条几何参数。"""
        rows = samples()
        self.assertEqual(rows, json.loads(FIXTURE.read_text('utf8')))
        self.assertEqual(rows[0]['party'], [[1, 300, 60, 44], [2, 350, 67, 44],
                                            [3, 400, 74, 44], [4, 450, 81, 44]])
