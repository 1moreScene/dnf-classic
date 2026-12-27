"""以离线原指令核对弱点感知、柔化肌肉与武神步，记录可直接供 Rust 重放的结果。"""
import hashlib
import json
import struct
import sys
import unittest

from unicorn.x86_const import (
    UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_ESI, UC_X86_REG_ESP, UC_X86_REG_EIP,
)

from reference_fighter_buff_exe import StrongFistOracle
from reference_fighter_skills_exe import Archive, ROOT, dungeon_data

OUTPUT = ROOT / 'docs/pvf-script/evidence/striker-status.json'


class StrikerOracle(StrongFistOracle):
    """沿用同一 CNFighter 角色与技能读取边界，另设位置、时钟及场景接口。"""

    def __init__(self):
        """从原映像按 6DEED0 的表长取得可切入技能及可切出状态。"""
        super().__init__()
        m = self.m
        self.cooldowns = 0
        self.targets = dict(struct.iter_unpack('<ii', m.cpu.mem_read(0xDCEDB0, 88)))
        sources = struct.unpack('<11i', m.cpu.mem_read(0xDCEE08, 44))
        self.sources = dict.fromkeys(sources, 0)
        m.write(self.actor + 0x3638, self.app)
        m.write(self.actor + 0x3648, self.app)
        m.write(self.app + 4, self.actor)
        m.write(self.app + 0x44, 1)
        m.write(self.app + 0x74, 2)
        m.write(0x1298BC8, m.manager + 0x12000, 0)
        m.write(m.manager + 0x12044, m.manager + 0x14000, m.manager + 0x15000)
        for i, (table, slot, code) in enumerate([
            (self.app_table, 0x68, 'b801000000c3'),  # 附加有效
            (self.table, 0x23c, '8b81201e0000c3'), (self.table, 0x98, '8b4150c3'),
            (self.table, 0xA0, '8b4154c3'), (self.table, 0x60, '31c0c3'),
            (self.table, 0x670, '8b4158c20400'),
        ]):
            stub = m.stop + 0x4000 + i * 0x20
            m.write(table + slot, stub)
            m.cpu.mem_write(stub, bytes.fromhex(code))
        for entry, code in [
            (0x404540, '8b4424048b108911c20400'), (0x402320, '8b4424048b108911c20400'),
            (0x4020F0, 'c3'), (0x578EA0, 'c3'), (0xBC3B90, '8b01c3'),
            (0xAD9BC0, 'c20400'), (0xAD7B20, 'c20800'), (0x4AE350, 'ff09c20400'),
            (0x5CC050, 'c3'), (0x4DD2F0, 'c20400'), (0x4974D0, 'c20800'),
        ]:
            m.cpu.mem_write(entry, bytes.fromhex(code))

    def record(self, cpu, address, size, user):
        """映射表查询返回原表值，次数、地空条件、例外和期限仍由原代码决定。"""
        m = self.m
        if address == 0xBAC6E0 and hasattr(self, 'frames'):
            self.frames.append([cpu.reg_read(UC_X86_REG_ECX), m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)])
        if address == 0xBCBBE0 and hasattr(self, 'frames'):
            sp = cpu.reg_read(UC_X86_REG_ESP)
            self.frames[-1].extend([m.read(sp + 4), m.read(sp + 8), m.read(sp + 28) >> 24])
        if address in (0xBCBAF0, 0xBCBC60):
            sp = cpu.reg_read(UC_X86_REG_ESP)
            args = [m.read(sp + i * 4) for i in range(1, 4 if address == 0xBCBAF0 else 10)]
            self.frames[-1].extend(args[:2] + args[5:6] + args[7:])
        if address == 0x4974D0:
            sp = cpu.reg_read(UC_X86_REG_ESP)
            key = m.read(m.read(sp + 8))
            table = {0x10DD4E8: self.sources, 0x10DD4C0: self.targets}[cpu.reg_read(UC_X86_REG_ECX)]
            node = m.manager + 0x16000
            m.write(node + 12, table.get(key, 0))
            m.write(m.read(sp + 4), node if key in table else 0)
        elif address == 0x5CC050:
            self.cooldowns += 1
        super().record(cpu, address, size, user)

    def gauge(self, stock, elapsed):
        """6D9FF0 → +6AC → 4DB8E0，在 IMG 查帧及两种绘制接口处记录实际参数。"""
        m = self.m
        assert m.read(0xDF2044 + 0x6AC) == 0x4DB8E0
        m.write(self.table + 0x6AC, 0x4DB8E0)
        m.write(self.app + 0x70, stock)
        m.write(self.app + 8, elapsed)
        m.write(self.app + 0x3C, 10000)
        m.write(self.app_table + 0x58, m.stop + 0x4800)
        for address, code in [(m.stop + 0x4800, '89c8c3'), (0x4E0560, 'c3'),
                              (0xBAC6E0, 'c20400'), (0xBCBAF0, 'c20c00'), (0xBCBC60, 'c22800')]:
            m.cpu.mem_write(address, bytes.fromhex(code))
        m.write(0x1092368, *range(6))
        self.frames = []
        m.call(0x6D9FF0, self.actor)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
        return self.frames

    def custom_ui(self, slot, icon, elapsed, duration, stock, highlight, fade, red):
        """直接执行 +6AC 及 4A2510，保留无数字、灰色、闪烁和多行槽的附加实参。"""
        self.gauge(0, 0)
        m = self.m
        m.cpu.mem_write(0xBCBBE0, bytes.fromhex('c22400'))
        m.call(0x4DB8E0, self.actor, slot, icon, elapsed, duration, stock, highlight, fade, red)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
        return self.frames

    def cast(self, skill, level, row):
        """记录 6F8F10 的属性接口参数、持续时间、次数、图标与附加类别。"""
        m = self.m
        m.write(self.skill + 8, skill)
        self.row, self.duration = row, None
        self.calls.clear()
        m.call(0x6F8F10, self.actor, self.skill, level)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
        changes = [c['args'] for c in self.calls if c['slot'] == '0x98']
        attach, = [c['args'] for c in self.calls if c['slot'] == '0x50']
        image, = [c['args'] for c in self.calls if c['slot'] == '0x10']
        assert image[0] == 0xD258F8
        ptr = m.manager + 0x14004
        self.duration = m.read(ptr) ^ ptr
        count = None
        if skill == 91:
            count = m.read(ptr + 4) ^ (ptr + 4)
        return dict(skill=skill, level=level, duration=self.duration, stock=count,
                    changes=changes, icon=image[1], category=attach[4])

    def gates(self, state, z, ground, last, count):
        """对全部目标值调用原入口 6DC670，另放入一个不在目标表中的技能。"""
        m = self.m
        m.write(self.actor + 0x1E20, state)
        m.write(self.actor + 0x54, z)
        m.write(self.actor + 0x36A0, ground)
        m.write(self.actor + 0x3750, int(not ground))
        m.write(self.app + 0x70, count)
        m.write(self.app + 0x7C, last)
        enabled = [skill for skill in [*self.targets, 91] if m.call(0x6DC670, self.actor, skill) & 255]
        return dict(state=state, z=z, initial_ground=ground, last=last, count=count, enabled=enabled)

    def consume(self, state, skill, count, elapsed, learned):
        """执行技能通知已确认后的 6DC26F 至 6DC331，保留 5CC190 的余量和期限写回。"""
        m = self.m
        self.cooldowns = 0
        m.write(self.actor + 0x1E20, state)
        m.write(self.actor + 0x58, learned)
        m.write(self.app + 8, elapsed)
        m.write(self.app + 0x40, 10000)
        m.write(self.app + 0x70, count)
        m.write(self.app + 0x7C, -1)
        m.write(m.stack + 0x408, skill)
        for reg, val in [(UC_X86_REG_EBP, m.stack + 0x400), (UC_X86_REG_ESP, m.stack),
                         (UC_X86_REG_EBX, skill), (UC_X86_REG_ESI, self.actor)]:
            m.cpu.reg_write(reg, val)
        m.cpu.emu_start(0x6DC26F, 0x6DC331, count=10000)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == 0x6DC331
        return dict(state=state, skill=skill, count=count, elapsed=elapsed, learned=learned,
                    cooldowns=self.cooldowns, left=m.read(self.app + 0x70),
                    last=m.read(self.app + 0x7C), end=m.read(self.app + 0x40))

    def move(self, now, state, x):
        """无场景模式跳过脚步创建，保留 5CCD90 首帧、折返、停步与过期计算。"""
        m = self.m
        m.write(self.actor + 0x1E20, state)
        m.write(self.actor + 0x50, x)
        m.write(self.app + 8, now)
        m.call(0x5CCD90, self.app)
        assert m.cpu.reg_read(UC_X86_REG_EIP) == m.stop
        return [now, state, x, m.read(self.app + 0x8C)]


