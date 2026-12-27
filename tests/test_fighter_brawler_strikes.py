"""本地 Citris-60 CNFighter 三个缓存分支和 21013 的定点数据。"""
import hashlib
import json
import re
import struct
import unittest
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_ESI, UC_X86_REG_EBP,
    UC_X86_REG_ESP, UC_X86_REG_EIP, UC_X86_REG_EDI, UC_X86_REG_EBX,
)
from test_fighter_strikes import StrikeOracle, Archive, ROOT, dungeon_data, weapon_rows
from test_fighter_brawler import cargo
from reference_fighter_brawler_web import web_cases
from reference_game_windows_exe import OriginalGameWindows

REPORT = ROOT / 'docs/pvf-script/evidence/fighter-brawler-strikes.json'


class BrawlerOracle(StrikeOracle):
    """用原 x86 入口消费真实 SKL 列。装备伤害函数在返回边界提供未修正列值。"""

    def __init__(self):
        """替代外部数值、缓存向量及资源，保留 x87 概率写入、触点和缓冲序列化。"""
        super().__init__()
        self.named = self.armor = self.back = False
        self.named_query = self.m.stop + 0x920
        self.mob_query = self.m.stop + 0x930
        self.m.write(self.table + 0x630, self.named_query)
        self.m.write(self.table + 0x2c, self.mob_query)
        # 5D0348 的 +1DC 无栈参数，嵌套调用时须保留 +30 自己的返回地址。
        self.m.cpu.mem_write(self.m.read(self.table+0x1dc), b'\xc3')
        # 6E0D06 的零是 4D9B00 第五参。4D9B1E 的原返回指令清理 20 字节。
        self.m.cpu.mem_write(0x4d9b00, b'\xc2\x14\x00')
        for address, code in [(0x562760, 'c21800'), (0x557BF0, 'c3'), (0x43A310, 'c3'),
                              (0x402320, 'c20400'), (0x476490, 'c20400'),
                              (self.named_query, 'c3'), (self.mob_query, 'c20400'),
                              (0x470BD0, 'c20400'), (0x4F9880, 'c3'),
                              (0x4020F0, 'c3'), (0x4FA3A0, 'c3')]:
            self.m.cpu.mem_write(address, bytes.fromhex(code))
        for start, count in [(0x36a8, 3), (0x39bc, 2), (0x39d8, 2)]:
            self.m.write(self.actor+start, *(self.animation+4*i for i in range(count)))

    def record(self, cpu, address, size, user):
        """保存 562760 最后一个参量和 4FA3A0 的模板、伤害、位置、方向及附加区。"""
        super().record(cpu, address, size, user)
        sp = cpu.reg_read(UC_X86_REG_ESP)
        if address == self.named_query:
            cpu.reg_write(UC_X86_REG_EAX, int(self.named))
        if address == self.mob_query:
            cpu.reg_write(UC_X86_REG_EAX, 1)
        if address == 0x470BD0:
            assert self.m.read(sp+4) == 18
            cpu.reg_write(UC_X86_REG_EAX, int(self.armor))
        if address == 0x4F9880:
            cpu.reg_write(UC_X86_REG_EAX, int(self.back))
        if address == 0x562760:
            column = self.m.read(sp+4)
            self.columns.append(['562760', column, self.m.read(sp+24)])
            cpu.reg_write(UC_X86_REG_EAX, self.values[column])
        if address == 0x4FA3A0:
            args = [self.m.read(sp+4*i) for i in range(2, 12)]
            assert args[5] == 4 and args[7] == 12
            self.packets.append(dict(args=args[:6], data=bytes(cpu.mem_read(args[8], args[7])).hex()))

    def execute(self, start, end, obj):
        """对独立回调重建调用者栈帧。"""
        m = self.m
        for reg, val in [(UC_X86_REG_ESI, self.actor), (UC_X86_REG_ECX, obj),
                         (UC_X86_REG_EBP, m.stack+0x400), (UC_X86_REG_ESP, m.stack)]:
            m.cpu.reg_write(reg, val)
        m.cpu.emu_start(start, end, count=2000)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == end

    def brick(self):
        """4FF050/80/B0 在同一触点取中心。非控制席、重复触点不发布 15。"""
        m = self.m
        m.write(m.stack+0x40c, self.arguments)
        for i, n in enumerate([439, 221, 20, 31, 17, 29]):
            m.cpu.mem_write(self.arguments+8*i, struct.pack('<f', n))
        for controls in (False, True):
            self.controls = controls
            m.cpu.mem_write(self.actor+0x36a1, b'\x00')
            for _ in range(2):
                self.execute(0x6e0c1d, 0x6e0d3e, self.actor)
            assert len(self.packets) == int(controls)
        return self.packets[0]

    def web(self):
        """5D0310 未激活和已激活分别改写同一个伤害字段。"""
        m = self.m
        rows = []
        for enabled in (0, 1):
            m.write(self.arguments+0x70, self.actor, enabled)
            m.write(m.stack+4, self.arguments+0x100)
            m.write(self.arguments+0x100, 991)
            self.execute(0x5d0310, 0x5d0383, self.arguments)
            rows.append(m.read(self.arguments+0x100))
        # 578FA4 的类别 0 无替换上限。原虚表和 4C5DB0 传入相同的伤害指针。
        assert m.read(0xfd63d8) == 0
        first, second = self.arguments, self.arguments+0x200
        manager, vector, damage = first+0x300, first+0x320, first+0x100
        for entry in (first, second):
            m.write(entry, 0xdcf794)
            m.write(entry+0x50, 1)
            m.write(entry+0x70, self.actor, 1)
        m.write(manager+4, vector, vector+8)
        m.write(vector, first, second)
        m.write(damage, 991)
        m.write(m.stack+4, damage, self.actor)
        self.execute(0x4c5db0, 0x4c5e22, manager)
        rows.append(m.read(damage))
        return rows

    def back_chance(self):
        """背击和正面交替送入 6DF0D4，查原始几率是否每目标复原。"""
        result = []
        for self.back in (True, False):
            self.m.cpu.reg_write(UC_X86_REG_EDI, self.actor)
            self.execute(0x6df0d2, 0x6df123, self.actor)
            result.append(struct.unpack('<f', self.m.cpu.mem_read(self.actor+0x288, 4))[0])
        return result

    def sting(self):
        """6E1159 经原分类顺序选择参数，取构造附加对象前的 EBX 时长。"""
        m = self.m
        m.write(m.stack+0x400-0x14, self.skill)
        m.write(m.stack+0x400-0x1c, self.actor)
        result = {}
        for name, hell, self.named, kind, self.armor in [
            ('normal', 0, False, 0, False), ('human', 0, False, 0, True),
            ('boss', 0, False, 3, True), ('apc', 0, False, 8, True),
            ('named', 0, True, 3, True), ('hell', 1, True, 3, True),
        ]:
            m.write(self.actor+0x26bc, hell)
            m.write(self.actor+0x2268, kind)
            m.cpu.reg_write(UC_X86_REG_EDI, self.actor)
            m.cpu.reg_write(UC_X86_REG_EBX, self.level)
            before = len(self.columns)
            self.execute(0x6e1159, 0x6e123f, self.actor)
            result[name] = [m.cpu.reg_read(UC_X86_REG_EBX), self.columns[before:]]
        return result

    def sample(self, entry, end, skill):
        """读取原动作、图层、攻击和异常参数。"""
        row = self.run(entry, end, skill)
        m = self.m
        row['status'] = [struct.unpack('<f', m.cpu.mem_read(self.actor+0x288, 4))[0],
                         m.read(self.actor+0x2a0), m.read(self.actor+0x2d0)]
        if skill == 60:
            row['object'] = self.brick()
            row['back_front'] = self.back_chance()
        if skill == 75:
            row['recovery_duration'] = self.sting()
        if skill == 52:
            row['damage'] = self.web()
        return row


