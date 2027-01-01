"""个人商店原始窗口、摆摊、封包与收摊入口。只替换外部碰撞查询、消息和控件系统边界。"""
import unittest
from struct import pack, unpack
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                              UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)

from reference_game_windows_exe import OriginalGameWindows


class OriginalPrivateStore(OriginalGameWindows):
    """保留 9821F0 的镜头换算、字节宽度和成功分支，以及 4B1810 的摊位对象写入。"""

    def __init__(self):
        """独立映射 60 客户端，构造城镇、角色与商店实例。"""
        super().__init__()
        self.window, self.body, self.vtable = 0x2021000, 0x2022000, 0x2023000
        self.actor, self.donkey, self.view = 0x2024000, 0x2025000, 0x2026000
        self.write(self.window, self.vtable, self.body, self.manager)
        self.write(self.vtable + 0x98, 0x982090)
        self.write(self.window + 0xc8, 2)
        self.write(self.body + 0x14, 20, 20)
        self.write(0x108c6f0, self.manager)
        self.write(0x10dc138, self.actor)
        self.write(self.actor, self.vtable)
        self.write(self.actor + 0x72c, self.donkey)
        self.write(0x108bdd8, 0x2027000)
        self.write(0x2027024, 0x2028000)
        self.write(0x202807c, 1, 0x2029000)
        self.write(0x2029000, 7)
        self.write(self.vtable + 0x60, 0x2031000)
        self.write(self.vtable + 0xb8, 0x2032000, 0x2033000)
        self.allow = True
        self.adjust = None
        self.calls = []
        self.body_bytes = bytearray()
        for address, n, pop in [
            (0xc487f8, 1, 0), (0xbc9630, 2, 2), (0xbac6e0, 1, 1),
            (0x2051000, 0, 0), (0x2052000, 0, 0), (0x2053000, 2, 2),
            (0x2054000, 1, 1), (0x2055000, 0, 0), (0xad9bc0, 1, 1), (0x92b830, 1, 0),
            (0x2031000, 0, 0), (0x2032000, 3, 3), (0x2033000, 7, 7),
            (0xb3ca20, 1, 1), (0xb3cb00, 2, 2), (0xb3db10, 0, 0), (0x94e0e0, 0, 0),
            (0xb2eb90, 1, 0), (0x951100, 3, 3), (0x94dee0, 2, 2),
            (0x991800, 0, 0), (0x4498c0, 4, 0), (0x95c120, 1, 1), (0x94e130, 0, 0),
            (0x94e0d0, 1, 1), (0x951000, 1, 1), (0xa749d0, 0, 0),
            (0x2059000, 4, 4), (0x205a000, 0, 0), (0x401cd0, 5, 0),
        ]:
            self.cpu.mem_write(address, pack("<BH", 0xc2, 4 * pop))
            self.cpu.hook_add(UC_HOOK_CODE, self.capture, n, begin=address, end=address)

    def capture(self, cpu, address, size, count):
        """只记录选址校验、分段写包、显示提示及关闭控件的外部调用。"""
        stack = cpu.reg_read(UC_X86_REG_ESP)
        args = unpack("<" + "i" * count, cpu.mem_read(stack + 4, count * 4))
        self.calls.append((address, args))
        if address in (0xc487f8, 0xbac6e0):
            cpu.reg_write(UC_X86_REG_EAX, 0x2071000)
        elif address == 0xbc9630:
            self.write(cpu.reg_read(UC_X86_REG_ECX) + 0x14, *args)
        elif address in (0x2051000, 0x2052000):
            offset = 0x20 if address == 0x2051000 else 0x24
            cpu.reg_write(UC_X86_REG_EAX, self.read(cpu.reg_read(UC_X86_REG_ECX) + offset))
        elif address == 0x2054000:
            self.write(self.donkey + 0xd8, args[0])
        elif address == 0x2055000:
            cpu.reg_write(UC_X86_REG_EAX, self.now)
        elif address == 0x92b830:
            cpu.reg_write(UC_X86_REG_EAX, 6)
        elif address == 0x2031000:
            cpu.reg_write(UC_X86_REG_EAX, self.view)
        elif address == 0x2032000:
            cpu.reg_write(UC_X86_REG_EAX, int(self.allow))
        elif address == 0x2033000:
            if self.adjust:
                for where, value in zip(args, self.adjust):
                    self.write(where, value)
            cpu.reg_write(UC_X86_REG_EAX, int(self.adjust is not None))
        elif address == 0xb3ca20:
            self.body_bytes.clear()
        elif address == 0xb3cb00:
            self.body_bytes.extend(cpu.mem_read(*args))
        elif address == 0xb2eb90:
            cpu.reg_write(UC_X86_REG_EAX, 0x2040000)

    def install_follower(self):
        """只为原跟随函数提供角色坐标、物理速度接收口、时钟和五个现存的 ANI 对象。"""
        self.write(self.vtable + 0x98, 0x2051000, 0x2052000)
        self.write(self.vtable + 0xfc, 0x2054000)
        self.write(self.donkey, self.vtable)
        self.write(self.donkey + 0x1d4, self.actor, 0x2060000)
        self.write(self.donkey + 0xc8, 0x2056000)
        self.write(0x2056000, 0x2057000)
        self.write(0x2057000, 0x2058000)
        self.write(0x205800c, 0x2053000)
        self.write(0xd015f8, 0x2055000)
        self.motion = [0x2061000 + 0x1000 * i for i in range(5)]
        self.write(0x2060000, *self.motion)
        for animation in self.motion:
            self.write(animation + 0x60, 0x2070000, 0x2070000 + 140)
            self.write(animation + 0x168, 32)

    def follow(self, x, y, now):
        """保持同一只驴的水平奔跑状态，以原版速度接收记录和真实动作对象回查。"""
        self.write(self.actor + 0x20, x, y)
        self.calls.clear()
        self.now = now
        for address in (0x49f1c0, 0x49f2a0, 0x49f6e0):
            self.call(address, self.donkey)
        speed = [unpack('<f', pack('<i', v))[0] for a, (_, v) in
                 [(a, args) for a, args in self.calls if a == 0x2053000]]
        return speed, self.motion.index(self.read(self.donkey + 0xd8))

    def price_position(self, x, y):
        """原 164×72 单价面板中心点与四边裁剪，停在设置父窗口坐标之前。"""
        self.write(0x12907c4, x, y)
        self.write(self.window + 0x78, self.body)
        self.write(self.body + 0x1c, 164, 72)
        self.cpu.reg_write(UC_X86_REG_ESI, self.window)
        self.cpu.reg_write(UC_X86_REG_ESP, self.stack)
        self.cpu.emu_start(0xa6d38f, 0xa6d3e7, count=100)
        return self.cpu.reg_read(UC_X86_REG_EDI), self.cpu.reg_read(UC_X86_REG_EBX)


