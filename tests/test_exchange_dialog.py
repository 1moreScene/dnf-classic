"""在隔离 x86 映像中走交易问答、金币初始值与结果头像的原始分支。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP

from reference_skill_exe import OriginalSkills


class OriginalTradeWindows(unittest.TestCase):
    """仅为原版调用提供计时资源、字数、渲染和控件写入边界，窗口分派与定位均取 PE。"""

    def setUp(self):
        """挂接外部资源和 UI 接口，按原始实参顺序记录其调用。"""
        self.n = n = OriginalSkills()
        self.calls = []
        self.window = n.allocate(0x200)
        self.peer = n.allocate(0x300)
        self.panel = n.allocate(0xc0)
        self.label = n.allocate(0xc0)
        self.ok = n.allocate(0xc4)
        self.no = n.allocate(0xc4)
        for offset, addr in ((8, self.panel), (12, self.label), (0x64, n.allocate(0xc4)),
                             (0x68, n.allocate(0xc4)), (0xd0, self.ok), (0xd4, self.no)):
            n.write_i(self.window + offset, addr)
        for button in (self.ok, self.no):
            n.write_i(button + 0x10, 1)
            n.write_i(button + 0x1c, 57)
        n.write_vector(self.window + 0x94, [self.ok, self.no], 4, n.write_i)
        # 外部资源和字体返回受控行数，991360 → 98FDE0/98FE10 → 990FC0 仍运行原始代码。
        self.stub(0xbac6e0, 4, n.allocate(0x50), 1)
        self.stub(0xbc9630, 8, 0, 2)
        self.stub(0xbc2f20, 0, 0, code=bytes.fromhex('8b01'))
        self.stub(0xb2eb90, 0, n.allocate(8), 1)
        self.stub(0x401cd0, 0, 0)
        for va, pop in [(0xbc2bd0, 4), (0xbc2e00, 4), (0xbc2bf0, 8), (0x403780, 4),
                        (0x967c00, 40), (0xb30c10, 0), (0x403410, 8), (0xc5abcd, 0),
                        (0x40eb80, 8), (0x40ea10, 12), (0xbcf0b0, 0), (0x990810, 0)]:
            self.stub(va, pop, 0)

    def stub(self, address, pop, result, count=0, code=None):
        """用 thiscall 或 cdecl 对应栈宽替换外部依赖；可记录实际实参。"""
        def capture(cpu, va, size, extra):
            """保留 this 指针及原函数交给资源或控件层的参数。"""
            stack = cpu.reg_read(UC_X86_REG_ESP)
            args = struct.unpack('<' + 'I' * count, cpu.mem_read(stack + 4, count * 4))
            self.calls.append((va, cpu.reg_read(UC_X86_REG_ECX), args))

        body = code if code is not None else b'\xb8' + struct.pack('<I', result)
        self.n.cpu.mem_write(address, body + b'\xc2' + struct.pack('<H', pop))
        if count:
            self.n.cpu.hook_add(UC_HOOK_CODE, capture, begin=address, end=address)

    def args(self, address, receiver=None):
        """按目标调用及接收对象截取原调用记录，忽略调用者保存的其他寄存器。"""
        return [args for va, this, args in self.calls
                if va == address and (receiver is None or receiver == this)]

    def test_invitation(self):
        """A23580 执行普通、新角色、刚好一周和原版额外警示行的邀请分支。"""
        n, w = self.n, self.window
        n.write_i(w, 0xeafd84)
        n.write_i(self.peer + 4, 77)
        n.protect(0x10dc180, 9)
        n.write_i(0x108bdd8, n.allocate(64))
        n.protect(n.read_i(0x108bdd8) + 0x18, 1)
        n.protect(0x10873e0, 0)
        n.protect(0x10873d8, 0)
        self.stub(0xc5c25b, 0, 1500000000)
        self.stub(0x4010e0, 0, 0xffffffff)
        self.stub(0xbc3c70, 0, 0)
        self.stub(0xbc3bf0, 8, 0, 2)
        for age, mark, lines, h, ids in (
            (0, 0, 4, 117, [1140, 6650]), (604800, 0, 4, 117, [1140, 6650]),
            (604801, 0, 2, 91, [1140]), (604801, 100, 2, 143, [1140]),
        ):
            self.calls.clear()
            n.write_i(self.peer + 0x1dc, mark)
            n.write_i(self.label, lines)
            n.protect(self.peer + 0x28c, 1500000000 - age)
            self.assertEqual(n.call(0xa23580, [self.peer, 1], w) & 255, 1)
            self.assertEqual([v[0] for v in self.args(0xb2eb90)], [0x539b, 0x539c, *ids])
            self.assertEqual(self.args(0xbc9630, self.panel), [(463, 415 - h)])
            self.assertEqual(self.args(0xbc9630, self.ok), [(27, h - 23)])
            self.assertEqual(self.args(0xbc9630, self.no), [(84, h - 23)])
            self.assertEqual(self.args(0xbc3bf0), [(10000, 0)])

    def test_blacklist(self):
        """公开资料赋值、邀请绘制和通知 8 的 43 号窗口均按原版三个有符号阈值分流。"""
        n, w = self.n, self.window
        stack = 0x200f000
        n.write_i(w + 0xdc, 1)
        n.write_i(0x107f5ac, n.code + 0xe10)
        self.stub(n.code + 0xe10, 0, 0)
        self.stub(0x56e250, 4, self.peer)
        self.stub(0x951100, 12, 0, 3)
        # 990F79 的 +1 行距由原 BC2DE0 写回样式，BC2CD0 在绘制时读回同一位置。
        n.write_i(self.label + 4, 1)
        n.write_i(self.label + 0x70, n.allocate(0x80))
        n.write_i(self.panel + 0x14, 463)
        n.write_i(self.panel + 0x18, 246)
        n.cpu.reg_write(UC_X86_REG_ESI, w)
        self.branch(0x990f76, 0x990f99)
        self.assertEqual(self.args(0xbc9630, self.label), [(473, 264)])
        self.assertEqual(n.call(0xbc2cd0, [], self.label), 1)
        font, draw = n.allocate(4), n.allocate(4)
        n.write_i(0x1087284, font)
        n.write_i(0x116a524, draw)
        n.write_i(draw, n.allocate(0x60))
        n.write_i(font, n.allocate(0x20))
        n.write_i(n.read_i(font) + 0x18, n.code + 0xe20)
        self.stub(n.code + 0xe20, 0, 12)
        for addr, pop, size in [(0x4c, 4, 1), (0x50, 0, 0), (0x58, 0, 7)]:
            n.write_i(n.read_i(draw) + addr, n.code + 0xe30 + addr * 4)
            self.stub(n.code + 0xe30 + addr * 4, pop, 0, size)
        n.write_i(self.label, 4)
        n.write_i(self.label + 0x14, 473)
        n.write_i(self.label + 0x18, 264)
        self.stub(0xbc82a0, 0, 0, code=bytes.fromhex('8b442404 8b15') +
                  struct.pack('<I', stack - 0x40) + bytes.fromhex('8910'))
        for points, title in [(0xffffffff, 0), (99, 0), (100, 21021), (199, 21021), (200, 21022),
                              (299, 21022), (300, 21023)]:
            # 424BF5 外部读 u32，424C2A 和 439844 仍执行原始写入。439E90 的目标是对象+10h。
            n.write_i(stack - 0x40, points)
            self.branch(0x424be8, 0x424c30)
            n.cpu.reg_write(UC_X86_REG_ESP, stack - 0x5000)
            n.write_i(stack - 0x5000 + 4, stack - 0xf3c)
            n.cpu.reg_write(UC_X86_REG_ECX, self.peer)
            n.cpu.emu_start(0x439e90, 0x4395fc, count=24)
            n.cpu.emu_start(0x43983e, 0x43984a, count=4)
            self.assertEqual(n.read_i(self.peer + 0x1dc) & 0xffffffff, points)
            n.write_i(stack + 8, self.peer)
            self.branch(0x425dd6, 0x425ea9)
            ids = [(title,), (21020,)] if title else []
            self.assertEqual(self.args(0xb2eb90), ids)
            self.assertEqual([call[0] for call in self.args(0x951100)], [43] if title else [])
            n.cpu.reg_write(UC_X86_REG_ESI, w)
            self.branch(0xa231a9, 0xa23345)
            self.assertEqual(self.args(0xb2eb90), ids)
            self.assertEqual([row[1:4] for row in self.args(n.code + 0xe30 + 0x58 * 4)],
                             [(473, 327, 0xff0000ff)] if title else [])
            if title:
                style = self.args(n.code + 0xe30 + 0x4c * 4)[0][0]
                self.assertEqual(bytes(n.cpu.mem_read(style + 2, 4)), struct.pack('<HH', 144, 4))

    def test_confirm(self):
        """比较 91 和 43 的实际 +10 分派，按原居中规则安置问答与单按钮提示。"""
        n, w = self.n, self.window
        n.write_i(w, 0xeb0ab4)
        for new, lines, ids, height in ((0, 3, [2005], 104), (1, 5, [6652, 6653], 130)):
            self.calls.clear()
            n.write_i(self.label, lines)
            n.call(n.read_i(0xeb0ab4 + 0x10), [n.allocate(8), new], w)
            self.assertEqual([v[0] for v in self.args(0xb2eb90)], ids)
            self.assertEqual(self.args(0xbc9630, self.panel), [(236, (480 - height) // 2)])
            self.assertEqual(self.args(0xbc9630, self.ok), [(27, height - 23)])
            self.assertEqual(self.args(0xbc9630, self.no), [(84, height - 23)])
        n.write_i(w, 0xeafc4c)
        n.write_i(self.no + 0x10, 0)
        for lines, height in [(1, 65), (2, 78), (4, 104)]:
            self.calls.clear()
            n.write_i(self.label, lines)
            n.call(n.read_i(0xeafc4c + 0x10), [n.allocate(8), 0], w)
            self.assertEqual(self.args(0xbc9630, self.panel), [(236, (480 - height) // 2)])
            self.assertEqual(self.args(0xbc9630, self.ok), [(56, height - 23)])
            self.assertFalse(self.args(0xbc9630, self.no))

    def test_result_header(self):
        """9D1850 选择模式，9D1450 对玩家取图和画头像，礼包等来源跳过两项。"""
        n, w = self.n, self.window
        n.write_i(self.panel + 0x14, 206)
        n.write_i(self.panel + 0x18, 142)
        n.write_i(self.panel + 0x1c, 228)
        n.write_i(self.panel + 0x20, 195)
        table, draw = n.allocate(8), n.code + 0xc20
        n.write_i(self.peer, table)
        n.write_i(table + 4, draw)
        n.write_i(w + 0xe0, self.ok)
        n.write_i(self.ok, n.allocate(0x30))
        n.write_i(n.read_i(self.ok) + 0x28, n.code + 0xc60)
        self.stub(n.code + 0xc60, 4, 0)
        self.stub(0x56e250, 4, self.peer)
        self.stub(0x9585c0, 0, 0)
        self.stub(0x990880, 4, 0)
        self.stub(0xbba750, 0, 0)
        self.stub(0xbcbaf0, 12, 0, 3)
        self.stub(draw, 28, 0, 7)
        for actor, title in ((23, 1115), (-3, 21001), (0xffff, 1114), (0x10000, 5566), (0x10001, 21391)):
            self.calls.clear()
            n.call(0x9d1850, [0, actor], w)
            n.call(0x9d1450, [self.panel], w)
            self.assertEqual(self.args(0xb2eb90), [(title,)])
            self.assertEqual(self.args(0xbac6e0), [(89,)] if actor == 23 else [])
            self.assertEqual([v[:2] for v in self.args(0xbcbaf0)], [(221, 153)] if actor == 23 else [])
            self.assertEqual(self.args(draw), [(222, 154, 24, 24, 0, 0, 255)] if actor == 23 else [])

    def test_amount(self):
        """A74BA0 在空间 4 对金币取背包与已暂存之和作上限，初值交给原 %d 格式串。"""
        n, w = self.n, self.window
        table = n.allocate(0x40)
        session, bag, slots = n.allocate(32), n.allocate(64), n.allocate(16)
        n.write_i(0x108c708, session)
        n.write_i(session + 0x10, bag)
        n.write_i(bag + 0x20, slots)
        own, offered = n.allocate(16), n.allocate(16)
        n.write_i(slots, offered)
        n.write_i(own, table)
        n.write_i(offered, table)
        self.stub(0xa74af0, 4, own)
        for offset, pop, code in [(0x1c, 4, 'b801000000'), (0x18, 0, '8bc1'), (0x34, 0, '8b4104')]:
            at = n.code + 0xc00 + offset * 2
            n.write_i(table + offset, at)
            self.stub(at, pop, 0, code=bytes.fromhex(code))

        def formatted(cpu, address, size, user):
            """在格式化前停止，保留选中的格式和数字，不执行后续系统鼠标操作。"""
            stack = cpu.reg_read(UC_X86_REG_ESP)
            self.calls.append((address, w, (n.read_i(stack + 12), n.read_i(stack + 16))))
            cpu.emu_stop()

        n.cpu.hook_add(UC_HOOK_CODE, formatted, begin=0x401cd0, end=0x401cd0)
        self.assertEqual(n.cpu.mem_read(0xd0b168, 6), '%d\0'.encode('utf-16le'))
        for left, gold in [(0, 0), (10000, 0), (9500, 500)]:
            self.calls.clear()
            n.write_i(own + 4, left)
            n.write_i(offered + 4, gold)
            n.call(0xa74ba0, [1, 0, 0, 4, 0, 0, 0], w)
            self.assertEqual(self.args(0x401cd0), [(0xd0b168, gold)])
            self.assertEqual(n.read_i(w + 0x48), left + gold)

    def test_amount_caption(self):
        """980160 对双方分别追加金额，验证首行的等级、来源与原换行格式。"""
        n, w = self.n, self.n.allocate(0x300)
        n.cpu.mem_write(0x9810e0, bytes.fromhex('c21400'))
        self.stub(0x401020, 0, 0)
        self.stub(0xc5abe3, 0, 0)
        self.assertEqual(n.cpu.mem_read(0xeaecf8, 20), 'Lv.%d %s\n\0'.encode('utf-16le'))
        self.assertEqual(n.cpu.mem_read(0xeaed0c, 8), ' %s\0'.encode('utf-16le'))

        def record(cpu, va, size, user):
            """记录原数值、等级格式的参数，以及主客角色各自的名称对象。"""
            stack = cpu.reg_read(UC_X86_REG_ESP)
            args = (n.read_i(stack + 12), n.read_i(stack + 16)) if va == 0x401cd0 else ()
            self.calls.append((va, cpu.reg_read(UC_X86_REG_ECX), args))

        for va in (0x401cd0, 0xb30c10):
            n.cpu.hook_add(UC_HOOK_CODE, record, begin=va, end=va)
        for side, level, gold in [(0, 1, 0), (1, 55, 500)]:
            person = n.allocate(0x300)
            n.write_i(w + 0xf8 + side * 4, person)
            n.protect(person + 0x24, level)
            self.calls.clear()
            self.assertEqual(n.call(0x980160, [side, gold], w), w + 0x190 + side * 128)
            self.assertEqual(self.args(0xb30c10, person + 0x10), [()])
            formats = self.args(0x401cd0)
            self.assertEqual(formats[0][0], 0xeaed0c)
            self.assertEqual(formats[-1], (0xeaecf8, level))
            self.assertEqual(formats[1], (0xd0b168, 0) if gold == 0 else (0xd2084c, 5))

    def branch(self, start, end, eax=0, ecx=0):
        """为报文分派中的局部入口准备同一私有栈帧，限定原分支的运行范围。"""
        n = self.n
        n.cpu.reg_write(UC_X86_REG_EBP, 0x200f000)
        n.cpu.reg_write(UC_X86_REG_ESP, 0x200a000)
        n.cpu.reg_write(UC_X86_REG_EAX, eax)
        n.cpu.reg_write(UC_X86_REG_ECX, ecx)
        n.cpu.reg_write(UC_X86_REG_EDI, 0)
        self.calls.clear()
        n.cpu.emu_start(start, end, count=10000)

    def test_accept_and_move(self):
        """11 成功回执只开交易栏。19 六种背包移动方向都重置双方并启动 +18h。"""
        n = self.n
        session = n.allocate(0x80)
        n.write_i(0x108c708, session)
        n.write_i(0x200f000 - 0x59, 1)
        n.write_i(0x200f000 - 0x2d8, 77)
        self.stub(0x48cd10, 0, 0)
        self.stub(0xbc8210, 0, 0, code=bytes.fromhex("8b442404 c60000"))
        self.stub(0xbc3cb0, 4, 0, 1)
        self.stub(0xbc3c70, 0, 0)
        self.stub(0xbc3bf0, 8, 0, 2)
        self.stub(0x953440, 8, 0, 2)
        self.stub(0x951100, 12, 0, 3)
        self.branch(0x411d02, 0x411d56)
        self.assertEqual(n.read_i(session + 4), 77)
        self.assertEqual(self.args(0x953440), [(3, 0)])
        self.assertEqual(self.args(0x951100), [])
        self.stub(0x449930, 0, self.peer)
        self.stub(0x487270, 16, 1, 4)
        self.stub(0x48cf90, 8, 0, 2)
        for storage in (0, 1, 7):
            for source, target in [(storage, 4), (4, storage)]:
                n.write_i(0x200f000 - 0xe, target)
                self.branch(0x412d55, 0x412eae, source, target)
                self.assertEqual(self.args(0x48cf90, session), [(0, 0), (1, 0)])
                self.assertEqual(self.args(0xbc3cb0, session + 0x18), [(1,)])
                self.assertEqual(self.args(0xbc3bf0, session + 0x18), [(0, 0)])

    def test_rejections(self):
        """邀请、接受、移动与状态失败按原调用区分聊天、窗口和诊断输出。"""
        n = self.n
        n.write_i(0x108c6f0, self.window)
        n.write_i(self.window + 0x50, self.label)
        n.write_i(0x200f000 - 0x14, 1)
        n.write_i(0x107f5a8, n.code + 0xc80)
        self.stub(n.code + 0xc80, 0, 0, 1)
        self.stub(0x951100, 12, 0, 3)
        self.stub(0xa5bd20, 20, 0, 5)
        for start, ids in [(0x411ad9, (698, 702, 705)), (0x411dee, (707, 711, 714))]:
            for code, key in zip((3, 18, 19), ids):
                if start == 0x411ad9:
                    self.branch(start, 0x41ffd5, 1, code)
                else:
                    self.branch(start, 0x41ffd5, code)
                self.assertEqual(self.args(0xb2eb90), [(key,)])
                self.assertEqual(self.args(0xa5bd20)[0][2], 22 if key in (698, 702, 707) else 25)
                self.assertFalse(self.args(0x951100))
        self.branch(0x411dee, 0x41ffd5, 0x83)
        self.assertFalse(self.args(0xb2eb90))
        for code, key in [(1, 752), (4, 753), (7, None), (17, None), (19, None)]:
            self.branch(0x414762, 0x41ffd5, code)
            self.assertEqual(self.args(0xb2eb90), [(key,)] if key else [])
            self.assertEqual([v[0] for v in self.args(0x951100)], [43] if key else [])
        for code, key in [(17, 738), (18, 739), (19, 740), (8, 741), (14, 742), (23, 743)]:
            self.branch(0x412f05, 0x413017, code)
            self.assertEqual(self.args(0xb2eb90), [(key,)])
            modal = key in (741, 742)
            self.assertEqual([v[0] for v in self.args(0x951100)], [43] if modal else [])
            self.assertEqual(bool(self.args(n.code + 0xc80)), not modal)
