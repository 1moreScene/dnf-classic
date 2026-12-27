"""本地 Citris-60 毒雾、毒雷与街头风暴，执行原 x86 数据消费者并留存独立原表。"""
import hashlib
import json
import re
import struct
import unittest

from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_EIP,
)
from test_fighter_strikes import StrikeOracle, Archive, ROOT, dungeon_data
from reference_ani import parse as parse_ani
from reference_fighter_brawler_venom_hit import BlastOracle

REPORT = ROOT / 'docs/pvf-script/evidence/fighter-brawler-venom.json'


class VenomOracle(StrikeOracle):
    """保留 6E3DD7 写包、659DC7 填充 ATK、64F545 选列和 652AD0 判时的原指令。"""

    def __init__(self):
        """外部区域的角色位置、有效等级、技能列、安全字段和内存分配由夹具提供。"""
        super().__init__()
        self.obj = self.m.manager + 0xC000
        for slot, count in ((0x98, 0), (0x9C, 0), (0xA0, 0), (0x170, 1), (0x2A0, 5),
                            (0x434, 1), (0x430, 1), (0x24, 1), (0x20, 2)):
            stub = self.m.stop + 0x100 + slot
            self.m.write(self.table + slot, stub)
            self.virtual[stub] = (slot, count)
            self.m.cpu.mem_write(stub, b'\xc2' + struct.pack('<H', count*4))
        for address, code in [(0x562760, 'c21800'), (0x43A310, 'c3'), (0x402320, 'c20400'),
                              (0x476490, 'c20400'), (0x4020F0, 'c3'), (0x9292F0, 'c20400'),
                              (0xBC3B90, 'c3'), (0x652A90, 'c20400'), (0x4AAE90, 'c3'),
                              (0x578490, 'c20800')]:
            self.m.cpu.mem_write(address, bytes.fromhex(code))
        self.blood = 0
        self.age = 0
        self.inside = True

    def record(self, cpu, address, size, user):
        """记录外部列号与分类，实际选列、乘除、截断和字节缓冲区由原始机器码处理。"""
        super().record(cpu, address, size, user)
        sp = cpu.reg_read(UC_X86_REG_ESP)
        column = self.m.read(sp + 4)
        if address in self.virtual:
            slot, _ = self.virtual[address]
            if slot == 0x670 and column == 65:
                cpu.reg_write(UC_X86_REG_EAX, int(self.blood != 0))
            if slot in (0x98, 0x9C, 0xA0):
                cpu.reg_write(UC_X86_REG_EAX, {0x98: 400, 0x9C: 230, 0xA0: 0}[slot])
            if slot in (0x434, 0x430, 0x24):
                cpu.reg_write(UC_X86_REG_EAX, {0x434: 1, 0x430: self.animation, 0x24: self.instance}[slot])
        if address == 0x562760:
            self.columns.append(['562760', column, self.m.read(sp + 24)])
            cpu.reg_write(UC_X86_REG_EAX, self.values[column])
        if address == 0x402320:
            self.power = self.m.read(column)
        if address == 0x9292F0:
            cpu.reg_write(UC_X86_REG_EAX, self.offset)
        if address == 0xBC3B90:
            cpu.reg_write(UC_X86_REG_EAX, self.age)
        if address == 0x652A90:
            cpu.reg_write(UC_X86_REG_EAX, int(self.inside))
        if address == 0x92B830:
            cpu.reg_write(UC_X86_REG_EAX, next(self.samples))

    def run_native(self, start, end, edi=None):
        """设置三个函数的共同寄存器边界，要求实际执行至指定回调出口。"""
        m = self.m
        self.columns.clear()
        self.calls.clear()
        for reg, value in [(UC_X86_REG_EBX, self.actor), (UC_X86_REG_ESI, self.actor),
                           (UC_X86_REG_EDI, self.obj if edi is None else edi), (UC_X86_REG_ECX, self.obj),
                           (UC_X86_REG_EBP, m.stack + 0x400), (UC_X86_REG_ESP, m.stack)]:
            m.cpu.reg_write(reg, value)
        m.write(m.stack, m.stop, self.actor)
        m.cpu.emu_start(start, end, count=2500)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == end, hex(m.cpu.reg_read(UC_X86_REG_EIP))

    def requests(self):
        """执行引爆、引爆结束、捶地结束和投掷结束的 +2A0 入参块，EDI 沿用调用者的零值。"""
        rows = {}
        for start, end in ((0x6EC56A, 0x6EC57B), (0x6EC5E0, 0x6EC5EF),
                           (0x6E36D9, 0x6E36E8), (0x6E3BC4, 0x6E3BD8)):
            self.run_native(start, end, 0)
            assert len(self.calls) == 1 and self.calls[0][0] == '2A0'
            rows[hex(start)] = self.calls[0][1]
        return rows

    def destroy(self):
        """659D10 的基类更新由夹具替代，保留真实结束位检查及 +170 注销请求。"""
        m = self.m
        m.write(self.obj, self.table)
        m.write(self.obj + 0xD8, self.animation)
        rows = []
        for flags in (0, 0x1F, 0x20, 0x3F):
            m.write(self.animation + 0x168, flags)
            self.run_native(0x659D10, m.stop)
            rows.append(list(self.calls))
        return rows

    def area(self):
        """6E3FAF 前截取真实 4FA3A0 参数和本次附加区，涵盖左右方向。"""
        self.run_native(0x6E3DD7, 0x6E3FAF)
        sp = self.m.cpu.reg_read(UC_X86_REG_ESP)
        args = [self.m.read(sp + 4*i) for i in range(12)]
        assert args[0] == self.actor and args[1] == 21018 and args[8] == 18
        data = bytes(self.m.cpu.mem_read(args[9], args[8]))
        return dict(args=args[1:7], data=data.hex(), columns=list(self.columns))

    def poison_clock(self, duration):
        """653410 已登记对象的两个分支，保留 6530A0 对 +24 索引的有效性检查与 +20 重启。"""
        m = self.m
        m.write(self.animation, self.table)
        m.write(self.animation + 0x38, self.arguments, self.arguments + 0xEC)
        m.write(self.obj + 0x88c, duration)
        frame = m.stack + 0x400
        m.write(frame + 8, self.actor)
        m.write(frame - 12, 1)
        m.write(self.obj + 0x8C0, 0)
        rows = []
        for entry in (0x6534ED, 0x653509):
            self.run_native(entry, 0x653525)
            leaving = m.read(m.cpu.reg_read(UC_X86_REG_ESP) + 4)
            m.write(frame + 12, leaving)
            for self.instance in (0, 0xFFFFFFFF):
                end = (0x653143 if leaving else 0x653225) if self.instance == 0 else 0x653182
                self.run_native(0x6530BC, end)
                rows.append(dict(leaving=leaving, instance=self.instance, end=hex(end),
                                 restart=[args for slot, args in self.calls if slot == '20']))
        return rows

    def mine(self):
        """659DC7 在首次绑定时初始化 21028 的伤害百分比和异常参数。"""
        self.run_native(0x659DC7, 0x659F7A)
        def read(i):
            """只读取当前对象的原始 DWORD。"""
            return self.m.read(self.obj + i)
        chance = struct.unpack('<f', self.m.cpu.mem_read(self.obj + 0x62C, 4))[0]
        return dict(bonus=read(0x5E8), status=[read(0x620), chance, read(0x644), read(0x674), self.power],
                    columns=list(self.columns))

    def smoke_alpha(self):
        """649965 保留有符号乘法、整除和 FF000000 掩码，输入为已插值透明度及消退值。"""
        m = self.m
        rows = []
        for alpha, rate in ((0, 255), (127, 127), (255, 127), (255, 255), (255, 0)):
            m.write(m.stack + 0x400 + 12, rate)
            self.run_native(0x649965, 0x64998E, alpha)
            sp = m.cpu.reg_read(UC_X86_REG_ESP)
            assert m.read(sp) == 0xFF000000 and m.read(sp + 4) & 0xFFFFFF == 0xFFFFFF
            rows.append([alpha, rate, m.read(sp + 4) >> 24])
        return rows

    def smoke_color(self):
        """6543AA、6545C6 使用固定随机序列。保留 AD8080、AD8140 对原帧表及当前缓存的写入。"""
        m = self.m
        clips = [self.animation + 0x400*i for i in range(3)]
        vector = self.arguments + 0x400
        m.write(self.actor + 4, vector, vector + 8)
        m.write(vector, *clips[1:])
        m.write(self.obj + 0xEC, clips[0], 0, vector)
        for clip in clips:
            m.write(clip + 0x60, clip + 0x200, clip + 0x200 + 0x118)
            for k, frame in enumerate((clip + 0x6C, clip + 0x200, clip + 0x28C)):
                m.write(frame + 0x1C, (k+1) << 24)
                m.write(frame + 0x24, 2)
        m.cpu.mem_write(0x92B830, b'\xc3')
        self.samples = iter((0, 99, 99, 0, 50, 50, 0, 1, 0))
        self.run_native(0x6543AA, 0x654535)
        self.run_native(0x6545C6, 0x654669)
        rows = []
        for clip in clips:
            rgb = list(m.cpu.mem_read(clip + 0x88, 3))
            effect = m.read(clip + 0x90)
            for k, frame in enumerate((clip + 0x6C, clip + 0x200, clip + 0x28C)):
                assert list(m.cpu.mem_read(frame + 0x1C, 4)) == rgb + [k+1]
                assert m.read(frame + 0x24) == effect
            rows.append([*rgb, effect])
        return rows

    def junk(self, item):
        """64F545 的投掷物编号判定和二选一固定攻击力。"""
        self.m.write(self.obj + 0x87C, item)
        self.run_native(0x64F545, 0x64F5A5)
        return struct.unpack('<f', self.m.cpu.mem_read(self.obj + 0x5D8, 4))[0]

    def detonation(self):
        """652AD0 的时间上下界、重复引爆和位置判定，位置子函数是可控的边界。"""
        m = self.m
        m.write(self.obj + 0x87C, 12300)
        result = []
        for self.age, self.inside, used in ((1299, True, 0), (1300, True, 0), (11300, True, 0),
                                            (11301, True, 0), (2000, False, 0), (2000, True, 1)):
            m.cpu.mem_write(self.obj + 0x95F, bytes([used]))
            self.run_native(0x652AD0, m.stop)
            result.append(m.cpu.reg_read(UC_X86_REG_EAX) & 255)
        return result