class PrivateStoreExe(unittest.TestCase):
    """网络、图形设备和原版进程均不启动，直接检查来源机器码的边界行为。"""

    def test_ground(self):
        """通行时取原坐标；障碍修正失败不发命令，成功时摊位与封包取同一地面点。"""
        o = OriginalPrivateStore()
        o.write(0x12907c4, 301, 402)
        o.call(0x9821f0, 0)
        self.assertIn((0x2032000, (301, 282, 0)), o.calls)
        self.assertIn((0xb3ca20, (88,)), o.calls)
        self.assertEqual(o.body_bytes, pack("<BBHH", 1, 7, 301, 282))
        self.assertEqual([o.read(o.donkey + i) for i in range(0x218, 0x228, 4)], [1, 7, 301, 282])
        o.calls.clear()
        o.allow = False
        o.call(0x9821f0, 0)
        self.assertNotIn(0xb3ca20, dict(o.calls))
        self.assertEqual(dict(o.calls)[0x2033000][2:], (301, 282, 100, -1, 3))
        o.adjust = (333, 299)
        o.call(0x9821f0, 0)
        self.assertEqual(o.body_bytes, pack("<BBHH", 1, 7, 333, 299))
        self.assertEqual((o.read(o.donkey + 0x220), o.read(o.donkey + 0x224)), o.adjust)

    def test_slots_and_price(self):
        """十四格的绘制坐标与实际命中共用窗口原点，每格末端的四像素间隔不能命中。"""
        o = OriginalPrivateStore()
        # 真实虚表 +8 的 98EB60 负责按 12×13 单元设置尺寸，首个 BC9630 才是原点。
        o.write(o.window, 0xeacb5c)
        o.write(o.window + 0x64, 0x2072000)
        o.write(o.window + 0x70, 0x2073000)
        o.cpu.reg_write(UC_X86_REG_ESI, o.window)
        o.cpu.reg_write(UC_X86_REG_ESP, o.stack)
        o.cpu.emu_start(0x984dc4, 0x984df4, count=100)
        self.assertEqual([o.read(o.body + n) for n in range(0x14, 0x24, 4)], [29, 168, 240, 260])
        self.assertEqual(o.call(0x982080, o.window), 14)
        for slot in range(14):
            x = o.call(0x982020, o.window, slot)
            y = o.call(0x982050, o.window, slot)
            self.assertEqual((x, y), (38 + slot % 7 * 32, 283 + slot // 7 * 32))
            for dx, dy, result in [(0, 0, slot), (27, 27, slot), (28, 0, -1), (0, 31, -1)]:
                o.write(0x12907c4, x + dx, y + dy)
                self.assertEqual(o.call(0x9829e0, o.window), result & 0xffffffff)
        self.assertEqual(o.price_position(2, 0), (0, 0))
        self.assertEqual(o.price_position(320, 240), (238, 204))
        self.assertEqual(o.price_position(638, 479), (476, 408))

    def test_purchase_confirmation(self):
        """在 9AFF52 保留原客户区居中和两按钮的尺寸依赖，分别取一行及多行。"""
        o = OriginalPrivateStore()
        yes, no = 0x2071000, 0x2072000
        o.write(o.window + 8, o.body)
        o.write(o.window + 208, yes, no)
        for h in (78, 117):
            o.write(o.body + 28, 168, h)
            o.cpu.reg_write(UC_X86_REG_ESI, o.window)
            o.cpu.reg_write(UC_X86_REG_ESP, o.stack)
            o.cpu.emu_start(0x9aff52, 0x9affb2, count=90)
            x, y = (640 - 168) // 2, (480 - h) // 2
            for ctrl, expected in [(o.body, (x, y)), (yes, (x + 23, y + h - 37)), (no, (x + 92, y + h - 37))]:
                self.assertEqual((o.read(ctrl + 20), o.read(ctrl + 24)), expected)

    def test_street_board(self):
        """原始指令按店招画布分别命中两块矩形，绘制标题后固定偏移 32 像素绘制店主行。"""
        o = OriginalPrivateStore()
        x, y, width, height = 450, 319, 132, 63
        image, text = 0x2071000, 0x2072000
        o.write(image + 28, width | height << 16)
        o.write(0x116a524, o.actor)
        o.write(o.vtable + 84, 0x2059000)
        o.write(o.donkey + 484, text)
        o.write(text + 20, 4, 7)
        o.cpu.reg_write(UC_X86_REG_EBP, o.stack)
        for dx, dy, expected in [(-66, -189, 1), (65, -127, 1), (66, -127, 0),
                                 (0, -126, 0), (0, -32, 0), (0, -31, 1), (0, 30, 1), (0, 31, 0)]:
            o.write(o.stack + 8, x + dx, y + dy)
            o.write(o.stack - 20, y)
            o.cpu.mem_write(o.stack - 13, b'\1')
            o.cpu.reg_write(UC_X86_REG_EAX, image)
            o.cpu.reg_write(UC_X86_REG_EBX, x)
            o.cpu.emu_start(0x49efb1, 0x49f037, count=80)
            self.assertEqual(o.cpu.mem_read(o.stack - 13, 1)[0], expected, (dx, dy))
        o.write(o.stack - 16, o.donkey)
        o.write(o.stack + 12, x)
        o.cpu.reg_write(UC_X86_REG_ESP, o.stack - 512)
        o.cpu.reg_write(UC_X86_REG_ESI, y - 3 * height)
        o.cpu.emu_start(0x49fe4a, 0x49ff36, count=60)
        # 仅越过 Lv.、等级、空格与名称的宽串拼装，保留第一行的 EBX 与同一绘制器。
        o.cpu.emu_start(0x4a0001, 0x4a001a, count=15)
        calls = [args[:3] for a, args in o.calls if a == 0x2059000]
        self.assertEqual(calls, [(x, 148, 0xff00b1ff - 2**32), (x, 172, -1)])

    def test_purchase_wording(self):
        """9AFE3C 选取单件或多件正文不检查物品类别。只替换取名、读词条和格式化边界。"""
        o = OriginalPrivateStore()
        o.write(o.vtable + 120, 0x205a000)
        for n in (1, 2, 17):
            o.calls.clear()
            o.write(o.window + 220, n)
            o.cpu.reg_write(UC_X86_REG_ESI, o.window)
            o.cpu.reg_write(UC_X86_REG_EDI, o.actor)
            o.cpu.reg_write(UC_X86_REG_EBP, o.stack)
            o.cpu.reg_write(UC_X86_REG_ESP, o.stack - 1024)
            o.cpu.emu_start(0x9afe3c, 0x9afe87, count=40)
            self.assertEqual(o.cpu.reg_read(UC_X86_REG_EIP), 0x9afe87)
            self.assertEqual([a for a, _ in o.calls].count(0x205a000), 1)
            self.assertEqual([args for a, args in o.calls if a == 0xb2eb90], [] if n == 1 else [(949,)])
            if n > 1:
                self.assertEqual(dict(o.calls)[0x401cd0][-1], n)

    def test_stack_modes(self):
        """数量框使用原始定位、金币除法和剩余负重判断。只替换实例属性、单价及负重读取边界。"""
        o = OriginalPrivateStore()
        o.write(o.window + 8, o.body)
        o.write(o.body + 28, 164, 72)
        for mode, x, y, pos in [(2, 82, 294, (0, 258)), (1, 82, 294, (31, 241)),
                                (2, 639, 478, (476, 408)), (2, 0, 0, (0, 0))]:
            o.write(o.stack + 8, mode)
            for register, value in [(UC_X86_REG_EBP, o.stack), (UC_X86_REG_ESI, o.window),
                                    (UC_X86_REG_EBX, x), (UC_X86_REG_EDI, y)]:
                o.cpu.reg_write(register, value)
            o.cpu.emu_start(0xa74c56, 0xa74fc7, count=70)
            self.assertEqual((o.cpu.reg_read(UC_X86_REG_EBX), o.cpu.reg_read(UC_X86_REG_EDI)), pos)
        o.write(0x115ff7c, 0x2041000)
        o.write(0x2041000, o.window)
        o.write(o.window + 44, 5)
        o.write(0x108c6f4, 0x2042000)
        o.write(0x2042020, 0x2042100)
        o.write(0x2042100, o.donkey)
        o.write(o.donkey, o.vtable)
        o.write(o.vtable + 24, 0x205b000)
        o.write(o.vtable + 52, 0x205c000)
        o.cpu.mem_write(0x205b000, bytes.fromhex('89 c8 c3'))
        o.cpu.mem_write(0x205c000, bytes.fromhex('8b 41 04 c3'))
        o.cpu.mem_write(0x983540, bytes.fromhex('8b 47 08 c2 04 00'))
        o.cpu.mem_write(0x402180, bytes.fromhex('8b 01 c3'))
        o.cpu.mem_write(0xa6c8a0, b'\xa1' + pack('<I', 0x2042200) + b'\xc3')
        o.write(0x11630c8, 1500)
        o.write(0x2042200, 2500)
        for stock, unit, gold, grams, cap in [(5, 100, 299, 0, 2), (5, 100, 199, 90, 1),
                                            (20, 100, 900, 305, 3), (7, 100, 9900, 10, 7)]:
            o.write(o.actor + 4, stock, unit)
            o.write(o.actor + 68, grams)
            o.write(o.donkey + 4, gold)
            o.cpu.reg_write(UC_X86_REG_ESP, o.stack - 512)
            o.cpu.reg_write(UC_X86_REG_EBX, 2)
            o.cpu.reg_write(UC_X86_REG_EDI, o.actor)
            o.cpu.emu_start(0xa74d10, 0xa74c0c, count=150)
            self.assertEqual(o.cpu.reg_read(UC_X86_REG_EIP), 0xa74c0c)
            self.assertEqual((o.read(o.window + 72), o.cpu.reg_read(UC_X86_REG_EAX)), (cap, 1))

    def test_listing_total(self):
        """执行 984B6A 的乘法及进位，累计超额必须在修改临时库存之前弹出 1356。"""
        o = OriginalPrivateStore()
        for total, unit, amount, stop in [(47, 536870900, 4, 0x984bbd),
                                         (48, 536870900, 4, 0x984bb4), (0, 999999999, 5, 0x984bb4)]:
            o.calls.clear()
            o.write(o.stack - 28, total, 0)
            o.write(o.stack + 20, unit, amount)
            o.cpu.reg_write(UC_X86_REG_EBP, o.stack)
            o.cpu.reg_write(UC_X86_REG_ESP, o.stack - 512)
            o.cpu.emu_start(0x984b6a, stop, count=100)
            self.assertEqual(o.cpu.reg_read(UC_X86_REG_EIP), stop)
            self.assertEqual([args for a, args in o.calls if a == 0xb2eb90],
                             [(1356,)] if stop == 0x984bb4 else [])

    def test_channel_type(self):
        """9825DB 通过 440240 比较当前频道类型，只有类型 2 能触发 23027。"""
        o = OriginalPrivateStore()
        for kind in range(11):
            with self.subTest(kind=kind):
                o.calls.clear()
                o.write(o.read(0x108bdd8) + 0x4e8, kind)
                o.call(0x982520, 0, 62)
                self.assertEqual(o.calls, [(0xb2eb90, (23027 if kind == 2 else 1351,)),
                                           (0x951100, (43, 0x2040000, 0))])

    def test_move_to_home(self):
        """89 错误 22 打开同号询问。执行两个按钮的虚表分派，确认才发 91，回包只结束等待。"""
        o = OriginalPrivateStore()
        o.call(0x9826b0, 0, 22)
        self.assertEqual(o.calls, [(0x94dee0, (1, 24)), (0xb2eb90, (1324,)),
                                  (0x951100, (89, 0x2040000, 0))])
        o.write(o.window, 0xeb10fc)
        o.write(o.window + 16, o.manager)
        buttons = (0x2041000, 0x2042000)
        o.write(o.window + 208, *buttons)
        o.write(0x107f0a0, 5)
        for pressed in range(2):
            for n, button in enumerate(buttons):
                o.write(button + 12, 5, 256 if pressed == n else 0)
            o.calls.clear()
            o.call(o.read(0xeb10fc + 8), o.window)
            events = [c for c in o.calls if c[0] not in (0x991800, 0x4498c0)]
            submit = [(0xb3ca20, (91,)), (0xb3db10, ()), (0x94e0e0, ())]
            self.assertEqual(events, (submit if pressed == 0 else []) + [(0x95c120, (o.window,))])
            self.assertEqual(o.body_bytes, b"")
        row = o.cpu.mem_read(0x4202b8 + 91 - 1, 1)[0]
        entry = o.read(0x41fff0 + row * 4)
        self.assertEqual(entry, 0x41b8a1)
        o.calls.clear()
        o.cpu.reg_write(UC_X86_REG_ESP, o.stack)
        o.cpu.emu_start(entry, 0x41ffd5, count=20)
        self.assertEqual(o.calls, [(0x94e130, ())])

    def test_receipts_and_sellout(self):
        """对照同错误码在不同命令中的提示分流，并执行最后一件售出后自动撤摊和公告的调用顺序。"""
        o = OriginalPrivateStore()
        for fn, code, key in [(0x982450, 17, 1327), (0x982740, 17, 1332), (0x982790, 59, 1333),
                              (0x9826b0, 59, 1326), (0x982450, 60, 1342), (0x982450, 70, 1480),
                              (0x982450, 116, 7543), (0x982520, 82, 1357)]:
            o.calls.clear()
            o.call(fn, 0, code)
            self.assertIn((0xb2eb90, (key,)), o.calls)
            self.assertIn((0x951100, (43, 0x2040000, 0)), o.calls)
        o.write(0x115ff7c, 0x2041000)
        o.write(0x2041000, o.window)
        o.write(o.window, 0xeacb5c)
        for left in (2, 1, 0):
            o.calls.clear()
            o.write(o.stack - 4, left)
            o.cpu.reg_write(UC_X86_REG_EBP, o.stack)
            o.cpu.reg_write(UC_X86_REG_ESP, o.stack - 1024)
            o.cpu.emu_start(0x982e1b, 0x982e4a, count=70)
            self.assertEqual(o.calls[-1], (0x951100, (43, o.stack - 528, 0)))
            self.assertEqual([args for a, args in o.calls if a == 0xb3ca20], [] if left else [(89,)])

    def test_stock_changed_before_confirm(self):
        """完整执行 9AFA30。货架变化在确认时判断，缺货只弹 1353，仍够数量才调用 9823A0。"""
        o = OriginalPrivateStore()
        shelf, slots, popup = 0x2041000, 0x2042000, 0x2043000
        o.write(0x115ff7c, 0x2044000)
        o.write(0x2044000, o.window)
        o.write(o.window + 204, shelf)
        o.write(shelf + 16, 14)
        o.write(shelf + 32, slots)
        o.write(o.vtable + 24, 0x205b000)
        o.write(o.vtable + 52, 0x205c000, 0x205a000)
        o.write(o.vtable + 68, 0x205d000)
        o.write(o.vtable + 124, 0x9823a0)
        o.cpu.mem_write(0x402180, bytes.fromhex('8b 01 c3'))
        o.cpu.mem_write(0x205b000, bytes.fromhex('89 c8 c3'))
        o.cpu.mem_write(0x205c000, bytes.fromhex('8b 41 04 c3'))
        o.cpu.mem_write(0x205d000, bytes.fromhex('b8 01 00 00 00 c2 04 00'))
        o.write(popup, o.vtable)
        o.write(popup + 220, 2, 1)
        for current in (0, 1, 2, 5):
            o.calls.clear()
            o.write(slots + 4, o.actor if current else 0)
            o.write(o.actor + 4, current, 3171)
            o.call(0x9afa30, popup)
            self.assertEqual(o.calls[-1][0], 0x205a000)
            if current < 2:
                self.assertIn((0xb2eb90, (1353,)), o.calls)
                self.assertNotIn(0xb3ca20, dict(o.calls))
            else:
                self.assertIn((0xb3ca20, (85,)), o.calls)
                self.assertEqual(o.body_bytes, pack("<HI", 1, 2))

    def test_buy_and_close(self):
        """原购买、浏览、退出和关闭函数的字段宽度。强制收摊关闭购买确认并取消仅属于商店的数量框。"""
        o = OriginalPrivateStore()
        for address, cmd, args, body in [
            (0x982340, 86, (0xabcd,), pack("<I", 0xabcd)),
            (0x9823a0, 85, (13, 211), pack("<HI", 13, 211)),
            (0x982420, 87, (), b""), (0x982400, 89, (), b""),
        ]:
            o.calls.clear()
            o.call(address, 0, *args)
            self.assertIn((0xb3ca20, (cmd,)), o.calls)
            self.assertEqual(o.body_bytes, body)
        o.write(0x115ff7c, 0x2041000)
        o.write(0x2041000, o.window)
        o.write(0x115ff78, 0x2042000)
        o.write(0x2042000, 0, 0, o.window)
        o.call(0x983570, 0)
        self.assertIn((0xb2eb90, (1336,)), o.calls)
        self.assertIn((0x951100, (43, 0x2040000, 0)), o.calls)
        self.assertIn((0x94dee0, (1, 24)), o.calls)
        o.write(o.manager + 0xf4, 0x2043000)
        o.write(0x104a048, 10)
        for mode in range(5):
            o.calls.clear()
            o.write(o.window + 0xb8, o.actor)
            o.write(0x2043028, mode)
            o.call(0x981f90, o.window)
            self.assertEqual(o.read(o.window + 0xb8), 0)
            self.assertEqual([args[0] for a, args in o.calls if a == 0x951000], [34, 35, 37, 42])
            self.assertEqual(0xa749d0 in dict(o.calls), mode in (2, 3))

    def test_donkey_follow(self):
        """横距 180 与 181 分开验证，短距停止后才退回步行速度。待机 >6000 毫秒触发进食与咀嚼。"""
        o = OriginalPrivateStore()
        o.install_follower()
        for x, y, speed, action in [
            (59, 59, [0, 0], 0), (60, 0, [134, 0], 3), (0, -60, [0, -90], 3),
            (-180, 60, [-112, 73], 3), (181, -60, [268, -73], 4), (70, 0, [268, 0], 4),
            (1, 1, [0, 0], 0), (-70, 0, [-134, 0], 3),
        ]:
            self.assertEqual(o.follow(x, y, 0), (speed, action))
        for now, expected in [(1, 0), (6001, 0), (6002, 0), (6003, 1), (6004, 2),
                              (6005, 2), (6006, 2), (6007, 2), (6008, 0)]:
            self.assertEqual(o.follow(0, 0, now)[1], expected)

    def test_donkey_lifecycle(self):
        """准备完成只撤下准备标记，收摊清除营业和绘制标记，驴子实例仍归原角色。"""
        o = OriginalPrivateStore()
        o.write(o.donkey + 0x1d0, 0x010101)
        o.write(o.donkey + 0x208, 1)
        o.call(0x4b1850, o.actor)
        self.assertEqual(o.read(o.donkey + 0x1d0), 0x010001)
        o.call(0x4b1840, o.actor)
        self.assertEqual(o.read(o.donkey + 0x1d0), 0x010000)
        self.assertEqual(o.read(o.donkey + 0x208), 0)
        self.assertEqual(o.read(o.actor + 0x72c), o.donkey)
        o.call(0x49f680, o.donkey)
        self.assertIn((0x94e0d0, (16,)), o.calls)
