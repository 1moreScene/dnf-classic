"""核验师徒原版指令和 854×480 宽屏角色窗口，使用隔离 CPU 和本地客户端测试程序。"""
from pathlib import Path
import os
import struct
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[1]


class NativeMentor(unittest.TestCase):
    """除输入、计时、网络和图形调用边界外，执行项目固定 SHA-256 对应的原版指令。"""

    def setUp(self):
        """师父始终占首槽，四个徒弟包含离线、其他频道和有本机 USERINFO 三种状态。"""
        from reference_game_windows_exe import OriginalGameWindows
        self.vm = vm = OriginalGameWindows()
        self.first, self.arg, self.window, self.vtable = 0x2020000, 0x2030000, 0x2040000, 0x2050000
        vm.write(0x108C6E0, vm.manager)
        vm.write(vm.manager + 8, self.first, self.first + 5 * 0x154)
        for i, channel in enumerate([10, -1, 2, 1, 10]):
            at = self.first + i * 0x154
            vm.cpu.mem_write(at + 4, (f"角色{i}\0").encode("utf-16le"))
            vm.write(at + 0x14, 3, 7)
            vm.write(at + 0x30, channel)
            if i == 3:
                vm.write(at + 0x38, vm.manager)

    def test_request_and_reply(self):
        """检查 572820 和 5728A0 包括师父下标 0 的关系判断，以及邀请的两种单字节答复。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP

        vm, seen = self.vm, []

        def record(cpu, address, _size, _data):
            """在封包、UI 提示和写字节处记录参数。"""
            arg = vm.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
            seen.append((address, vm.read(arg) & 255 if address == 0xB3CB00 else arg))

        for addr, pop in [(0xB2EB90, 0), (0x951100, 12), (0xB3CA20, 4),
                          (0x43F6B0, 4), (0xB3DB10, 0), (0xB71110, 0),
                          (0x43F640, 4), (0xB3CB00, 8)]:
            vm.cpu.mem_write(addr, b'\xc2' + struct.pack('<H', pop))
            if addr in (0xB2EB90, 0xB3CA20, 0xB3CB00):
                vm.cpu.hook_add(UC_HOOK_CODE, record, begin=addr, end=addr)
        for entry, name, value in [(0x572820, '角色0', 1522), (0x572820, '角色4', 1522),
                                   (0x572820, '新角色', 79), (0x572820, "新'角色", 143),
                                   (0x5728A0, '角色0', 81), (0x5728A0, '不存在', 1523)]:
            seen.clear()
            vm.cpu.mem_write(self.arg, (name + '\0').encode('utf-16le'))
            vm.call(entry, vm.manager, self.arg)
            self.assertEqual(seen, [(0xB3CA20 if value in (79, 81) else 0xB2EB90, value)])
        for fn, value in [(0x9E3D10, 1), (0x9E3D40, 2)]:
            seen.clear()
            vm.call(fn, self.window)
            self.assertEqual(seen, [(0xB3CA20, 80), (0xB3CB00, value)])

    def test_title_binding(self):
        """验证原版默认键位和窗口标题格式化路径，避免把只占两像素的单引号误认为空白。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_ESI, UC_X86_REG_ESP

        vm, args = self.vm, []

        def record(cpu, address, _size, _data):
            """记录按键写入参数，以及共享排版函数接收的词条和 UTF-16LE 键名。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            if address == 0xB47D50:
                args.append((cpu.reg_read(UC_X86_REG_ECX), vm.read(sp + 4), vm.read(sp + 8)))
            elif address == 0xB47940:
                args.append((cpu.reg_read(UC_X86_REG_ECX), vm.read(sp + 4)))
                return
            else:
                args.append((vm.read(sp + 12), vm.read(sp + 16)))
            cpu.emu_stop()

        for addr in (0xB47D50, 0xB47940, 0x401CD0):
            vm.cpu.hook_add(UC_HOOK_CODE, record, begin=addr, end=addr)
        vm.cpu.reg_write(UC_X86_REG_ESP, vm.stack)
        vm.cpu.emu_start(0x44F764, vm.stop, count=12)
        self.assertEqual(args, [(0x108CA78, 54, 106)])
        vm.cpu.mem_write(0xB2EB90, b'\x8b\x44\x24\x04\xc3')
        vm.cpu.reg_write(UC_X86_REG_ESI, self.window)
        for key, label in [(106, 0xD33EA4), (134, 336)]:
            args.clear()
            vm.cpu.mem_write(0xB47940, b'\xb8' + struct.pack('<I', key) + b'\xc2\x04\x00')
            vm.cpu.ctl_remove_cache(0xB47940, 0xB47948)
            vm.cpu.reg_write(UC_X86_REG_ESP, vm.stack)
            vm.cpu.emu_start(0x9DE67C, vm.stop, count=64)
            self.assertEqual(args, [(0x108CA78, 54), (21248, label)])
        self.assertEqual(vm.read(0xD33EA4), ord("'"))

    def test_player_menu(self):
        """执行完整角色和姓名菜单的师徒分支，跟踪操作 A/B 经过实际虚表和窗口 81。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import (
            UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
            UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP,
        )
        vm, commands, calls = self.vm, [], []
        vm.write(vm.manager, 0xD33ED4)
        self.assertEqual(vm.read(vm.read(vm.manager) + 4), 0x572820)
        self.assertEqual(vm.read(vm.read(vm.manager) + 8), 0x5728A0)
        self.assertEqual(vm.read(0xEB12FC), 0x9E3D10)
        self.assertEqual(vm.read(0xEB1300), 0x9E3D40)
        root, button, vector, blocked = (self.vtable+i for i in (0x100, 0x200, 0x300, 0x400))
        vm.write(self.window + 0x58, root)
        vm.write(self.window + 0x84, button, button)
        vm.write(button, self.vtable)
        vm.write(self.vtable + 0x10, self.vtable + 0x40)

        def record(cpu, address, _size, _data):
            """保持分支和查名指令不动，仅记录登记、提交和显示窗口的边界。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            if address == 0x407070:
                commands.append(vm.read(vm.read(sp + 4)))
            elif address == 0x572820:
                calls.append((address, vm.read(sp + 4)))
            else:
                calls.append((address, *struct.unpack('<3I', cpu.mem_read(sp + 4, 12))))

        for addr, n in [(0x43FDE0, 0), (0xBC9630, 8), (self.vtable + 0x40, 4),
                        (0x407070, 4), (0x572820, 4), (0x951100, 12)]:
            vm.cpu.mem_write(addr, b'\xc2' + struct.pack('<H', n))
            if addr in (0x407070, 0x572820, 0x951100):
                vm.cpu.hook_add(UC_HOOK_CODE, record, begin=addr, end=addr)
        vm.cpu.mem_write(0xB30C10, b'\xb8'+struct.pack('<I', self.arg)+b'\xc3')
        vm.cpu.mem_write(0x572970, b'\xa1'+struct.pack('<I', blocked)+b'\xc2\x04\x00')

        def run(start, end):
            """角色名指针与菜单容器通过当前原代码块的入参寄存器提供。"""
            for reg, val in [(UC_X86_REG_EBP, vm.stack), (UC_X86_REG_ESP, vm.stack - 0x1000),
                             (UC_X86_REG_ESI, self.window), (UC_X86_REG_EDI, vector),
                             (UC_X86_REG_EAX, self.arg), (UC_X86_REG_EBX, self.arg)]:
                vm.cpu.reg_write(reg, val)
            vm.cpu.emu_start(start, end, count=10000)

        for name, ignored, local, remote in [('角色0', -1, [11], [11]), ('角色2', 0, [11], [11]),
                                              ('新角色', -1, [10], []), ('新角色', 0, [], [])]:
            vm.cpu.mem_write(self.arg, (name + '\0').encode('utf-16le'))
            vm.write(blocked, ignored)
            commands.clear()
            run(0xA73FC9, 0xA740AA)
            self.assertEqual(commands, local, (name, ignored))
            commands.clear()
            run(0xA72C2F, 0xA72C99)
            self.assertEqual(commands, remote, (name, ignored))
        for index in (10, 11):
            run(vm.read(0xA6E4A8 + 4*index), 0xA6E479)
        self.assertEqual(calls, [(0x572820, self.arg), (0x951100, 81, self.arg, 0)])

    def test_members(self):
        """验证空师父、徒弟计数、分组三轮稳定顺序，及师父和徒弟的行边界。"""
        vm = self.vm
        self.assertEqual(vm.call(0x572740, vm.manager), self.first)
        vm.write(self.first + 0x14, 0)
        self.assertEqual(vm.call(0x572740, vm.manager), 0)
        self.assertEqual(vm.call(0x5723B0, vm.manager), 4)
        self.assertEqual(vm.call(0x5727B0, vm.manager, 0), self.first + 0x154)
        self.assertEqual(vm.call(0x5727B0, vm.manager, 4), 0)
        vm.call(0x9DF510, self.window)
        start, end = vm.read(self.window + 0x1A8), vm.read(self.window + 0x1AC)
        self.assertEqual([vm.read(addr) for addr in range(start, end, 4)], [2, 1, 3, 0])
        vm.write(self.window + 8, self.arg)
        vm.write(self.arg + 0x14, 0, 0)
        for fn, x, y, expected in [(0x9DC010, -1, 69, 1), (0x9DC010, 195, 86, 1),
                                   (0x9DC010, 196, 86, 0), (0x9DC010, 195, 87, 0),
                                   (0x9DC580, 37, 107, 0), (0x9DC580, 207, 124, 0),
                                   (0x9DC580, 208, 124, -1), (0x9DC580, 37, 125, -1),
                                   (0x9DC580, 37, 126, 1), (0x9DC580, 37, 183, -1)]:
            for addr, val in [(0xBCF120, x), (0xBCF130, y)]:
                vm.cpu.mem_write(addr, b'\xb8' + struct.pack('<i', val) + b'\xc3')
                vm.cpu.ctl_remove_cache(addr, addr + 6)
            self.assertEqual(vm.call(fn, self.window), expected & 0xffffffff, (fn, x, y))

    def test_invitation(self):
        """窗口 83 只在城镇读取 1512，格式参数依次为等级与姓名，正文行数决定高度。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP

        vm, seen = self.vm, []
        stage, button, body = self.arg + 0x100, self.arg + 0x104, self.arg + 0x200
        vm.write(self.window, self.vtable)
        vm.write(self.window + 8, body)
        vm.write(self.vtable + 0x20, button)
        vm.cpu.mem_write(self.arg, '师父甲\0'.encode('utf-16le'))
        vm.cpu.mem_write(0x402180, b'\xa1' + struct.pack('<I', stage) + b'\xc3')

        def record(cpu, address, _size, _data):
            """读取词条、格式入参、窗口行列和计时器参数，不提交实际 UI。"""
            sp = cpu.reg_read(UC_X86_REG_ESP)
            skip, count = {0xB2EB90: (0, 1), 0x401CD0: (3, 2), button: (0, 2),
                           0xBC3BF0: (0, 2)}[address]
            seen.append(tuple(vm.read(sp + 4 * (1 + skip + i)) for i in range(count)))

        for address, pop in [(0xB2EB90, 0), (0x401CD0, 0), (0xBC2BD0, 4), (0xBC2E00, 4),
                             (0xBC2BF0, 8), (button, 8), (0xBC9630, 8), (0xBC3C70, 0),
                             (0xBC3BF0, 8)]:
            vm.cpu.mem_write(address, b'\xc2' + struct.pack('<H', pop))
            if address in {0xB2EB90, 0x401CD0, button, 0xBC3BF0}:
                vm.cpu.hook_add(UC_HOOK_CODE, record, begin=address, end=address)
        for page, lines in [(0, 1), (2, 1), (1, 3), (1, 4)]:
            seen.clear()
            vm.write(stage, page)
            vm.cpu.mem_write(0xBC2F20, b'\xb8' + struct.pack('<I', lines) + b'\xc3')
            vm.cpu.ctl_remove_cache(0xBC2F20, 0xBC2F26)
            result = vm.call(0x9E3D70, self.window, self.arg, 31)
            self.assertEqual(result & 255, int(page == 1))
            self.assertEqual(seen, [(1512,), (31, self.arg), (14, lines + 5), (5000, 0)]
                             if page == 1 else [])

    def test_timeout(self):
        """执行原窗口每帧判定，4999 毫秒不关闭，5000 毫秒先走否的虚表再关闭。"""
        from unicorn import UC_HOOK_CODE

        vm, seen = self.vm, []

        def record(_cpu, address, _size, _data):
            """按虚表目标记录接受、拒绝和关闭顺序。"""
            seen.append(address)

        vm.write(self.window, self.vtable)
        vm.write(self.window + 0xD0, self.arg, self.arg + 0x40)
        vm.cpu.mem_write(0x991800, b'\xc3')
        vm.cpu.mem_write(0x402180, b'\xb8' + struct.pack('<I', 5000) + b'\xc3')
        for offset in [0x38, 0x60, 0x64]:
            target = self.vtable + 0x100 + offset
            vm.write(self.vtable + offset, target)
            vm.cpu.mem_write(target, b'\xc3')
            vm.cpu.hook_add(UC_HOOK_CODE, record, begin=target, end=target)
        for ms in [4999, 5000]:
            vm.cpu.mem_write(0xBC3B90, b'\xb8' + struct.pack('<I', ms) + b'\xc3')
            vm.cpu.ctl_remove_cache(0xBC3B90, 0xBC3B96)
            vm.call(0x9E3E50, self.window)
            self.assertEqual(seen, [] if ms < 5000 else [self.vtable + 0x164, self.vtable + 0x138])

    def test_request_messages(self):
        """执行原版错误跳表，查看取词条、仅记日志和通用错误分支。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ESP

        vm, seen = self.vm, []

        def record(cpu, address, _size, _data):
            """读取 B2EB90 唯一实参，在字体和本地日志边界停止。"""
            seen.append(vm.read(cpu.reg_read(UC_X86_REG_ESP) + 4) if address == 0xB2EB90 else None)
            cpu.emu_stop()

        for addr in (0xB2EB90, 0x41AA22, 0x41AABC):
            vm.cpu.hook_add(UC_HOOK_CODE, record, begin=addr, end=addr)
        cases = {41: None, 42: 1529, 43: 1528, 44: 1504, 45: 1505, 46: 1506, 47: None,
                 49: 1526, 50: 1530, 51: 1530, 52: 1503, 53: 1502, 54: 4763, 55: 5448, 90: 6424}
        for code in range(1, 256):
            seen.clear()
            vm.cpu.reg_write(UC_X86_REG_EAX, code)
            vm.cpu.reg_write(UC_X86_REG_EBP, vm.stack)
            vm.cpu.reg_write(UC_X86_REG_ESP, vm.stack - 0x4000)
            vm.cpu.emu_start(0x41A9ED, vm.stop, count=32)
            self.assertEqual(seen, [cases.get(code, 1507)], code)

    def test_refresh(self):
        """执行开页和收包原计时器，超出请求或收包的限时重新发送 82，强制刷新忽略限时。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP

        vm, seen = self.vm, []

        def record(cpu, _address, _size, _data):
            """记录原 CHN 命令码。"""
            seen.append(vm.read(cpu.reg_read(UC_X86_REG_ESP) + 4))

        vm.cpu.mem_write(0x402180, b'\x31\xc0\xc3')
        for addr, pop in [(0xBC3C70, 0), (0xBC3BF0, 8), (0xB3CA20, 4), (0xB3DB10, 0)]:
            vm.cpu.mem_write(addr, b'\xc2' + struct.pack('<H', pop))
        vm.cpu.hook_add(UC_HOOK_CODE, record, begin=0xB3CA20, end=0xB3CA20)
        for ms, received, forced, expected in [(0, False, 0, [82]), (2999, False, 0, []),
                                                (3000, False, 0, [82]), (9999, True, 0, []),
                                                (10000, False, 0, [82]), (0, True, 1, [82])]:
            seen.clear()
            vm.cpu.mem_write(0xBC3B90, b'\xb8' + struct.pack('<I', ms) + b'\xc3')
            vm.cpu.ctl_remove_cache(0xBC3B90, 0xBC3B96)
            if received:
                vm.call(0x5721E0, vm.manager)
            vm.call(0x572400, vm.manager, forced)
            self.assertEqual(seen, expected, (ms, received, forced))

    def test_mentor_row(self):
        """执行 9DC280 与 9DBE50，核对师父和徒弟图层、角色头像、频道数字及进度绘制起点。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP

        vm, seen = self.vm, []
        surface, portrait, font, digits, gauge = self.arg, self.vtable + 4, self.vtable + 8, 0xBB6D10, 0x9DC0C0
        vm.write(0x116A524, surface)
        vm.write(self.window + 8, surface + 0x100)
        vm.write(surface, self.vtable)
        vm.write(self.vtable + 0x4c, self.vtable + 16, self.vtable + 20)
        vm.write(self.vtable + 0x58, font)
        vm.write(vm.manager, self.vtable + 0x100)
        vm.write(self.vtable + 0x104, portrait)
        vm.cpu.mem_write(self.vtable + 16, b'\xc2\x04\x00')
        vm.cpu.mem_write(self.vtable + 20, b'\xc3')
        vm.cpu.mem_write(0xBAC6E0, b'\x8b\x44\x24\x04\xc2\x04\x00')
        vm.cpu.mem_write(0x56D570, b'\xb0\x01\xc3')
        arg_count = {0xBCBAF0: 3, digits: 4, gauge: 3, font: 7, portrait: 7}

        def record(cpu, address, _size, _data):
            """在图形或字体调用边界获取实际参数，保留原版坐标、着色与分支。"""
            n = arg_count[address]
            args = struct.unpack(f'<{n}I', cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP) + 4, 4 * n))
            seen.append((address, args))

        for addr, n in arg_count.items():
            vm.cpu.mem_write(addr, b'\xc2' + struct.pack('<H', 0 if addr == font else 4*n))
            vm.cpu.hook_add(UC_HOOK_CODE, record, begin=addr, end=addr)

        def render(index, locked, link):
            """从相同的 USERINFO 和名单取当前一行，师父固定在首行。"""
            seen.clear()
            member = 0 if index is None else self.first + 0x154 * index
            vm.call(0x9DC280, self.window, 2 if link == 2 else 40, 70 if link == 2 else 108, member, locked, link)
            return [v for fn, v in seen if fn == 0xBCBAF0]

        self.assertEqual(render(None, 1, 0), [(40, 108, 180), (94, 115, 182)])
        self.assertEqual(render(None, 0, 0), [(40, 108, 179), (94, 115, 182), (40, 108, 179)])
        self.assertEqual(render(0, 0, 2), [(2, 70, 179), (163, 71, 269), (10, 86, 184)])
        self.assertIn((digits, (166, 78, 10, 0xffffffff)), seen)
        self.assertIn((gauge, (0xfffffff7, 72, self.first)), seen)
        self.assertEqual(render(1, 0, 1), [(40, 108, 179), (163, 109, 269)])
        self.assertNotIn(digits, dict(seen))
        self.assertEqual(dict(seen)[font][1:5], (63, 111, 0xff777777, 0xEB5090))
        self.assertEqual(render(3, 0, 1), [(163, 109, 155), (29, 105, 184)])
        self.assertIn((portrait, (40, 108, 16, 16, 0, 0, 255)), seen)
        self.assertEqual(dict(seen)[font][1:5], (63, 111, 0xffb4cbd9, 0xEB5090))
        vm.write(vm.manager + 0x274, 1)
        self.assertEqual(render(3, 0, 0), [(163, 109, 158), (29, 97, 185)])
        vm.write(self.first + 3*0x154 + 0x13c, 1)
        self.assertEqual(render(3, 0, 0), [(40, 108, 179), (204, 109, 269), (29, 97, 185)])

    def test_intimacy(self):
        """执行亲密度 x87 计算、截断、数字选帧与公共图面的裁剪设置，只替换取帧和绘制。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP

        vm, seen = self.vm, []

        def record(cpu, _address, _size, _data):
            """在 DrawSprite 入口读取坐标和 IMG 帧号。"""
            seen.append(struct.unpack("<3I", cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP) + 4, 12)))

        vm.write(0x116A524, self.arg)
        vm.cpu.mem_write(0xBAC6E0, b'\x8b\x44\x24\x04\xc2\x04\x00')
        vm.cpu.mem_write(0xBCBAF0, b'\xc2\x0c\x00')
        vm.cpu.mem_write(0x4012D0, b'\xc3')
        vm.cpu.hook_add(UC_HOOK_CODE, record, begin=0xBCBAF0, end=0xBCBAF0)
        for level, digits in [(0, (367, 367)), (9, (367, 366)), (10, (358, 367))]:
            for progress, width in [(0, 0), (50, 14), (99, 28), (100, 29)]:
                seen.clear()
                vm.write(self.first + 0x144, level, progress, 100)
                vm.call(0x9DC0C0, self.window, 0, 0, self.first)
                self.assertEqual(seen, [(192, 0, 356), (205, 1, digits[0]), (210, 1, digits[1]), (216, 2, 357)])
                clip = struct.unpack("<4h", vm.cpu.mem_read(self.arg + 0x28, 8))
                self.assertEqual(clip, (216, 2, 216 + width, 7), (level, progress))

    def test_chinese_captions(self):
        """验收 Citris-60 中文图中文字替换的原 DLL 偏移和 Unicode 词条。"""
        import hashlib
        source = Path(os.environ.get('CITRIS60', Path.home() / 'Downloads/Citris60-1.1.0-full/Citris-60'))
        dll = source / 'Citris.dll'
        if not dll.is_file():
            self.skipTest('请设置 CITRIS60 指向原版 Citris-60')
        data = dll.read_bytes()
        self.assertEqual(hashlib.sha256(data).hexdigest(), '786ed3eabc78401218dc83d20aa408fcba632b549e56cd857df611e2e9e19023')
        for offset, label in [(0x49488, '等级'), (0x49490, '角色名'), (0x49498, '状态'), (0x494A0, '亲密度'),
                              (0x4EB40, '名称:')]:
            self.assertTrue(data.startswith((label + '\0').encode('utf-16le'), offset), label)


class ClientMentor(unittest.TestCase):
    """调用 Rust 实际控件、字体、原版资源和公共渲染路径。"""

    def test_windows(self):
        """检查名册、姓名操作、邀请超时、状态同步及提示的离屏测试确实执行。"""
        binary = os.getenv("DNF_MENTOR_CLIENT_TEST")
        cmd = [binary, 'game_ui::mentor::tests', '--test-threads=1'] if binary else [
            'cargo', 'test', '--offline', '-p', 'dnf-client', '--lib',
            'game_ui::mentor::tests', '--', '--test-threads=1']
        result = subprocess.run(cmd, cwd=ROOT, text=True, stdout=subprocess.PIPE)
        self.assertEqual(result.returncode, 0, result.stdout)
        for case in ['roster_and_actions', 'invitation_and_conflict', 'refresh_and_presence']:
            self.assertIn('game_ui::mentor::tests::' + case + ' ... ok', result.stdout)


if __name__ == '__main__':
    unittest.main()
