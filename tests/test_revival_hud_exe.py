"""对本机 Citris 60 原指令执行倒计时分支，观测图集、余额、额满与声音调用。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                              UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)

from reference_game_windows_exe import OriginalGameWindows
from reference_npk import ROOT, filename_key, parse_img, read_index


class Countdown(OriginalGameWindows):
    """只替换计时、读数、字体和绘制等外部边界，保留额度计算及状态分支。"""

    def __init__(self, digits=False):
        """按原对象布局建立角色货币、地下城和倒计时控件的可读字段。"""
        super().__init__()
        self.panel, self.control, self.mode = 0x2020000, 0x2021000, 0x2022000
        self.room, self.script, self.images = 0x2023000, 0x2024000, 0x2040000
        self.coins, self.cera, self.used, self.age, self.local = 23, 0, 0, 0, 0
        self.write(0x108BDD8, self.mode)
        self.write(self.mode + 0x18, 3)
        self.write(0x108C6E8, self.room)
        self.write(self.room + 0x94, self.script)
        self.write(self.script + 0xB4, -1)
        self.write(0x108C72A, 0)
        self.write(0x108E480, 0)
        self.write(0x1068B88, 150)
        self.write(0x108C6F4, 0x2025000)
        self.write(0x2025020, 0x2026000)
        self.write(0x2026004, 0x2027000)
        self.write(0x116A524, self.control)
        self.write(self.panel + 8, self.control, self.images, 0x2028000)
        for receiver in (self.room, 0x2027000, self.control):
            self.write(receiver, 0x2029000)
        for offset, target in [(0x8C, 0x2030000), (0x34, 0x2030010), (0x10, 0x2030020),
                               (0x4C, 0x2030020), (0x50, 0x2030030), (0x58, 0x2030030)]:
            self.write(0x2029000 + offset, target)

        # BAC6E0 提供挂载图集的实际裁剪尺寸，中心点换算由原指令执行。
        path = ROOT / 'dnf-client/ImagePacks2/pvp_match_sprite_interface1.npk'
        with path.open('rb') as source:
            entry, = read_index(source, path.stat().st_size, filename_key(ROOT / 'raw-exe/DNF.exe'))
            source.seek(entry['offset'])
            frames = parse_img(source.read(entry['bytes']))['frames']
        for i, f in enumerate(frames):
            self.cpu.mem_write(self.images + 64 * i + 0x1C, struct.pack('<HH', f['width'], f['height']))
            self.cpu.mem_write(self.images + 64 * i + 0x24, struct.pack('<HH', f['canvas_width'], f['canvas_height']))
        for address, pop in {
                0x2030000: 0, 0x2030010: 0, 0x2030020: 4, 0x2030030: 0, 0x402180: 0,
                0xBC3B90: 0, 0xBC3C70: 0, 0xBC3BF0: 8, 0xBAC6E0: 4, 0xBCBAF0: 12,
                0xBB6D10: 16, 0x4498C0: 0, 0xB2EB90: 0, 0x5710B0: 0}.items():
            if digits and address == 0xBB6D10:
                continue
            self.cpu.mem_write(address, b'\xc2' + struct.pack('<H', pop))
            self.cpu.hook_add(UC_HOOK_CODE, self.sink, begin=address, end=address)
        if digits:
            # 与 test_dungeon_gate_exe.py 的 init_digits 使用相同 CRT 分配、字符转换环境。
            self.cpu.mem_write(0xC487F8, bytes.fromhex('b800120302 c3'))
            self.cpu.mem_write(0xC65751, bytes.fromhex('b800140302 c3'))
            self.write(0x2031464, 0x2031500)
            self.write(0x10827FC, 0x2031500)
            self.cpu.reg_write(UC_X86_REG_EAX, 0x2028000)
            self.cpu.reg_write(UC_X86_REG_ESI, self.panel)
            self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
            self.cpu.emu_start(0xAA0588, 0xAA05A5, count=10000)
            assert self.cpu.reg_read(UC_X86_REG_EIP) == 0xAA05A5
        self.events = []
        self.call(0xA9FD60, self.panel, 2)

    def sink(self, cpu, address, size, data):
        """读取外部调用入参，时间、余额、模块和挑战已用次数由测试控制。"""
        receiver = cpu.reg_read(UC_X86_REG_ECX)
        args = struct.unpack('<3I', cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP) + 4, 12))
        if address == 0xBCBAF0:
            self.events.append(((args[2] - self.images) // 64, *args[:2]))
        elif address == 0xBB6D10:
            self.events.append(('balance', *args))
        elif address == 0x4498C0:
            self.events.append(('sound', bytes(cpu.mem_read(args[0], 20)).decode('utf-16le')))
        elif address == 0xB2EB90:
            self.events.append(('label', args[0], args[1]))
        elif address == 0x2030030 and self.read(cpu.reg_read(UC_X86_REG_ESP)) == 0xA475BD:
            self.events.append(('key', *args[1:], self.read(cpu.reg_read(UC_X86_REG_ESP) + 24)))
        values = {0x2030000: self.room, 0x2030010: self.coins, 0xBC3B90: self.age, 0x5710B0: self.local,
                  0xBAC6E0: self.images + 64 * args[0]}
        if address == 0x402180:
            values[address] = {self.room + 0xA8: self.used, 0x10DC188: self.cera}.get(receiver, self.read(receiver))
        cpu.reg_write(UC_X86_REG_EAX, values.get(address, 0))

    def draw(self, age):
        """运行一个时刻，保留前一次数字缓存以检查重复绘制时不重复发声。"""
        self.age = age
        self.events.clear()
        self.call(0xA9FF10, self.panel, self.control)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == self.stop
        return self.events

    def party(self, seat, age):
        """直接执行 A46EE0 中已确认有角色的一席，保留头像、视角、额满与提示的全部判断。"""
        self.events.clear()
        self.age = age
        bar = 0x2050000
        self.write(bar + 4, self.manager)
        self.write(bar + 0x78, self.images)
        self.write(bar + 0x8C, self.images)
        self.write(self.manager + 0x18F4, self.panel)
        self.write(bar + 0xE0 + seat, 1)
        self.write(self.stack - 4, seat)
        self.write(self.stack - 0xC, bar + 0xE8 + seat * 0x30)
        self.write(self.stack - 0x1C, bar)
        for reg, value in [(UC_X86_REG_EBP, self.stack), (UC_X86_REG_ESP, self.stack - 0x100),
                           (UC_X86_REG_EDI, 4 + 95 * seat), (UC_X86_REG_ESI, 4), (UC_X86_REG_EBX, bar)]:
            self.cpu.reg_write(reg, value)
        self.cpu.emu_start(0xA47412, 0xA475ED, count=10000)
        assert self.cpu.reg_read(UC_X86_REG_EIP) == 0xA475ED
        return self.events


class RevivalHudExe(unittest.TestCase):
    """计时和限额验证只涉及客户端界面，不以此证明服务端已结算。"""

    def test_balance_digits(self):
        """AA0588 初始化数字组，BB69F0 和 BB6D10 读取原图集宽度，13 帧不会作为零。"""
        c = Countdown(digits=True)
        self.assertEqual(c.draw(0)[1:3], [(16, 338, 276), (17, 354, 276)])
        self.assertEqual(c.party(1, 0)[-2:], [(16, 170, 78), (17, 186, 78)])
        c.coins = 9012
        self.assertEqual(c.draw(0)[1:5], [(23, 338, 276), (14, 354, 276), (15, 372, 276), (16, 381, 276)])
        c.coins = 10000
        self.assertEqual(c.draw(0)[1:5], [(23, x, 276) for x in (338, 354, 370, 386)])

    def test_digits_and_sound(self):
        """普通地下城从九到零，闪光与声音使用两个不同的时间粒度。"""
        c = Countdown()
        for second in range(10):
            base = [(0, 213, 236), ('balance', 338, 276, 23), (11 - second, 282, 121)]
            self.assertEqual(c.draw(1000 * second), base + [('sound', 'COUNT_DOWN')])
            self.assertEqual(c.draw(1000 * second + 499), base)
            self.assertEqual(c.draw(1000 * second + 500), [base[0], (1, 215, 238), *base[1:]])
        c.call(0xA9FD60, c.panel, 1)
        self.assertEqual(c.draw(10000), [(0, 213, 236), ('balance', 338, 276, 23)])

    def test_limits(self):
        """远古、深渊标志、异界组和战场各自选择对应的原图。"""
        c = Countdown()
        c.write(c.script + 0xB4, 3)
        c.used = 2
        for flag in (0x220, 0x23C, 0x244):
            c.write(c.script + flag, 1)
            self.assertEqual(c.draw(500)[:6], [(38, 209, 206), ('balance', 338, 267, 23),
                                              (24, 356, 301), (26, 349, 303), (28, 372, 302),
                                              (11, 282, 116)])
            c.write(c.script + flag, 0)
        c.write(c.mode + 0x18, 7)
        self.assertEqual(c.draw(500), [(40, 211, 237), (41, 213, 239), ('balance', 338, 267, 23),
                                       (24, 354, 302), (26, 344, 304), (28, 372, 303), (11, 282, 116)])
        c.used = 3
        self.assertEqual(c.draw(500), [(11, 282, 116)])
        c.write(c.mode + 0x18, 10)
        self.assertEqual(c.draw(500), [])
        c.write(c.mode + 0x18, 3)
        c.write(0x108E480, 1)
        self.assertEqual(c.draw(500), [])

    def test_countdown_purchase(self):
        """无币时点券不足不弹购买图，满足报价才出现，额满仍禁止。"""
        c = Countdown()
        c.coins = 0
        c.cera = 149
        self.assertEqual(c.draw(0)[0], (11, 282, 121))
        c.cera = 150
        self.assertEqual(c.draw(500), [(35, 193, 236), (36, 195, 238), (37, 328, 304),
                                       ('label', 335, 150), (11, 282, 121)])
        c.write(c.script + 0xB4, 3)
        c.used = 3
        self.assertEqual(c.draw(500), [(11, 282, 116)])

    def test_party_keys(self):
        """本人席不显示队友提示。F9 至 F12 和余额用实际席号，没有因空缺而缩排。"""
        c = Countdown()
        self.assertEqual(c.party(0, 0), [(91, 6, 6)])
        for seat in range(4):
            c.local = (seat + 1) % 4
            x = 4 + seat * 95
            events = c.party(seat, 0)
            self.assertEqual(events[:3], [(91, x + 2, 6), (12, x, 28), (13, x + 2, 29)])
            self.assertEqual(events[3][1], 242 if seat in (0, 3) else 241)
            self.assertEqual(events[-2:], [('key', x + 29, 49, seat + 9), ('balance', x + 71, 78, 23)])
            self.assertEqual(c.party(seat, 250)[0], (12, x, 28))
            self.assertEqual(c.party(seat, 10000), [(91, x + 2, 6)])
        c.coins = 0
        self.assertEqual(c.party(2, 250), [])
        c.coins = 1
        c.write(c.script + 0xB4, 3)
        c.used = 3
        self.assertEqual(c.party(1, 0), [(91, 101, 6)])


if __name__ == '__main__':
    unittest.main()
