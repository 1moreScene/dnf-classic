"""复核同版 CNSoldier 的起身、破甲及可靠通知。独立执行 EXE 入口并运行正式 Rust 房间测试。"""
import struct
import subprocess
import unittest
from pathlib import Path

from reference_game_windows_exe import OriginalGameWindows
from monster_reaction_evidence import Constructors
from test_monster_slot_evidence import dispatch
from reference_movement_control_exe import OriginalMovementControl
from reference_physics_exe import OriginalPhysics
from test_character_movement_control import source
from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_ESP

ROOT = Path(__file__).resolve().parents[1]


class Expeller(unittest.TestCase):
    """核查工厂参数和原虚表，避免通过资源文件名推断使用范围。"""

    @staticmethod
    def record_stubs(m, calls):
        """记录被隔离的外部调用，原分派和字段读写继续由 EXE 执行。"""
        def stub(pc, count=0, value=0):
            """将参数压入测试记录，保留原调用约定。"""
            def log(cpu, address, size, user):
                """读取 thiscall 被调例程入口的实参。"""
                stack = cpu.reg_read(UC_X86_REG_ESP)
                calls.append((address, *[m.read(stack + 4 * (j+1)) for j in range(count)]))
            m.cpu.mem_write(pc, b'\xb8' + struct.pack('<I', value) + bytes([0xc2, 4*count, 0]))
            m.cpu.hook_add(UC_HOOK_CODE, log, begin=pc, end=pc)

        return stub

    def test_factory(self):
        """隔离执行工厂，记录最终的 +194、+274、+5EC、+6F8 和附加构造参数。"""
        image = Constructors()
        for index, ctor, update, hit in (
            (700, 0x8149B0, 0x80AB60, 0x80ABC0), (701, 0x813C50, 0x80E370, 0x809D10),
            (702, 0x813D60, 0x80F7C0, 0x80B1A0), (704, 0x813F60, 0x810580, 0x809D10),
            (705, 0x814B10, 0x810300, 0x80F9D0), (50063, 0x814A70, 0x812850, 0x80B380),
            (60108, 0x8149B0, 0x80AB60, 0x80ABC0),
        ):
            with self.subTest(index=index):
                row = dispatch(image, index)
                self.assertEqual(int(row[1], 16), ctor)
                table = int(row[2], 16)
                self.assertEqual(image.read(table + 0x22c), 0x7a6a30)
                self.assertEqual([image.read(table + slot) for slot in
                                  (0x704, 0x4b0, 0x4bc, 0x4c0, 0x4c4, 0x5ac)],
                                 [0x80f1d0, 0x4c9040, 0x4c8f20, 0x4c8c80, 0x5004f0, 0x4c8eb0])
                self.assertEqual([image.read(table + i) for i in
                                  (0x194, 0x274, 0x32c, 0x5ec, 0x6f0, 0x6f4, 0x6f8, 0x718)],
                                 [update, hit, 0x80a090, 0x80f980 if index == 702 else 0x809e90,
                                  0x80a000, 0x80efe0, 0x80cec0, 0x812210])
                if index in (704, 705, 50063):
                    self.assertEqual(image.read(image.cpu.reg_read(UC_X86_REG_ESP) + 8), 1)
        for address, value in [(0x81177f, '1'), (0x813dad, 'bl'), (0x810534, 'bl'),
                               (0x8103f6, '0'), (0x810288, '0')]:
            _, op, operands = image.code(address)[0]
            self.assertEqual(op, 'mov')
            self.assertRegex(operands, rf'^byte ptr \[e[sd]i \+ 0x3008\], {value}$')
        for code, path in [(0xe6c358, 'Expeller'), (0xe6c3a0, 'AxeExpeller'), (0xe6c3e8, 'HeavenExpeller')]:
            text = f'Particle/{path}BrokenParts.ptl\0'.encode('utf-16le')
            self.assertEqual(image.cpu.mem_read(code, len(text)), text)

    def test_axe_armor(self):
        """80E370 保留槽门、原构造、缓存及撤销，只隔离读槽、分配、附加登记和父类更新。"""
        m = OriginalGameWindows()
        obj, vt, armor = m.manager, 0xe7017c, 0x2030000
        m.write(obj, vt)
        calls = []
        stub = self.record_stubs(m, calls)
        stub(0x401e80, 0, armor)
        stub(0x4725a0)
        stub(0x809eb0)
        stub(0x578f40, 7)
        stub(0x80f1d0)
        m.cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        # 状态读取与槽读取分开，离开状态 8 时保留上次的原槽 2。
        m.cpu.mem_write(m.read(vt+0x23c), bytes.fromhex('8b8100100000 c3'))
        m.write(armor+0x3c, 1)
        for state, slot, active, attach, slide in [
                (8, 0, 0, 0, 1), (8, 1, 0, 0, 1), (8, 2, 0, 1, 0),
                (8, 2, 1, 0, 0), (0, 2, 1, 0, 0), (8, 2, 0, 1, 0), (8, 1, 1, 0, 1)]:
            calls.clear()
            m.write(obj + 0x1000, state)
            m.write(obj + 0x20dc, slot)
            m.write(armor + 0x50, active)
            m.call(m.read(vt+0x194), obj)
            self.assertEqual(calls.count((0x80f1d0,)), slide)
            self.assertEqual([c[1:] for c in calls if c[0] == 0x578f40],
                             [(obj, obj, 0, 0, 0, 0xffffffff, 0)] * attach)
            if slot == 2 or active:
                self.assertEqual((m.read(obj+0x3104), m.read(armor), m.read(armor+0x3c)),
                                 (armor, 0xd1ff8c, 0))
            self.assertEqual(m.read(armor+0x50), int(bool(active) and state == 8 and slot == 2))
        self.assertEqual([m.read(0xd1ff8c+s) for s in (4, 0x1c, 0x20)], [0x5bb7b0, 0x5bbba0, 0x5bba50])

    def test_original_pursuit_and_defense(self):
        """80B700 的模式跳表和原 80D3F0 的目标、方向、距离、概率边界。"""
        m = OriginalGameWindows()
        obj, vt, target, other = m.manager, 0xe7331c, 0x2030000, 0x2040000
        m.write(obj, vt)
        m.write(target, other)
        m.write(obj+0x304d, 1)
        m.write(obj+0x3090, 3)
        calls = []
        stub = self.record_stubs(m, calls)
        for addr, n in [(0x50b180, 0), (m.read(vt+0x118), 4), (m.read(vt+0x11c), 1),
                        (0x5009d0, 1), (0xbc3c70, 0), (0xbc3bf0, 2)]:
            stub(addr, n)
        for mode, has_target, expected in [(4, 0, 13), (4, 1, 5), (5, 0, 13), (5, 1, None),
                                           (13, 1, 5), (14, 1, 5), (15, 1, 5), (13, 0, None)]:
            calls.clear()
            m.write(obj + 0x2430, target if has_target else 0)
            m.write(obj + 0x22dc, mode)
            m.call(0x80b700, obj)
            self.assertEqual([c[1] for c in calls if c[0] == 0x5009d0], [] if expected is None else [expected])
        stub(0x402180, 0, 100)
        stub(0xbc3b90, 0, 100)
        stub(0x4a8e70, 0, 1)
        stub(m.read(vt+0x23c))
        stub(m.read(vt+0xcc))
        m.write(other+0x2c, 0x2050000)
        m.write(other+0xcc, 0x2051000)
        m.write(other+0x23c, 0x2052000)
        stub(0x2050000, 1, 1)
        m.write(obj+0x2430, target)
        for i, (addr, n) in enumerate([(0x2051000, 0), (0x2052000, 0),
                                       (m.read(vt+8), 2), (0x92b830, 0)]):
            m.cpu.mem_write(addr, b'\xa1' + struct.pack('<I', 0x2060000 + i*4) + bytes([0xc2, 4*n, 0]))
        for state, facing, distance, roll, expected in [
                (7, 1, 149, 2, True), (8, 1, 149, 2, True), (12, 1, 149, 2, True),
                (8, 0, 149, 2, False), (8, 1, 150, 2, False), (8, 1, 149, 3, False),
                (0, 1, 149, 2, False)]:
            calls.clear()
            m.write(0x2060000, facing, state, distance, roll)
            m.call(m.read(vt+0x710), obj)
            self.assertEqual((0x5009d0, 22) in calls, expected)

    def test_soldier_motion_audio_and_guard_end(self):
        """809EB0 以状态与实际两轴控制声组 16，80C370 在状态 17 只读取动画结束位。"""
        m = OriginalGameWindows()
        obj, vt, ani = m.manager, 0xe7331c, 0x2030000
        m.write(obj, vt)
        m.write(obj + 0x304d, 1)
        calls = []
        stub = self.record_stubs(m, calls)
        for offset in (0x23c, 0xe8, 0xec):
            m.cpu.mem_write(m.read(vt + offset), b'\x8b\x81' + struct.pack('<I', 0x1000 + offset) + b'\xc3')
        play, stop = m.read(vt + 0x118), m.read(vt + 0x11c)
        stub(play, 4)
        stub(stop, 1)
        stub(0x50d200)
        for state, x, y, expected in [(0, 4, 4, []), (0, 4, 3, [(play, 0xe6c1ac, 16, 0, 0)]),
                                      (0, 1, 4, []), (17, 1, 4, [(stop, 16)]), (8, 1, 4, [])]:
            calls.clear()
            m.write(obj + 0x123c, state)
            m.write(obj + 0x10e8, x, y)
            m.call(0x809eb0, obj)
            self.assertEqual(calls, [*expected, (0x50d200,)])
        stub(m.read(vt + 0x100), 0, ani)
        stub(0x4fc5b0, 5)
        m.write(obj + 0x123c, 17)
        for flag in [0, 0x10, 0x20]:
            calls.clear()
            m.write(ani + 0x168, flag)
            m.call(m.read(vt + 0x60c), obj)
            self.assertEqual((0x4fc5b0, 0, 0, 0, 0, 0) in calls, flag == 0x20)

    def test_original_guard_contact(self):
        """80A090 的返回值和剩余伤害分开读。812900 运行至滑动轴写入前，保留原 408680。"""
        m = OriginalGameWindows()
        obj, vt, source, other = m.manager, 0xe7331c, 0x2030000, 0x2040000
        attack, percent = 0x2050000, 0x2060000
        m.write(obj, vt)
        m.write(obj + 0x304d, 1)
        m.write(source, other)
        m.write(other + 0x1a8, 0x2070000)
        m.write(other + 0x98, 0x2070100)
        calls = []
        stub = self.record_stubs(m, calls)
        stub(0x5067a0, 2, 0)
        stub(m.read(vt + 0x23c), 0, 17)
        stub(0x2070000, 0, attack)
        for kind, hit, expected in [(0, 0, 34), (0, 1, 25), (0, 2, 100), (1, 0, 50)]:
            m.write(attack + 0x18, kind)
            m.write(attack + 0x178, hit)
            m.write(percent, 100)
            self.assertEqual(m.call(m.read(vt + 0x32c), obj, percent, source), 2)
            self.assertEqual(m.read(percent), expected)
        self.assertEqual(m.read(vt + 0x708), 0x812900)
        stub(0x4a6c80, 0, 0)
        stub(0x5009d0, 1)
        stub(m.read(vt + 0x98), 0, 400)
        m.cpu.mem_write(m.read(vt + 0xcc), bytes.fromhex('8b8100100000 c3'))
        m.cpu.mem_write(0x2070100, bytes.fromhex('8b4104 c3'))
        m.cpu.mem_write(0x81297f, bytes.fromhex('e9') + struct.pack('<i', 0x812b04 - 0x812984))
        for right, x, kind, release in [(1, 399, 0, True), (1, 400, 0, False),
                                         (0, 401, 0, True), (0, 399, 0, False), (1, 401, 1, True)]:
            m.write(obj + 0x1000, right)
            m.write(source + 4, x)
            m.write(attack + 0x18, kind)
            calls.clear()
            m.call(m.read(vt + 0x708), obj, source, 0, 0)
            self.assertEqual((0x5009d0, 13) in calls, release)

    def test_original_slide(self):
        """原 80F1D0 连续两次读取第 1 帧，保留怪物方向、倍率、物理写入和截止时间计算。"""
        p = OriginalMovementControl()
        physics = OriginalPhysics()
        for slot in (0x4bc, 0x4c4):
            p.write_i(p.actor_table + slot, p.read_i(0xe7331c + slot))
        # 当前帧、面向、位置及通行查询是外部输入。+3044 保持零以隔离扬尘。
        for slot, value, pop in [(0x100, p.actor + 0x4100, 0), (0x98, 0, 0),
                                 (0x9c, 0, 0), (0xb8, 0, 12), (0xcc, 0, 0)]:
            pc = p.code + 0x9000 + slot * 4
            p.write_i(p.actor_table + slot, pc)
            p.cpu.mem_write(pc, bytes.fromhex('8b8100420000 c3') if slot == 0xcc else
                            b'\xb8' + struct.pack('<I', value) + bytes([0xc2, pop, 0]))
        for slot, rate, immediate, velocity, accel, remaining in [
            (0, 300, 0x811927, 210.00001525878906, -600, 350),
            (1, 300, 0x811973, 300., -900, 333),
            (0, 370, 0x811927, 259., -740, 350),
            (1, 370, 0x811973, 370., -1110, 333),
            (1, 400, 0x813e93, 800., -1200, 666),
        ]:
            for sign, broken in [(1, False), (-1, False), (1, True)]:
                case = source()
                case['rates']['2'] = case['movement']['movement_rate'] = rate
                p.configure_movement(case)
                p.protect(p.actor + 0x20dc, slot)
                p.write_i(p.actor + 0x3014, p.actor + 0x4000)
                p.write_i(p.actor + 0x4000 + 4 * slot, p.read_i(immediate))
                p.write_i(p.actor + 0x300c, int(broken))
                p.write_i(p.actor + 0x28f0, -1)
                p.write_i(p.actor + 0x41f8, 1)
                p.write_i(p.actor + 0x4200, int(sign > 0))
                for _ in range(2):
                    p.calls.clear()
                    p.call(0x80f1d0, [], receiver=p.actor)
                    axis = p.snapshot_control(case['physics'])['state']['axes'][0]
                    self.assertEqual([c[1] for c in p.calls if c[0] == 'rate'],
                                     [] if broken else [2, 2])
                    self.assertEqual((axis['velocity'], axis['acceleration'], axis['acceleration_remaining_ms']),
                                     (0., 0, -1) if broken else (sign * velocity, sign * accel, remaining))
                    p.write_i(p.current_vector + 0x50, 0)
                if slot == 0 and rate == 300 and not broken:
                    # 普通驱逐者 200/200 ms 两帧，30% 动画速度，10 ms 采样在 670…1330 共写 67 次。
                    state = dict(axis)
                    for tick in range(101):
                        if tick < 67:
                            state.update(axis, position=state['position'])
                        state = physics.advance(dict(axis=state, elapsed_ms=10))['axis']
                    self.assertAlmostEqual(state['position'], sign * 173.37, delta=0.001)

    def test_original_wake(self):
        """在原 80CEC0 内替换目标查询、时钟、动画和装备接口，保留判断、状态字段与接口参数。"""
        m = OriginalGameWindows()
        obj, vt, ani = m.manager, 0x2020000, 0x2030000
        m.write(obj, vt)
        m.write(obj + 0x304c, 1)
        m.write(obj + 0x30c8, 0x3f800000)
        m.write(obj + 0x3020, 0x2040000, 0x2041000)
        m.write(0x1298bc8, 0x2050000)
        m.write(0x2050044, 0x2060000, 0x2061000)
        calls = []

        stub = self.record_stubs(m, calls)

        for slot, count, result in [(0xc4, 1, 0), (0x100, 0, ani), (0x43c, 2, 0),
                                    (0x22c, 1, 0), (0x118, 4, 0), (0x52c, 1, 0)]:
            addr = m.stop + 0x100 + slot * 4
            stub(addr, count, result)
            m.write(vt+slot, addr)
        stub(0xada280, 1)
        stub(0xadaf80, 1)
        stub(0x4fc970, 3, 1)
        stub(0xc5ba03)
        stub(0xbc3c70)
        stub(0xbc3bf0, 2)
        stub(0x402180, 0, 2000)
        # 读当前毫秒替换 BC3B90，不触碰原 80CFD9 的比较。
        m.cpu.mem_write(0xbc3b90, b'\xa1' + struct.pack('<I', ani + 0x200) + b'\xc3')
        for now, done, phase in [(0, 0, 1), (1999, 0, 1), (2000, 0, 2), (2400, 0, 2), (4400, 0x20, 0xffffffff)]:
            m.write(ani+0x200, now)
            m.write(ani+0x168, done)
            m.call(0x80cec0, obj)
            self.assertEqual(m.read(obj+0x3080), phase)
            self.assertEqual(m.cpu.mem_read(obj+0x304d, 1)[0], int(done != 0))
        self.assertIn((0x4fc970, 200, 200, 0), calls)
        self.assertIn((0xbc3bf0, 2000, 0), calls)
        self.assertEqual([v for pc, *v in calls if pc == 0xadaf80], [[1], [0]])
        self.assertEqual([v for pc, *v in calls if pc == m.read(vt+0x43c)],
                         [[0x2040000, 0xffffffff], [0x2041000, 0xffffffff]])
        self.assertIn((m.read(vt+0x52c), 1), calls)
        self.assertIn((m.read(vt+0x22c), 24), calls)
        # 809DF0 强制唤醒正在过渡的实例，只改计时和阶段，不再调用暂停接口。
        m.write(obj+0x304c, 1)
        m.write(obj+0x3080, 2)
        calls.clear()
        m.call(0x809df0, obj)
        self.assertEqual(m.read(obj+0x3080), 1)
        self.assertEqual(m.read(obj+0x304c), 0)
        self.assertEqual(calls, [(0xbc3c70,), (0xbc3bf0, 2000, 0)])

    def test_original_armor(self):
        """只替换生命和上限查询，执行原 80A000 的三次 x87 比较，包含恰好达到各档。"""
        m = OriginalGameWindows()
        obj, vt = m.manager, 0x2020000
        m.write(obj, vt)
        m.write(vt+0x240, m.stop+0x10, m.stop+0x20)
        m.cpu.mem_write(m.stop+0x10, b'\x8b\x41\x04\xc3')
        m.cpu.mem_write(m.stop+0x20, b'\x8b\x41\x08\xc3')
        for hp, phase in [(76, -1), (75, 0), (51, 0), (50, 1), (21, 1), (20, 2), (1, 2)]:
            m.write(obj+4, hp, 100)
            self.assertEqual(m.call(0x80a000, obj), phase & 0xffffffff)

    def test_original_break_parts(self):
        """执行 80EFE0 的连续破甲、直接跨档、重复状态和粒子坐标计算。"""
        m = OriginalGameWindows()
        obj, vt, part = m.manager, 0x2020000, 0x2030000
        m.write(obj, vt)
        m.write(obj+0x3048, part)
        m.write(part, vt)
        calls = []
        stub = self.record_stubs(m, calls)
        for slot, count, result in [(0x444, 1, 0), (0x6fc, 0, 0), (0xc, 1, 0),
                                    (0x98, 0, 17), (0x9c, 0, 26), (0xa0, 0, 9),
                                    (0x28, 3, 0), (0x5c, 1, 0)]:
            addr = m.stop + 0x100 + slot * 4
            stub(addr, count, result)
            m.write(vt+slot, addr)
        stub(0x4a8e70)
        stub(0x520160, 5)
        for phase, slots in [(0, [0, 1]), (1, [17]), (2, [14]), (2, []), (1, []), (0, [])]:
            calls.clear()
            m.call(0x80efe0, obj, phase)
            self.assertEqual([x[1] for x in calls if x[0] == m.read(vt+0x444)], slots)
            self.assertEqual(calls.count((m.read(vt+0x28), 17, 26, 74)), int(bool(slots)))
        m.write(obj+0x300a, 0)
        calls.clear()
        m.call(0x80efe0, obj, 2)
        self.assertEqual([x[1] for x in calls if x[0] == m.read(vt+0x444)], [14, 17, 0, 1])
        self.assertEqual(sum(x[0] == 0x520160 for x in calls), 1)

    def test_battle(self):
        """并行测试六种地图怪，回归王的遗迹既有分派和 0Eh 三种正文。"""
        args = ['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
                '--config', 'profile.dev.package.dnf-pvf.opt-level=0', 'test', '--locked', '--offline',
                '-p', 'dnf-game', '-p', 'dnf-protocol', '--lib', '--',
                'expeller_', 'underfoot_knight', 'monster_message_words']
        subprocess.run(args, check=True, cwd=ROOT)


if __name__ == '__main__':
    unittest.main()