def brawler_weapons(pvf):
    """原有六件武器的 EQU 和 LAY 均保留独立帧数，ThrowWeb 的第二个武器层只有 11 帧。"""
    def source(path):
        """去掉旧脚本中的重复回车。"""
        return pvf.read(path).decode('cp949', 'replace').replace('\r', '')

    result = weapon_rows(pvf)
    lst = source('equipment/equipment.lst')
    for row in result:
        equ = 'equipment/' + re.search(r'^' + str(row['id']) + r'\s+`([^`]+)`', lst, re.M)[1]
        layers = re.findall(r'\[layer variation\]\n\d+\n`([^`]+)`\n<include> `([^`]+)`', source(equ))
        assert len(layers) == 2
        for i, (folder, lay) in enumerate(layers):
            motions = re.findall(r'`%s/([^/`]+\.ani)`', source(lay).split('[etc motion]')[1], re.I)
            times = row['layers'][folder] = []
            for index in (19, 35, 36):
                name = motions[index].lower()
                path = equ.rsplit('/', 1)[0] + '/' + folder + '/' + name
                times.append(struct.unpack_from('<H', pvf.read(path))[0])
                body = pvf.read('character/fighter/animation/' + name)
                assert times[-1] + (index == 35 and i == 1) == struct.unpack_from('<H', body)[0]
    return result