def collect():
    """只读现有 PVF 与原 EXE。地面坐标、高度、尺寸直接取原址的有符号整数。"""
    pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
    o = VenomOracle()
    sd = pvf.read('data/skill/fighter.sd').decode('cp949', 'replace').replace('\r', '')
    o.offset = int(re.search(r'pm x offset[^\d]*(\d+)', sd, re.I)[1])
    result = dict(exe=hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                  pvf=hashlib.sha256((ROOT / 'dnf-client/Script.pvf').read_bytes()).hexdigest(),
                  detonation=o.detonation(), requests=o.requests(), destroy=o.destroy(), smoke_alpha=o.smoke_alpha())
    def delays(path):
        """同一份 ANI 的原延迟。没有速度修正时按毫秒累计。"""
        return [q['value']['value'] for f in parse_ani(pvf.read(path))['frames']
                for q in f['parameters'] if q['tag'] == '[DELAY]']
    throw = delays('character/fighter/animation/venomminethrow.ani')
    pound = delays('character/fighter/animation/venomminepound.ani')
    blast = delays('passiveobject/character/fighter/animation/venomexplosion.ani')
    result['mine_timing'] = dict(throw=throw, pound=pound, blast=blast,
                                 last_end_ms=20 + sum(throw) + 4*sum(pound) + sum(pound[:2]) + sum(blast))
    for name, address, length, width in [('from', 0xDCECE8, 10, 3), ('to', 0xDCED60, 10, 2),
                                         ('blasts', 0xDBD008, 15, 3), ('scale', 0xDBD0BC, 15, 1)]:
        block = bytes(o.m.cpu.mem_read(address, length * width * 4))
        result[name] = [list(row) for row in struct.iter_unpack('<' + 'i'*width, block)]
    for skill, path in ((64, 'poisonmist'), (76, 'venommine'), (77, 'junkspin')):
        width, values, o.static = dungeon_data(pvf, f'skill/fighter/{path}.skl')
        table = result[str(skill)] = {}
        for level in (1, 5, 20):
            o.level = level
            o.values = values[(level-1)*width:level*width]
            if skill == 64:
                if level == 1:
                    result['poison_clock'] = o.poison_clock(o.values[3])
                    blast = BlastOracle()
                    limit = o.static[2]
                    result['blast_feedback'] = [
                        blast.contact(before, limit, o.values[2], stuck)
                        for stuck in (False, True) for before in (limit - 1, limit, limit + 1)
                    ]
                    result['smoke_end'] = blast.smoke_end()
                    result['smoke_release'] = blast.smoke_release()
                rows = []
                for o.facing in (0, 1):
                    row = o.area()
                    assert row['args'] == [21018, o.values[1], 400+(o.facing*2-1)*o.offset, 230, 0, o.facing]
                    assert struct.unpack('<3H3i', bytes.fromhex(row['data'])) == (
                        o.static[0]//2, o.static[1], o.values[0], o.values[3], o.values[4], o.values[2])
                    rows.append(row)
                table[str(level)] = rows
            elif skill == 76:
                row = o.mine()
                assert row['bonus'] == o.values[0]-100
                assert row['status'] == [2, o.values[2], o.values[5], o.values[3], o.values[4]]
                table[str(level)] = row
            else:
                damage = [o.junk(i) for i in range(8)]
                assert damage == [o.values[3]] * 2 + [o.values[6]] * 6
                table[str(level)] = damage
    result['smoke_color'] = o.smoke_color()
    return result


class TestBrawlerVenom(unittest.TestCase):
    """自动核对同版原始输入、伤害列和二次发动窗口。"""

    def test_exe(self):
        """回归时不重写基线。"""
        data = collect()
        self.assertEqual(data['detonation'], [0, 1, 1, 0, 0, 0])
        self.assertEqual(data['requests']['0x6ec56a'], [41, 0, 1, 0, 0])
        self.assertEqual(data['destroy'], [[], [], [['170', [0]]], [['170', [0]]]])
        self.assertEqual(data['mine_timing']['last_end_ms'], 4280)
        self.assertEqual([r['restart'] for r in data['poison_clock']], [[], [], [[0, 1000]], []])
        self.assertEqual([r[2] for r in data['smoke_alpha']], [0, 63, 127, 255, 0])
        self.assertEqual(data['smoke_color'], [[255, 255, 150, 0], [150, 255, 255, 2], [203, 255, 203, 0]])
        for row in data['blast_feedback']:
            self.assertEqual(row['callbacks'], 6)
            self.assertEqual(row['after'], row['before'] + 1)
            self.assertEqual(row['restored'], [5085, 2])
            self.assertEqual(row['active'], [5085, 2] if row['before'] < 5 else [0, 0])
            self.assertEqual(row['has_damage'], int(row['before'] < 5))
            if not row['stuck']:
                self.assertEqual(row['hp'], [12345])
                self.assertEqual(row['reports_if_zero'], row['has_damage'])
                if not row['has_damage']:
                    self.assertEqual(row['reaction'], 0xFFFFFFFF)
        self.assertEqual(data['smoke_end'][:4], [[-1000, 255, 0, 1], [-999, 255, 0, 0],
                                                 [996, 1, 0, 0], [997, 0, 1, 0]])
        self.assertEqual([r[5] for r in data['smoke_release']], [5499, 5025, 5025, 5025])
        self.assertEqual(data['smoke_release'][-1], [503, 1, False, False, 5499, 5025, 5003])
        self.assertEqual(data, json.loads(REPORT.read_text(encoding='utf-8')))


if __name__ == '__main__':
    unittest.main()
