"""男女神枪手 27、56 的原 x86 参数、CNGrenade 的运动与真实 Rust 房间回放。"""
from pathlib import Path
import struct
import subprocess
import unittest
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_passive_action import PassiveActionMachine
from reference_gunner_melee_exe import skill_data
from reference_pvf import Archive
from reference_skill_exe import OriginalSkills

ROOT = Path(__file__).resolve().parents[1]


class GunnerOrdnance(unittest.TestCase):
    """隔离真实进程、外部资源与网络，保留原分支和写入。"""

    @classmethod
    def setUpClass(cls):
        """两类参数均从同一份脚本归档读取。"""
        cls.archive = Archive.open(ROOT / 'dnf-client/Script.pvf')

    def test_weapon_multipliers(self):
        """执行 5631F0、563460、4E4380、4DCBD0，确认空槽、损坏与职业默认件三者的区别。"""
        for job, body, cool in [(2, 'gunner', 2500), (5, 'atgunner', 2800)]:
            self.check_weapon(job, body, cool)

    def check_weapon(self, job, body, robot_cool):
        """两套 CHR 分别读入原 58h 记录，确认枪械对两个技能的修正范围。"""
        m = OriginalSkills()
        m.configure_owner(dict(skill_mp_multiplier=1, weapon_multipliers=[1] * 4,
                               cool_time_multiplier=1, chain=dict(job=job, mode=0, slots=[], ai=None)))
        for offset in (0x644, 0x6D4):
            m.write_i(m.actor_table + offset, m.read_i(0xDF2844 + offset))
        self.assertEqual(m.call(0x4DABF0, [job, 9]), 31300)
        chr_data = self.archive.read(f'character/gunner/{body}.chr')
        values = chr_data.split(b'[weapon skill info]')[1].split(b'[/weapon skill info]')[0]
        rates = list(map(float, values.split()))
        rows = m.allocate(len(rates) // 4 * 0x58)
        m.write_i(m.actor + 0x2C1C, rows)
        m.write_i(m.actor + 0x2C20, rows + len(rates) // 4 * 0x58)
        for i, rate in enumerate(rates):
            m.cpu.mem_write(rows + i // 4 * 0x58 + 0x38 + i % 4 * 8, struct.pack('<f', rate))
        gear = m.allocate(0x800)
        m.write_i(gear, 0xD29DFC)
        m.protect(gear + 0x130, 28)
        m.protect(m.skill + 0x3C8, 0)
        for kind, durability, robot_mp in [(None, 0, 14), (0, 1, 12), (1, 1, 15), (2, 1, 13),
                                           (3, 1, 10), (3, 0, 10), (4, 1, 14)]:
            m.write_i(m.actor + 0x1DD4, 0 if kind is None else gear)
            if kind is not None:
                m.protect(gear + 0x128, kind)
                m.protect(gear + 0x700, durability)
                self.assertEqual(m.call(m.read_i(0xD29DFC + 0x118), [], gear), int(not durability))
            for skill, effect, cost, cool, expected in [(27, 2, 14, robot_cool, robot_mp), (56, 0, 50, 8000, 50)]:
                with self.subTest(job=job, kind=kind, durability=durability, skill=skill):
                    m.protect(m.skill + 8, skill)
                    m.protect(m.skill + 0x208, effect)
                    m.write_vector(m.skill + 0x180, [cost], 8, m.protect)
                    m.write_vector(m.skill + 0x1E0, [cool], 8, m.protect)
                    self.assertEqual(m.call(0x5631F0, [m.actor, 1]), expected)
                    self.assertEqual(m.call(0x563460, [m.actor, 1]), cool)

    def test_gunner_voices(self):
        """分别运行 711407、711A64、718238 按 +2414 选择角色语音的完整分支。"""
        for female, robot, reload, throw in [(0, 'GN_LADNRUNNER', 'GN_BURST_READY', 'GN_GRENADE'),
                                              (1, 'R_FG_LRUNNER', 'FG_BURSTER_READY', 'FG_GRENADE')]:
            m = PassiveActionMachine()
            actor = m.obj + 0x10000
            m.write(actor, 0xDF2844)
            m.write(actor + 0x2414, female)
            m.write(actor + 0x3910, 56)
            play = m.read(0xDF2844 + 0x118)
            m.stub(play, 4, 4)
            m.cpu.reg_write(UC_X86_REG_ESI, actor)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.run(0x711407, 0x7114F6)
            m.run(0x711A64, 0x711AAA)
            m.run(0x718238, 0x719C3F)
            tags = [a[0] for pc, _, a in m.log if pc == play] + [m.cpu.reg_read(UC_X86_REG_EAX)]
            self.assertEqual([bytes(m.cpu.mem_read(t, 40)).decode('utf-16-le').split(chr(0))[0]
                              for t in tags], [robot, reload, throw])

    def test_rx78_parameters(self):
        """7CC39F…7CC46D 真实列选择、整数反算和同源模板表。"""
        for folder, scale in [('gunner', 105), ('atgunner', 110)]:
            self.check_rx78(folder, scale)

    def check_rx78(self, folder, scale):
        """同等级下两套 SKL 各自提供 S1。"""
        width, rows, static = skill_data(self.archive, f'skill/{folder}/robotrx78.skl')
        self.assertEqual(static[1], scale)
        for level in (1, 20, 30):
            values = dict(enumerate(rows[(level - 1) * width:level * width]))
            m = PassiveActionMachine()
            self.assertEqual(m.read(0xDF2844 + 0x238), 0x70B9A0)
            self.assertEqual([m.read(0xDD4D28 + i * 4) for i in range(11)],
                             [60002, 60003, 60004, 60013, 60014, 60015, 60016, 60017, 60018, 60025, 60041])
            actor, robot, skill = m.obj + 0x10000, m.obj + 0x20000, m.slots
            m.write(actor, 0xDF2844)
            m.stub(m.read(0xDF2844 + 0x6A0), 1, 1, result=skill)
            m.stub(m.read(0xDF2844 + 0x670), 1, 1, result=level)
            m.stub(m.read(0xDF2844 + 0x1DC), 0, result=60)
            m.stub(0x562690, 8, 1, result=values)
            m.stub(0x562760, 6, 1, result=values)
            m.stub(0x562570, 2, 1, result=dict(enumerate(static)))
            m.cpu.mem_write(0x404540, bytes.fromhex('8b4424048b108911c20400'))
            m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
            for reg, value in ((UC_X86_REG_ESI, actor), (UC_X86_REG_EDI, robot),
                               (UC_X86_REG_ESP, m.stack), (UC_X86_REG_EBP, m.stack + 256)):
                m.cpu.reg_write(reg, value)
            m.run(0x7CC39F, 0x7CC473)
            self.assertEqual([m.read(robot + i) for i in (0x3010, 0x3018, 0x3020, 0x3024)],
                             [values[2], values[1] - 100, values[3] * 100 // values[1], static[1]])

    def test_grenade_launch(self):
        """6FED30 始终执行原方向选择、技能参数装配和 +2CC 运动请求。"""
        for female in [False, True]:
            self.check_launch(female)

    def test_rx78_double(self):
        """执行 72312D…72319F 的双召比较。女枪手被动 42 的 L1 为零。"""
        for folder, expected_rate in [('gunner', 50), ('atgunner', 0)]:
            data = self.archive.read(f'skill/{folder}/rx78ofcrisis.skl')
            first = list(map(int, data.split(b'[level info]')[1].split(b'[/level info]')[0].split()))[1:3]
            self.assertEqual(first[1], expected_rate)
            for roll in (0, 49, 50, 999, 1001):
                m = PassiveActionMachine()
                actor = m.obj + 0x10000
                m.write(actor, 0xDF2844)
                m.write(actor + 0x38F0, 27)
                m.stub(m.read(0xDF2844 + 0x670), 1, 1, result={42: 1})
                m.stub(m.read(0xDF2844 + 0x6A0), 1, 1, result={42: m.slots})
                m.stub(0x562690, 8, 1, result=dict(enumerate(first)))
                m.stub(0x92B830, 0, 1, result=roll)
                m.stub(0x4461B0, 1, 1)
                for reg, value in [(UC_X86_REG_ESI, actor), (UC_X86_REG_EBX, 0),
                                   (UC_X86_REG_ESP, m.stack), (UC_X86_REG_EBP, m.stack + 0x300)]:
                    m.cpu.reg_write(reg, value)
                m.run(0x72312D, 0x72319F)
                self.assertEqual(any(pc == 0x4461B0 for pc, _, _ in m.log), roll % 1000 < expected_rate)

    def check_launch(self, female):
        """+2414 影响地面前伸、掉落高度，空投始终选 Jump。"""
        folder = 'atgunner' if female else 'gunner'
        width, rows, static = skill_data(self.archive, f'skill/{folder}/grenadenone.skl')
        self.assertEqual((static[0], rows[0]), (6, 430) if female else (5, 516))
        cases = [(2, 'Up'), (4, 'Center'), (3, 'Down'), (3, 'Drop')]
        if female:
            cases += [(axis, 'Jump') for axis in (2, 3, 4)]
        for axis, name in cases:
            dropped = name == 'Drop'
            air = name == 'Jump'
            m = PassiveActionMachine()
            actor, skill = m.obj + 0x10000, m.slots
            m.write(actor, 0xDF2844)
            m.write(actor + 0x2414, int(female))
            m.write(0xFC5CAC, 256, m.obj + 0x18000, 0)
            for offset, count, result in [(0x118, 4, 0), (0x668, 1, axis), (0x6A0, 1, skill), (0x670, 1, 1),
                                          (0x1DC, 0, 60), (0x2D4, 1, m.obj + 0x19000), (0x2CC, 13, 0)]:
                m.stub(m.read(0xDF2844 + offset), count, count, result=result)
            m.stub(0x4A8E70, 0, result=1)
            m.stub(0x562570, 2, 1, result=dict(enumerate(static)))
            m.stub(0x562690, 8, 1, result=dict(enumerate(rows[:width])))
            m.stub(0xB305F0, 0, 3)
            m.call(0x6FED30, actor, 56, int(dropped), int(air))
            text = next(args[2] for pc, _, args in m.log if pc == 0xB305F0)
            self.assertEqual(bytes(m.cpu.mem_read(text, 16)).decode('utf-16-le').split(chr(0))[0], name)
            args = next(args for pc, _, args in m.log if pc == m.read(0xDF2844 + 0x2CC))
            self.assertEqual(args[:2], [static[6], rows[0]])
            dx, dz = (44, 70) if female else (55, 74)
            if dropped:
                dx, dz = 0, 72 if female else 88
            if air:
                dx, dz = 30, 75
            self.assertEqual(args[3:10], [0, dx, 0, dz, 4, 0, 4])
            self.assertEqual(struct.unpack('<HH', m.cpu.mem_read(args[10], 4)), (static[3 + dropped], rows[1]))

    def test_air_grenade_availability(self):
        """执行 702991…702A01。角色、跳跃阶段、每跳次数、82 级别与库存逐项独立关闭。"""
        for female, phase, quota, level, stock in [(1, 1, 3, 1, 6), (0, 1, 3, 1, 6),
                (1, 0, 3, 1, 6), (1, 2, 3, 1, 6), (1, 1, 0, 1, 6), (1, 1, 3, 0, 6),
                (1, 1, 3, 1, 0)]:
            m = PassiveActionMachine()
            actor = m.obj + 0x10000
            m.write(actor, 0xDF2844)
            for offset, value in [(0x203C, phase), (0x2414, female), (0x3CD4, quota), (0x3918, stock)]:
                m.write(actor + offset, value)
            m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
            m.stub(0x6FE180, 0)
            m.stub(m.read(0xDF2844 + 0x670), 1, 1, result={82: level})
            m.stub(m.read(0xDF2844 + 0x6A0), 1, 1, result={56: m.slots})
            m.stub(0x5619D0, 1, 1)
            m.cpu.reg_write(UC_X86_REG_ESI, actor)
            m.cpu.reg_write(UC_X86_REG_EBX, 1)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            eligible = female and phase == 1 and quota and level
            m.run(0x702991, 0x702A06 if eligible else 0x702B00)
            self.assertEqual([a for pc, _, a in m.log if pc == 0x5619D0], [[1]] if eligible and stock else [])

    def test_air_grenade_state(self):
        """执行每跳额度、42 的扣数和发射位、跳跃返回参数与着地间隔。"""
        _, _, static = skill_data(self.archive, 'skill/atgunner/grenadenone.skl')
        for mode in (0, 1):
            m = PassiveActionMachine()
            actor, body, next_at = m.obj + 0x10000, m.obj + 0x16000, m.slots + 16
            m.write(actor, 0xDF2844)
            m.write(actor + 0x2414, 1)
            m.write(actor + 0xD8, body)
            m.write(m.slots, 56, mode)
            m.cpu.mem_write(0x402180, bytes.fromhex('8b01c3'))
            m.stub(0x40E9D0, 1, 1, result={0: m.slots, 1: m.slots + 4})
            m.stub(0x562570, 2, 1, result=dict(enumerate(static)))
            for offset, count, result in [(0x6A0, 1, m.slots), (0x4B0, 6, 0), (0x4C4, 3, 0),
                    (0x4BC, 6, 0), (0x3B0, 1, body), (0xFC, 1, 0), (0x118, 4, 0),
                    (0x2A0, 5, 0), (0xA0, 0, 0)]:
                m.stub(m.read(0xDF2844 + offset), count, count, result=result)
            for addr, count, result in [(0x4C9380, 2, 0), (0x522130, 2, 0), (0x728FD0, 1, static[0]),
                    (0x7291B0, 2, 0), (0x551420, 1, next_at), (0xBC3B90, 0, 100),
                    (0x6FED30, 3, 0), (0x407070, 1, 0)]:
                m.stub(addr, count, count, result=result)
            for reg, value in [(UC_X86_REG_ESI, actor), (UC_X86_REG_EDI, 0), (UC_X86_REG_EBX, 0),
                               (UC_X86_REG_ESP, m.stack), (UC_X86_REG_EBP, m.stack + 0x300)]:
                m.cpu.reg_write(reg, value)
            m.run(0x712D8A, 0x712DE2)
            quota = static[9 + mode]
            self.assertEqual(m.read(actor + 0x3CD4), quota)
            m.run(0x71381A, 0x713975)
            self.assertEqual([a for pc, _, a in m.log if pc == 0x7291B0], [[56, static[0] - 1]])
            self.assertEqual(m.read(actor + 0x3CD4), quota - 1)
            self.assertEqual(m.read(next_at), 100 + static[7])
            self.assertEqual([a for pc, _, a in m.log if pc == m.read(0xDF2844 + 0x3B0)], [[61]])
            m.cpu.reg_write(UC_X86_REG_EBX, 0)
            for frame, count in [(0, 0), (1, 1), (1, 1)]:
                m.write(body + 0xF8, frame)
                m.run(0x72448B, 0x7244BC)
                self.assertEqual([a for pc, _, a in m.log if pc == 0x6FED30], [[56, 0, 1]] * count)
            m.run(0x7244CF, 0x724553)
            self.assertEqual(m.read(m.stack + 0x2F0), static[8])
            self.assertEqual([a[0] for pc, _, a in m.log if pc == m.read(0xDF2844 + 0x2A0)], [6])
            m.run(0x71A908, 0x71A9AF)
            self.assertEqual(m.read(next_at), 100 + static[11])
            self.assertEqual(m.read(actor + 0x3CCC), 0xFFFFFFFF)

    def test_grenade_transition(self):
        """675050、675120 只在合法阶段向 +2A0 请求滚动和爆炸。"""
        for state, z, fuse, age, expected in [(2, 0, 500, 499, [3]), (2, 0, 500, 500, [3, 4]),
                                            (2, 75, 500, 500, [4]), (3, 1, 3000, 2999, []),
                                            (3, 1, 3000, 3000, [4])]:
            m = PassiveActionMachine()
            vtable = 0xD697C4
            self.assertEqual(m.read(vtable + 0x238), 0x6754C0)
            m.write(m.obj, vtable)
            m.write(m.obj + 0x7F4, state)
            m.write(m.obj + 0x87C, fuse)
            m.write(m.obj + 0x880, 1)
            m.stub(0x4AAE90, 0)
            m.stub(0xBC3B90, 0, result=age)
            m.stub(m.read(vtable + 0xA0), 0, result=z)
            request = m.read(vtable + 0x2A0)
            m.stub(request, 5, 5)
            m.call(0x675050, m.obj)
            self.assertEqual([a[0] for pc, _, a in m.log if pc == request], expected)
            m.log.clear()
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
            m.run(0x675120, 0x675154)
            self.assertEqual([a[0] for pc, _, a in m.log if pc == request], [4] if state == 2 and fuse < 1000 else [])

    def test_grenade_bounce(self):
        """674B20 向 09h 写运动块，只在控制端且横速足够时重发。"""
        for x, z, controller in [(50, 100, True), (10, 1, True), (12, -400, True), (9, 100, True), (50, 100, False)]:
            m = PassiveActionMachine()
            m.write(m.obj, 0xD697C4)
            phys, motion, table, block = (m.obj + i for i in (0x10000, 0x11000, 0x12000, 0x13000))
            m.write(m.obj + 0xC8, phys)
            m.write(m.obj + 0xD4, 1)
            m.write(phys + 0x78, motion)
            m.write(motion, table)
            m.write(block + 0x12, x)
            m.write(block + 0x22, z)
            for offset, value in ((0x10, block), (0x18, 400), (0x1C, 300)):
                m.write(table + offset, m.stop + 0x300 + offset)
                m.stub(m.stop + 0x300 + offset, 0, result=value)
            m.stub(m.read(0xD697C4 + 0x4C), 0, result=phys)
            m.stub(m.read(0xD697C4 + 0x11C), 1)
            m.stub(0x4A8E70, 0, result=int(controller))
            m.stub(0x521F20, 1)
            m.stub(0xADAF80, 1)
            for offset, count in ((0x34, 2), (0x2C, 1)):
                m.write(m.obj + 0x6100 + offset, m.stop + 0x100 + offset)
                m.stub(m.stop + 0x100 + offset, count, count)
            m.call(0x674B20, m.obj)
            sent = [args for pc, _, args in m.log if pc == m.stop + 0x134]
            self.assertEqual(len(sent), int(x >= 10 and controller))
            if sent:
                address, length = sent[0]
                self.assertEqual(length, 103)
                self.assertEqual([m.read(address + i) for i in (0, 4, 8, 0x12, 0x22)],
                                 [400, 300, 1, x // 2, z // 2 if z > 0 else 100])
            elif x < 10:
                self.assertIn(0xADAF80, [pc for pc, _, _ in m.log])

    def test_game(self):
        """回放角色、两端协议与原有的怪物来源路径。"""
        subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-game', '--lib',
                        '--', 'gunner_ordnance', 'antberr_gent_east_robot_peer', '--nocapture'],
                       cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
