"""Citris-60 驱魔师被动原指令的隔离执行，外部读表、时间与网络输出由测试截获。"""
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EDI,
                               UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_game_windows_exe import OriginalGameWindows


def intercept(exe, entry, pop, read):
    """保留原调用约定，按栈上参数提供读表、外部时间与外部环境。"""
    def capture(cpu, address, size, user):
        """原指令执行到被调用者入口后才取参数。"""
        start = cpu.reg_read(UC_X86_REG_ESP) + 4
        cpu.reg_write(UC_X86_REG_EAX, read(start) & 0xFFFFFFFF)

    exe.cpu.mem_write(entry, b"\xc2" + struct.pack("<H", 4 * pop))
    exe.cpu.hook_add(UC_HOOK_CODE, capture, begin=entry, end=entry)


class ExorcistMastery(unittest.TestCase):
    """只访问项目同版映像，不连接客户端进程。"""

    def test_home_run_dispatch(self):
        """在原版调用点实测关闭主体碰撞后第 4 帧与末击是否仍能给唯一受体发 13h。"""
        exe = OriginalGameWindows()
        actor, target, table = exe.manager, exe.manager + 0x4000, exe.manager + 0x8000
        ani, point, children, child = table + 0x900, table + 0xB00, table + 0xF00, table + 0x1000
        exe.write(actor, table)
        exe.write(target, table)
        exe.write(child, table)
        exe.write(actor + 0x2104, children, children + 4)
        exe.write(children, child)
        exe.write(actor + 0x347C, target)
        exe.write(actor + 0x34F4, 1)
        exe.write(ani + 0xF8, 4)
        exe.write(0x108C6E8, actor)
        for at in (actor, child):
            exe.write(at + 0x49C, 0x0101)
        for slot in (0x2EC, 0x2F4, 0x2F8, 0x308):
            routine = exe.read(0xDF389C + slot)
            self.assertEqual(routine, exe.read(0xDF48A4 + slot))
            exe.write(table + slot, routine)
        for start in (0x76360E, 0x763903):
            self.assertEqual(exe.cpu.mem_read(start, 4), bytes.fromhex("6a 00 6a 01"))

        def defense(args):
            """+32C 必须取受体为 this，攻击者是第二个参数。"""
            self.assertEqual(exe.cpu.reg_read(UC_X86_REG_ECX), target)
            self.assertEqual(exe.read(args + 4), actor)
            self.assertEqual(exe.read(exe.read(args)), 100)
            exe.write(exe.read(args), percent)
            return reaction

        def packet(cpu, address, size, user):
            """在网络管理器调用前截获操作码和分组。"""
            p = cpu.reg_read(UC_X86_REG_ESP)
            sent.append((exe.read(p), exe.read(p + 4)))
            cpu.emu_stop()

        def callback(args):
            """+25C、+260 的第三参数低字节是 STUCK。"""
            seen.append((exe.cpu.reg_read(UC_X86_REG_ECX), exe.read(args), exe.read(args + 8) & 255))
            return 0

        exe.cpu.hook_add(UC_HOOK_CODE, packet, begin=0x4FB219, end=0x4FB219)
        for slot, count, call in (
            (0x100, 0, lambda args: ani), (0x1D4, 0, lambda args: exe.cpu.reg_read(UC_X86_REG_ECX)),
            (0x25C, 3, callback), (0x260, 3, callback), (0x32C, 2, defense),
        ):
            entry = table + 0x400 + slot
            exe.write(table + slot, entry)
            intercept(exe, entry, count, call)
        intercept(exe, 0x402180, 0, lambda args: exe.read(exe.cpu.reg_read(UC_X86_REG_ECX)))
        exe.cpu.reg_write(UC_X86_REG_ESI, actor)
        exe.cpu.reg_write(UC_X86_REG_ESP, exe.stack)
        exe.cpu.emu_start(0x763561, 0x763579, count=120)
        self.assertEqual(exe.read(actor + 0x49C), 0)
        self.assertEqual(exe.read(child + 0x49C), 1)
        for enabled, boxes, kind, percent, reaction, guard, valid in (
                (1, 1, 0, 100, 0, 0, True), (1, 1, 1, 100, 0, 0, True),
                (0, 1, 1, 100, 0, 0, False), (1, 0, 1, 100, 0, 0, False),
                (1, 1, 2, 100, 0, 0, False), (1, 1, 1, 0, 0, 0, False),
                (1, 1, 1, 100, 3, 0, False), (1, 1, 1, 100, 0, 1, False)):
            exe.write(target + 0x49C, 0x10000 | (enabled << 8), kind)
            exe.write(target + 0x211C, guard)
            exe.write(ani + 0xB4, point, point + 48 * boxes)
            for call in (0x763608, 0x7638FD):
                seen, sent = [], []
                exe.cpu.reg_write(UC_X86_REG_ESI, actor)
                exe.cpu.reg_write(UC_X86_REG_EBP, exe.stack)
                exe.cpu.reg_write(UC_X86_REG_ESP, exe.stack - 0x500)
                # 两次都从原 PUSH 起执行，将没有发送的返回点作为停止地址。
                exe.cpu.emu_start(call, call + 0x1F, count=240)
                self.assertEqual(sent, [(0x13, 2)] if valid else [])
                self.assertEqual(seen, [(actor, target, 0), (target, actor, 0)] if valid else [])
        exe.cpu.reg_write(UC_X86_REG_ESI, actor)
        exe.cpu.reg_write(UC_X86_REG_ESP, exe.stack)
        exe.cpu.emu_start(0x76BE54, 0x76BE77, count=120)
        for at in (actor, child):
            self.assertEqual(exe.read(at + 0x49C), 0x0101)

    def test_dispatch(self):
        """逐项核对 DF389C、D851FC 虚表、CHR 普攻续段及强制技能的持武器标志。"""
        exe = OriginalGameWindows()
        for slot, expected in ((0x194, 0x761C20), (0x268, 0x75E7C0), (0x27C, 0x75B280),
                               (0x2B0, 0x75FB60), (0x35C, 0x75E770), (0x798, 0x756900)):
            self.assertEqual(exe.read(0xDF389C + slot), expected)
        for slot, expected in ((0x338, 0x6AE020), (0x374, 0x6AE0B0)):
            self.assertEqual(exe.read(0xD851FC + slot), expected)
        for index, factory in ((24027, 0x615EB5), (24028, 0x615EF1)):
            self.assertEqual(exe.read(0x61ADFC + (index - 0x5DC2) * 4), factory)
        self.assertEqual([exe.read(0xDE3CF4 + 4 * i) for i in range(2)], [7, 6])
        for address, active, passive, weapon in (
                (0x756971, 11, 12, True), (0x756B41, 49, 71, True),
                (0x756B79, 41, 72, True), (0x756C21, 38, 94, False),
                (0x756C4F, 85, 95, True), (0x756C88, 99, 102, False)):
            branch = exe.cpu.mem_read(address, 0x23)
            self.assertEqual(branch[:2], bytes((0x6A, passive)))
            self.assertEqual(bytes.fromhex("8a 86 3c 33 00 00") in branch, weapon)
            self.assertEqual(branch[-2:] if weapon else branch[23:25], bytes((0x6A, active)))

    def test_throw_launch_gate(self):
        """按状态 38 执行 761C61 的真实分派，区分未到第 3 帧、已投出、观察席与首次允许读表。"""
        exe = OriginalGameWindows()
        actor, motion = exe.manager, exe.manager + 0x5000
        exe.write(actor + 0xD8, motion)
        branches = []

        def stop(cpu, address, size, user):
            """只截取各分支到达的入口，不替换帧号、控制权及已发射条件。"""
            branches.append(address)
            cpu.emu_stop()

        for address in [0x763F92, 0x76416E, 0x76418A]:
            exe.cpu.hook_add(UC_HOOK_CODE, stop, begin=address, end=address)
        intercept(exe, 0x4A8E70, 0, lambda args: local)
        for phase, frame, sent, local, expected in [(2, 3, 0, 1, 0x76418A), (3, 2, 0, 1, 0x76418A),
                                                   (3, 3, 1, 1, 0x76418A), (3, 3, 0, 0, 0x76416E),
                                                   (3, 3, 0, 1, 0x763F92), (3, 5, 0, 1, 0x763F92)]:
            exe.write(actor + 0x3584, phase)
            exe.write(actor + 0x3590, sent)
            exe.write(motion + 0xF8, frame)
            exe.cpu.reg_write(UC_X86_REG_ESI, actor)
            exe.cpu.reg_write(UC_X86_REG_EAX, 38)
            exe.cpu.reg_write(UC_X86_REG_ESP, exe.stack)
            branches.clear()
            exe.cpu.emu_start(0x761C61, exe.stop, count=70)
            self.assertEqual(branches, [expected])
        self.assertEqual(exe.cpu.mem_read(0x76415C, 5), b"\x68" + struct.pack("<I", 24014))
        self.assertEqual(exe.cpu.mem_read(0x764163, 6), bytes.fromhex("ff97cc020000"))

    def test_throw_weapon_slot(self):
        """4DC3D0 安装默认件。即使 +44C 过滤该件，7640C7 仍读取 +1DD4 将其发给物件。"""
        exe = OriginalGameWindows()
        actor, gear, buf = exe.manager, exe.manager + 0x5000, exe.manager + 0x6000
        exe.write(actor, 0xDF389C)
        exe.write(actor + 0x2410, 4)
        exe.write(gear, 0xD29DFC)
        exe.write(gear + 0x124, 9)
        slot = actor + 0x1DD4
        default = exe.call(0x4DABF0, 0, 4, 9)
        self.assertEqual(default, 35000)
        exe.write(actor + 0x2BA8 + 9 * 4, gear)
        self.assertEqual(exe.read(0xDF389C + 0x43C), 0x75E420)
        self.assertEqual(exe.read(0xDF389C + 0x638), 0x4DEBA0)
        self.assertEqual(exe.read(0xDF389C + 0x44C), 0x4DEB40)
        installed = []
        # 角色装备更新有额外 UI 副作用。只截获 +43C 参数，按真正的槽位写入指令安装。
        intercept(exe, 0x75E420, 2, lambda args: installed.append((exe.read(args), exe.read(args + 4))) or 0)
        intercept(exe, 0x402180, 0, lambda args: exe.read(exe.cpu.reg_read(UC_X86_REG_ECX)))
        exe.call(0x4DC3D0, actor, 9)
        self.assertEqual(installed, [(gear, 0xFFFFFFFF)])
        exe.write(exe.stack - 4, gear + 0x124)
        exe.cpu.reg_write(UC_X86_REG_EBP, exe.stack)
        exe.cpu.reg_write(UC_X86_REG_ESI, gear)
        exe.cpu.reg_write(UC_X86_REG_EDI, actor)
        exe.cpu.emu_start(0x4C84AA, 0x4C84B6, count=5)
        self.assertEqual(exe.read(slot), gear)
        self.assertEqual(exe.call(0x4DEB40, actor, 9), 0)
        for item, upgrade, amplify in ((default, 0, 0), (35001, 0, 0), (35300, 1, 1), (35600, 7, 2),
                                       (35900, 11, 3), (36200, 13, 4), (None, 0, 0)):
            exe.write(slot, gear if item else 0)
            exe.write(gear + 0x10, item or 0)
            exe.write(gear + 0x6F0, upgrade)
            exe.write(gear + 0x710, amplify)
            exe.write(0xFC5CAC, 100, buf, 6)
            exe.cpu.reg_write(UC_X86_REG_ESI, actor)
            exe.cpu.reg_write(UC_X86_REG_ESP, exe.stack)
            exe.cpu.emu_start(0x7640C7, 0x76412A, count=125)
            length = exe.read(0xFC5CB4)
            self.assertEqual(length, 12 if item else 6)
            if item:
                self.assertEqual(exe.cpu.mem_read(buf + 6, 6), struct.pack("<IBB", item, upgrade, amplify))

    def test_throw_weapon(self):
        """核对 LAY 数组、帧号与层序，实际执行五种武器八个锚点帧及同一 x87 旋转入口。"""
        import math
        exe = OriginalGameWindows()
        for address, expected in (
            (0x8DD688, "8d 8d 88 fe ff ff e8 5d 65 b2 ff"),
            (0x8DE558, "8d 95 28 fe ff ff 52"),
            (0x6B2C3E, "8b 46 64 8b 4d d8 81 c1 68 06 00 00 8d 78 04"),
            (0x6B2CA3, "6a 08"), (0x6B2D3A, "6a 04 e8 ef 52 42 00"),
            (0x6B2EAF, "81 e9 10 27 00 00"),
        ):
            data = bytes.fromhex(expected)
            self.assertEqual(exe.cpu.mem_read(address, len(data)), data)
        key = "tw default size rate".encode("utf-16-le")
        self.assertEqual(exe.cpu.mem_read(0xDC99E4, len(key)), key)
        exe.cpu.reg_write(UC_X86_REG_EBP, exe.stack)
        # 6B2D25 的 SD 结果只改变几何，使用两种非脚本值检测动态倍率。
        for rate in (0.75, 2.5):
            exe.cpu.mem_write(0x10DD488, struct.pack("<f", rate))
            for kind, center in enumerate(((-227, -257), (-234, -254), (-229, -261), (-235, -258), (-233, -248))):
                exe.write(exe.stack - 0x10, kind)
                exe.cpu.emu_start(0x6B2CC4, 0x6B2CCB, count=1)
                exe.write(exe.stack + 8, 0)
                for index in range(8):
                    frame = exe.manager + index * 0x80
                    exe.cpu.reg_write(UC_X86_REG_ESP, exe.stack - 0x100)
                    exe.cpu.reg_write(UC_X86_REG_ESI, frame)
                    exe.cpu.emu_start(0x6B2D49, 0x6B2DA4, count=100)
                    self.assertEqual(struct.unpack("<2i", exe.cpu.mem_read(frame + 8, 8)), center)
                    self.assertEqual(exe.cpu.mem_read(frame + 0x18, 4),
                                     struct.pack("<f", math.radians(18 + 45 * index)))
                    def axis(offset):
                        """读取当前帧的浮点横向、纵向比例。"""
                        address = frame + offset
                        bits = ((exe.read(address) - address) & 0xFFFFFFFF) ^ exe.read(0x1164314)
                        return struct.unpack("<f", struct.pack("<I", bits))[0]
                    self.assertAlmostEqual(axis(0x10), rate, places=6)
                    self.assertAlmostEqual(axis(0x14), rate * 0.4, places=6)
                    exe.cpu.reg_write(UC_X86_REG_ECX, index)
                    exe.cpu.emu_start(0x6B2E53, 0x6B2E63, count=10)

    def test_aura(self):
        """执行 757070 完整函数，分别驱动 ANI、对象覆盖、控制端和附加结束。"""
        exe = OriginalGameWindows()
        actor, vtable = exe.manager, exe.manager + 0x5000
        exe.write(actor, vtable)
        exe.write(vtable + 0x670, vtable + 0x800)
        exe.write(vtable + 0x6A0, vtable + 0x820)
        notices = []
        intercept(exe, vtable + 0x800, 1, lambda args: int(exe.read(args) == 89))
        intercept(exe, vtable + 0x820, 1, lambda args: vtable + 0x900)
        intercept(exe, 0xBC3B90, 0, lambda args: now)
        intercept(exe, 0x4A6C80, 0, lambda args: 1)
        intercept(exe, 0x562570, 2, lambda args: [20, 2][exe.read(args)])
        intercept(exe, 0x4A8E70, 0, lambda args: controlling)
        intercept(exe, 0x5C37C0, 4, lambda args: notices.append(
            [exe.read(args + 4 * i) for i in range(4)]) or 1)
        for now, damage, controlling, expected in ((1000, None, 1, 20), (2000, 2, 1, 18),
                                                    (2500, 0, 1, 17), (7000, 1, 0, 100),
                                                    (7001, 1, 1, 100), (7002, 1, 1, 0)):
            if now == 7002:
                exe.write(actor + 0x3A10, 1)
            exe.cpu.mem_write(actor + 0x49E, bytes((int(damage is not None),)))
            exe.write(actor + 0x4A0, damage or 0)
            exe.call(0x757070, actor)
            self.assertAlmostEqual(struct.unpack("<f", exe.cpu.mem_read(actor + 0x3A0C, 4))[0],
                                   expected, places=4)
            self.assertEqual(exe.read(actor + 0x3A08), now)
        self.assertEqual(notices, [[89, 0, 0, 1]])

    def test_weapon_callbacks(self):
        """实际运行两处原版分支和 WORD/DWORD 写入器，对比 4FA3A0 参数顺序与千分率边界。"""
        exe = OriginalGameWindows()
        actor, target, table = exe.manager, exe.manager + 0x5000, exe.manager + 0x6000
        exe.write(actor, table)
        exe.write(target, table)
        exe.write(target + 0xB8, 0x112, 19)
        exe.write(table + 0x48, 0x408890)
        exe.write(actor + 0x250, 1)
        exe.write(actor + 0x3AC, 1)
        exe.write(0xFC5CAC, 100, table + 0x2000, 0)
        created = []

        def capture(args):
            """原 4FA3A0 入栈后保留装配完成的两类定点创建附加区。"""
            header = [exe.read(args + i * 4) for i in range(10)]
            created.append((header, bytes(exe.cpu.mem_read(header[9], header[8]))))
            return 1

        for slot, count, fn in ((0x644, 0, lambda args: weapon), (0x670, 1, lambda args: 1),
                                (0x6A0, 1, lambda args: table + 0x1000),
                                (0x1DC, 1, lambda args: 13), (0x338, 1, lambda args: 0)):
            exe.write(table + slot, table + slot + 0x800)
            intercept(exe, table + slot + 0x800, count, fn)
        intercept(exe, 0x4F9640, 3, lambda args: 0)
        intercept(exe, 0x402180, 0, lambda args: exe.read(exe.cpu.reg_read(UC_X86_REG_ECX)))
        intercept(exe, 0x4A8E70, 0, lambda args: 1)
        intercept(exe, 0x92B830, 0, lambda args: roll)
        intercept(exe, 0x562690, 8, lambda args: values[exe.read(args)])
        intercept(exe, 0x4D9B00, 4, lambda args: values[exe.read(args)])
        intercept(exe, 0x4FA3A0, 0, capture)
        for address, value in ((0x4FF050, 410), (0x4FF080, 300), (0x4FF0B0, 45)):
            intercept(exe, address, 0, lambda args, n=value: n)
        for weapon, values, expected in ((3, [40, 40, 333, 32, 2000, 179], struct.pack("<IHII", 0x1120013, 32, 2000, 179)),
                                         (4, [50, 15, 217, 43], struct.pack("<Ih", 0x1120013, -57))):
            for roll in (values[2], values[2] - 1):
                created.clear()
                if weapon == 3:
                    exe.call(0x75B280, actor, actor, target, 0)
                else:
                    exe.cpu.reg_write(UC_X86_REG_EBP, exe.stack)
                    exe.cpu.reg_write(UC_X86_REG_ESP, exe.stack - 0x100)
                    exe.cpu.reg_write(UC_X86_REG_ESI, actor)
                    exe.cpu.reg_write(UC_X86_REG_EDI, target)
                    exe.write(exe.stack + 8, target, 0, 0)
                    exe.cpu.emu_start(0x75F505, 0x75F667, count=10000)
                if roll == values[2]:
                    self.assertFalse(created)
                else:
                    head, body = created[0]
                    self.assertEqual(head[:7], [actor, 24024 + weapon, values[0], 410, 300, 45, 1])
                    self.assertEqual(body, expected)

    def test_force_timing(self):
        """执行 7753DC 的 S1…3 与攻速折算，随后原地进入 761F5C 的方向、帧和霸体时限分派。"""
        exe = OriginalGameWindows()
        actor, table, animation = exe.manager, exe.manager + 0x5000, exe.manager + 0x8000
        exe.write(actor, table)
        exe.write(actor + 0xD8, animation)
        exe.write(actor + 0x3350, 2)
        moves, changes, columns = [], [], []

        def execute(entry, end):
            """还原本段入口的角色寄存器、EDI 及本地栈空间。"""
            for register, value in ((UC_X86_REG_EBP, exe.stack), (UC_X86_REG_ESP, exe.stack - 0x100),
                                    (UC_X86_REG_ESI, actor), (UC_X86_REG_EDI, 2)):
                exe.cpu.reg_write(register, value)
            exe.cpu.emu_start(entry, end, count=1000)

        for offset, count, function in (
                (0x6A0, 1, lambda args: table + 0x1000), (0x368, 1, lambda args: table + 0x1200),
                (0x668, 1, lambda args: direction), (0xCC, 0, lambda args: 1),
                (0x4B0, 6, lambda args: moves.append(struct.unpack('<6i', exe.cpu.mem_read(args, 24))) or 0),
                (0x6B8, 1, lambda args: 0), (0x118, 4, lambda args: 0),
                (0x2FC, 2, lambda args: changes.append((exe.read(args), exe.read(args + 4))) or 0)):
            exe.write(table + offset, table + offset + 0x800)
            intercept(exe, table + offset + 0x800, count, function)
        intercept(exe, 0x402180, 0, lambda args: stage)
        intercept(exe, 0x562570, 2, lambda args: columns.append((exe.read(args), exe.read(args + 4))) or value)
        intercept(exe, 0x4C4570, 0, lambda args: speed)
        intercept(exe, 0x4A8E70, 0, lambda args: controls)
        intercept(exe, 0xBC3B90, 0, lambda args: elapsed)

        for stage, frame in enumerate((3, 2, 2)):
            for value, speed in ((215, 1300), (120, 900), (0, 1000)):
                execute(0x7753DC, 0x775433)
                self.assertEqual(columns[-1], (stage + 1, actor))
                until = value * 1000 // speed
                self.assertEqual(exe.read(actor + 0x3358), until or 0xFFFFFFFF)
                for controls, direction, velocity, accel in (
                        (1, 1, 270, -900), (1, 4, 100, -300), (1, 0, 0, 0), (0, 1, 0, 0)):
                    changes.clear()
                    moves.clear()
                    exe.write(actor + 0x3354, 0, until or 0xFFFFFFFF)
                    for animation_frame, elapsed in ((frame - 1, 0), (frame, until), (frame + 1, until + 1)):
                        exe.write(animation + 0xF8, animation_frame)
                        execute(0x761F5C, 0x766F3F)
                        if animation_frame < frame:
                            self.assertFalse(moves)
                    self.assertEqual(moves, [(0, velocity, velocity, 0, accel, 1)] if controls else [])
                    self.assertEqual(changes, [(1, 1), (1, 1), (0, 0)] if until else [])
                    self.assertEqual(exe.read(actor + 0x3358), 0xFFFFFFFF)

    def test_force_target(self):
        """隔离执行本体 +264 判定和 +26C 的对应恢复段，涵盖枚举 7、8、9 及状态限制。"""
        from reference_mastery_exe import OriginalMastery
        exe = OriginalMastery()
        actor = exe.actor
        target, values = exe.allocate(0x300), exe.allocate(0x40)
        exe.protect(actor + 0x3A38, struct.unpack("<I", struct.pack("<f", 1.05))[0])
        for state, skill in ((7, -1), (7, 23), (8, -1), (8, 0), (8, 23), (12, -1), (12, 23), (9, -1)):
            exe.protect(actor + 0x1E20, state)
            exe.protect(actor + 0x335C, skill)
            for tags in ([], [7], [8], [9], [6, 7, 9], [0, 3, 10]):
                exe.write_i(target + 0x1F8, values)
                exe.write_i(target + 0x1FC, values + 4 * len(tags))
                for i, tag in enumerate(tags):
                    exe.write_i(values + 4 * i, tag)
                exe.protect(actor + 0x3F0, 0x42C80000)
                exe.call(0x75B440, [target, 0, 0], actor)
                amplified = exe.call(0x438B60, [], actor + 0x3F0, floating=True)
                expected = (state in (7, 12) or state == 8 and skill == -1) and set(tags).intersection((7, 8, 9))
                self.assertAlmostEqual(amplified, 105 if expected else 100, places=4)
                exe.cpu.reg_write(UC_X86_REG_ESI, target)
                exe.cpu.reg_write(UC_X86_REG_EDI, actor)
                exe.cpu.emu_start(0x75FABC, 0x75FB2E, count=1000)
                restored = exe.call(0x438B60, [], actor + 0x3F0, floating=True)
                self.assertAlmostEqual(restored, 100, places=4)


if __name__ == "__main__":
    unittest.main()
