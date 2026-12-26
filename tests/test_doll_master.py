"""人偶玄关的施法、强化、扣血与组队回放。"""
import subprocess
import unittest
from pathlib import Path

from reference_game_windows_exe import OriginalGameWindows
from test_monster_slot_evidence import Constructors, dispatch
import test_expeller

ROOT = Path(__file__).resolve().parents[1]


class DollMaster(unittest.TestCase):
    """隔离执行原指令，保留跳表、动画比较、单次标志和循环边界。"""

    def test_cast(self):
        """原版工厂与第六帧分派，包括冰霜控偶师覆盖的虚函数。"""
        image = Constructors()
        for index, vt in [(37, 0xe1103c), (38, 0xe11734), (39, 0xe11e2c),
                          (40, 0xe12524), (50006, 0xe12c1c)]:
            self.assertEqual(dispatch(image, index)[3:5], ['7fbeb0', '7fb9b0']
                             if index == 40 else ['7fbcb0', '7f9e20'])
            m = OriginalGameWindows()
            obj, ani = m.manager, 0x2030000
            m.write(obj, vt)
            m.write(ani + 0x168, 0)
            calls = []
            stub = test_expeller.Expeller.record_stubs(m, calls)
            stub(m.read(vt + 0x23c), 0, 17)
            stub(m.read(vt + 0x3b0), 1, ani)
            stub(m.read(vt + 0x100), 0, ani)
            ground = m.read(vt + 0x6ec)
            self.assertEqual(ground, 0x7f9c50 if index == 50006 else 0x7f95f0)
            branches = [0x7f9da0, ground, 0x7faf60, 0x7fa240, 0x7fb6c0, 0x7fb7c0]
            for pc in branches:
                stub(pc)
            for mode, pc in enumerate(branches):
                m.write(obj + 0x302c, mode, 0)
                for frame, count in [(5, 0), (6, 1), (6, 0), (7, 0)]:
                    calls.clear()
                    m.write(ani + 0xf8, frame)
                    m.call(0x7fb8c0, obj)
                    self.assertEqual([row[0] for row in calls if row[0] in branches],
                                     [pc] * count, (index, mode, frame))

    def test_golem_count(self):
        """7FA4A3 重新清零计数器，每个双 WORD 身份均经 51CC50。"""
        m = OriginalGameWindows()
        calls = []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        obj, reader, vt = m.manager, 0x2020000, 0x2030000
        m.write(0x108c6e8, reader)
        m.write(reader, vt)
        m.write(vt + 0x54, 0x7f95f0)
        m.write(vt + 0x5c, 0x7f9da0)
        stub(0x501aa0, 0, 2)
        stub(0x51cc50, 2)
        m.cpu.mem_write(0xc5ba03, b'\x31\xc0\xc3')
        # 保留函数自己的初始计数器，只替代流读取和对象查询。
        for pc in [0x7f95f0, 0x7f9da0]:
            m.cpu.mem_write(pc, bytes.fromhex('8b442404 8b0d00000402 8908 c20400'))
        for count in range(7):
            m.write(0x2040000, count)
            calls.clear()
            m.call(0x7fa350, obj)
            self.assertEqual(sum(c[0] == 0x51cc50 for c in calls), count)

    def test_monster_status_level(self):
        """执行 4AA444 的三个槽，重复安装应始终读取 4ACFAE 保存的原偏移。"""
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESP, UC_X86_REG_EDI, UC_X86_REG_EIP
        from reference_skill_exe import OriginalSkills
        m = OriginalSkills()
        m.reset()
        obj, bp = 0x2004000, 0x200e000
        for i, (kind, delta) in enumerate(((7, 0), (18, 0), (5, -2))):
            m.write_i(obj + 0x620 + 4*i, kind)
            m.protect(obj + 0x85c + 8*i, delta & 0xffffffff)
            m.protect(obj + 0x644 + 8*i, 0)
        for level in (19, 19, 23):
            m.write_i(obj + 0x7a4, level)
            m.cpu.reg_write(UC_X86_REG_EBP, bp)
            m.cpu.reg_write(UC_X86_REG_EDI, obj)
            m.cpu.reg_write(UC_X86_REG_ESP, bp - 0x1000)
            m.cpu.emu_start(0x4aa444, 0x4aa4b2, count=500)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x4aa4b2)
            result = [m.call(0x402180, [], receiver=obj + 0x644 + 8*i) for i in range(3)]
            self.assertEqual(result, [level, 0, level-2])

    def test_rock_position(self):
        """原 4A61A0 方向零在各个 X 偏移上同时测试正负 Y。"""
        m = OriginalGameWindows()
        obj, vt, out = m.manager, 0x2020000, 0x2030000
        m.write(obj, vt)
        m.write(vt + 0xb8, 0x7f95f0)
        calls = []
        test_expeller.Expeller.record_stubs(m, calls)(0x7f95f0, 3)
        m.write(out, 100, 200)
        m.call(0x4a61a0, obj, out, out+4, 100, 200, 20, 0, 10)
        self.assertEqual([row[1:3] for row in calls],
                         [(100+x, 200+y) for radius in [0, 10, 20]
                          for x in [0, 10, -10, 20, -20]
                          for y in ([radius, -radius] if radius else [0])])
        self.assertEqual((m.read(out), m.read(out+4)), (100, 200))

    def test_dogri_toggle(self):
        """保留 7FC249 的分派及两个真实计时器调用，只隔离时钟读数和异常处理。"""
        from unicorn.x86_const import (UC_X86_REG_EBX, UC_X86_REG_ESI, UC_X86_REG_ESP,
                                       UC_X86_REG_EIP)
        m = OriginalGameWindows()
        obj, calls = m.manager, []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        stub(0x7fad50)
        stub(0x7faa30)
        m.call(0x7f9b20, obj)
        m.cpu.mem_write(0xbc3b90, bytes.fromhex("a1 00000402 c3"))
        for period, first in [(5000, True), (4000, False), (3000, False)]:
            m.call(0xb2fa40, obj + 0x3084, period, -1, 1, 1)
            m.cpu.mem_write(obj + 0x30ac, bytes([1]))
            for now in range(0, 12001, 20):
                calls.clear()
                m.write(0x2040000, now)
                m.cpu.reg_write(UC_X86_REG_ESI, obj)
                m.cpu.reg_write(UC_X86_REG_EBX, 0)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                m.cpu.emu_start(0x7fc249, 0x7fc28f, count=120)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x7fc28f)
                apply = first ^ bool((now // period) % 2)
                expected = [0x7fad50 if apply else 0x7faa30] if now % period == 0 else []
                self.assertEqual([c[0] for c in calls], expected, (period, now))
            m.call(0xb2fa60, obj + 0x3084)

    def test_bubble_stuck(self):
        """真实 +268 在两种接触结果下均先登记独立图形和声音，再把 STUCK 传入基类。"""
        m = OriginalGameWindows()
        obj, vt, effect = m.manager, 0xd5684c, 0x2030000
        m.write(obj, vt)
        calls = []
        stub = test_expeller.Expeller.record_stubs(m, calls)
        for pc, count in [(0x401e80, 0), (0xb30c10, 2), (0xade260, 1), (0x4a1690, 3),
                          (0x51f090, 7), (0x4aa6d0, 3)]:
            stub(pc, count, effect)
        for slot, count in [(0xcc, 0), (0x98, 0), (0x9c, 0), (0xa0, 0), (0x118, 4)]:
            stub(m.read(vt + slot), count)
        for slot, count in [(0xc8, 1), (0x8c, 3)]:
            stub(m.read(0xd248f4 + slot), count)
        for stuck in [0, 1]:
            calls.clear()
            m.call(m.read(vt + 0x268), obj, 0, 0, stuck)
            order = [0x51f090, m.read(vt + 0x118), 0x4aa6d0]
            self.assertEqual([c[0] for c in calls if c[0] in order], order)
            self.assertEqual(calls[-1][-1], stuck)

    def test_runtime(self):
        """复用本地真实 PVF、离屏绘制与协议验证。"""
        subprocess.run(['cargo', '--config', 'profile.dev.package.dnf-game.opt-level=0',
                        '--config', 'profile.dev.package.dnf-client.opt-level=0',
                        '--config', 'profile.dev.package.dnf-pvf.opt-level=0',
                        'test', '--offline', '--locked', '-p', 'dnf-game', '-p', 'dnf-client',
                        '-p', 'dnf-protocol', '--lib', '--', 'doll_master', 'monster_message_words',
                        'monster_overhead', 'interval_timer_original', 'character_statue_pixels',
                        'noirpera_sunken_rock_peer', 'noirpera_vapor_bubble_two_seats',
                        'native_behavior_speech_visibility', 'noirpera_contact_feedback',
                        'native_behavior_attack_armor', 'native_behavior_script_armor'], cwd=ROOT, check=True)


if __name__ == '__main__':
    unittest.main()