def sample():
    """按地下城技能行读取测试输入，结果从原指令回写和接口日志取得。"""
    pvf = ROOT / 'dnf-client/Script.pvf'
    archive = Archive.open(pvf)
    o = StrikerOracle()
    casts = []
    for skill, name, levels in [(39, 'aimvitalpoint', [1, 10, 20]), (91, 'muscleshift', [1, 5, 10])]:
        width, data, _ = dungeon_data(archive, f'skill/fighter/{name}.skl')
        for level in levels:
            casts.append(o.cast(skill, level, data[width*(level-1):width*level]))
    gates = [o.gates(state, z, ground, last, count) for state, z, ground, last, count in [
        (0, 0, True, -1, 1), (21, 0, True, 6, 1), (21, 0, True, 6, 0),
        (28, 80, False, 17, 1), (34, 80, True, 58, 1), (34, 0, False, 58, 1),
        (54, 80, True, 83, 1), (54, 0, False, 83, 1)]]
    uses = [o.consume(*inputs) for inputs in [
        (0, 6, 1, 300, 0), (21, 46, 2, 500, 0), (21, 46, 1, 500, 0),
        (21, 46, 1, 9700, 0), (55, 46, 1, 600, 1), (55, 46, 1, 600, 0),
        (21, 91, 1, 600, 0)]]
    _, data, static = dungeon_data(archive, 'skill/fighter/powerupondash.skl')
    for field, value in [(0x70, data[0]), (0x78, static[0]), (0x80, data[1]),
                         (0x88, 0), (0x8C, 0), (0x9C, -1)]:
        o.m.write(o.app + field, value)
    power = [o.move(*inputs) for inputs in [
        (0, 11, 400), (100, 11, 625), (200, 11, 305), (300, 11, 986), (400, 0, 986),
        (3399, 0, 986), (3400, 0, 986), (3500, 11, 910), (3600, 11, 676),
        (3700, 0, 676), (3800, 11, 676)]]
    return dict(exe_sha256=hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest(),
                pvf_sha256=hashlib.sha256(pvf.read_bytes()).hexdigest(), casts=casts,
                targets=[list(t) for t in o.targets.items()], sources=list(o.sources),
                gates=gates, uses=uses, power=power)