def pull_rows():
    """5D0570 保留牵引阶段字段、43F720 与保存目标状态的分支。时钟和地图通行由外部样本输入。"""
    m = OriginalGameWindows()
    vtable, actor, target, binding, clock = (m.manager+i*0x1000 for i in range(5))
    for i, (slot, code) in enumerate([
            (0x23c, '8b4104c3'), (0x100, '8b410cc3'), (0x434, '8b4110c20400'),
            (0x98, '8b4114c3'), (0x9c, '8b4118c3'), (0xb8, '8b4138c20c00'),
            (0x2a0, '8b442404894104c21400'), (0x88, '8b5424048b44240889449114c20800'),
            (0x40, '31c0c3'), (0x44, '31c0c3'), (0x64, '8b442404894108c20400')]):
        stub = m.stop+0x100+i*0x20
        m.write(vtable+slot, stub)
        m.cpu.mem_write(stub, bytes.fromhex(code))
    for address, code in [(0x470bd0, '8b4130c20400'), (0x4d9a80, '8b4118c3'),
                          (0xad6f00, '8b411cc20400'), (0x5d0750, 'c20800')]:
        m.cpu.mem_write(address, bytes.fromhex(code))
    rows = {}
    for name, goal, bound, fixture, passable, state in [
            ('right', 450, 1, 0, 1, 43), ('left', 350, 1, 0, 1, 43),
            ('blocked', 450, 1, 0, 0, 43), ('fixture', 450, 1, 1, 1, 43),
            ('resisted', 450, 0, 0, 1, 43), ('exit', 450, 1, 0, 1, 0)]:
        m.write(actor, vtable, state, 0, clock)
        m.write(target, vtable, 0, 0, 0, bound, 600, 220)
        m.write(target+0x30, fixture, 0, passable)
        m.write(binding, vtable, target, 1)
        m.write(binding+0x70, 0, 0, goal, 230, 0, actor, 0)
        trace = rows[name] = []
        for frame, elapsed in [(6, 90), (7, 100), (7, 150), (8, 200)]:
            m.write(clock+0xf8, frame)
            m.write(clock+0x18, elapsed, 200)
            m.call(0x5d0570, binding)
            trace.append([m.read(target+i) for i in (4, 0x14, 0x18)] + [m.read(binding+8)])
            if not trace[-1][-1]:
                break
    return rows


def collect():
    """使用本地样本的初级、中间级和本职上限，不使用偷师列。"""
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    oracle = BrawlerOracle()
    result = dict(exe=hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                  pvf=hashlib.sha256((ROOT / 'dnf-client/Script.pvf').read_bytes()).hexdigest())
    result['weapons'] = brawler_weapons(pvf)
    result['pull'] = pull_rows()
    for skill, name, entry, end, maximum in [
        (52, 'throwweb', 0x6f79fc, 0x6f7c79, 20),
        (60, 'blockbuster', 0x6f0c42, 0x6f5d64, 20),
        (75, 'hiddensting', 0x6f7c8c, 0x6f7f68, 10),
    ]:
        width, values, oracle.static = dungeon_data(pvf, f'skill/fighter/{name}.skl')
        if skill == 52:
            result['multi_web'] = web_cases(oracle.static[0])
        table = result[str(skill)] = {}
        for level in (1, 5, maximum):
            oracle.level = level
            oracle.values = values[(level-1)*width:level*width]
            table[str(level)] = oracle.sample(entry, end, skill)
    return result


class FighterBrawlerStrikes(unittest.TestCase):
    """原指令、装备资源和 Rust 回放独立执行。"""

    def test_original(self):
        """逐列核对本地 EXE 边界与实时 LAY。"""
        self.assertEqual(collect(), json.loads(REPORT.read_text(encoding='utf-8')))

    def test_runtime(self):
        """只在指定的独立目标目录运行街霸这组三招的回归。"""
        cargo('test', '--offline', '--locked', '-p', 'dnf-game', '--lib', 'brawler_strikes')


if __name__ == '__main__':
    unittest.main()