class StrikerStatus(unittest.TestCase):
    """原映像或技能表产生差异时须逐项复核，普通回归不会重写期待值。"""

    def test_gauge(self):
        """覆盖无次数、边界换段、图标、两位计数和 BCBC60 的旋转中心。"""
        o = StrikerOracle()
        self.assertEqual(o.gauge(0, 0), [])
        for ms, expected in [(0, [15]*4), (2499, [1, 15, 15, 15]), (2500, [0, 15, 15, 15]),
                             (5000, [0, 0, 15, 15]), (9999, [0, 0, 0, 1])]:
            calls = o.gauge(5, ms)
            self.assertEqual(calls[:2], [[0, 0, 75, 380], [0, 3, 75, 380]])
            self.assertEqual(calls[6:], [[5, 14, 75, 380], [3, 10, 99, 396],
                                         [3, 0, 107, 396], [3, 5, 115, 396]])
            for i, (x, y, angle) in enumerate([(89, 383, 0), (90, 383, 0xBFC90FDB),
                                                (90, 384, 0xC0490FDB), (89, 384, 0xC096CBE4)]):
                self.assertEqual(calls[i + 2], [1, expected[i], x, y, angle, 0, 0x41300000])

    def test_custom_ui(self):
        """直接调用 4DB8E0，比对跨行、多位数、无数字、灰色、红表盘和两种亮框。"""
        o = StrikerOracle()
        gray = o.custom_ui(1, 4, 0, 0, 23, -1, 1, 0)
        self.assertEqual(gray[6:], [[5, 5, 133, 380], [4, 10, 157, 396], [4, 2, 165, 396], [4, 3, 173, 396]])
        self.assertEqual([x[:2] for x in gray[2:6]], [[1, 16]] * 4)
        red = o.custom_ui(5, 16, 125, 500, -1, 250, 1, 1)
        self.assertEqual([x[:2] for x in red[1:5]], [[2, 0], [2, 15], [2, 15], [2, 15]])
        self.assertEqual(red[5:], [[5, 16, 75, 347], [0, 1, 75, 347, 127]])
        blink = o.custom_ui(6, 0, 0, 0, 7, 125, 0, 0)
        self.assertEqual(blink[-2:], [[0, 1, 133, 347, 127], [0, 4, 133, 347, 127]])

    def test_native(self):
        """重放全部原指令样本。"""
        self.assertEqual(json.loads(OUTPUT.read_text(encoding='utf-8')), sample())


if __name__ == '__main__':
    if sys.argv[1:] == ['--record']:
        OUTPUT.write_text(json.dumps(sample(), ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
    else:
        unittest.main()
