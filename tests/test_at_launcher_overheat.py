"""从 Citris-60 重新执行超温重火器的两个倍率函数与 1A 开关。"""
import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'tools'))
from at_launcher_overheat_evidence import REPORT, SERVER, collect, server_sources


class AtLauncherOverheat(unittest.TestCase):
    """检查 Rust 样本使用的原表、指令、调用者和本地服务器来源。"""

    def test_original(self):
        """执行同一映像，检查职业表中 BBQ 与远古粒子炮的区别。"""
        expected = json.loads(REPORT.read_text(encoding='utf-8'))
        expected.pop('server')
        actual = collect()
        self.assertEqual(expected, actual)
        self.assertEqual(actual['targets'], [39, 12, 13, 36, 14, 40, 75])
        self.assertEqual(len(actual['calls']), 16)
        self.assertEqual(len(actual['toggles']), 16)
        self.assertEqual(len(actual['samples']), 50)
        for path, frames in actual['actors'].items():
            guard = Path(path).stem in ('extruderready', 'extrudercharge')
            self.assertEqual({f.get('[DAMAGE TYPE]', 0) for f in frames}, {int(guard)})
            if Path(path).stem == 'subweaponfrontrapid1':
                self.assertEqual(len(frames), 6 if '/atanimation/' in path else 5)
        self.assertEqual(len(actual['laser_cannon']), 12)
        for limit, elapsed, weapon, slots, effects in actual['laser_cannon']:
            full = limit > 0 and elapsed >= limit
            self.assertEqual(slots, ([9, 9] if weapon else [9]) if full else [])
            self.assertEqual(effects, [0x3F99999A] if full and weapon == 32239 else [])
        self.assertEqual(actual['layers']['cast'], [[i, 0, 1, 1] for i in (-1, 1, 2)])
        flags = actual['layers']['flags']
        self.assertEqual(len(flags), 33)
        self.assertEqual({v[1] for v in flags.values()}, {1})
        self.assertEqual({pc for pc, (detach, _) in flags.items() if detach}, {
            '71D4BD', '711F65', '711F90', '712370', '7123A8', '7123E0', '71240B',
            '712436', '712461', '71248C', '7124BF', '7090E6', '709168', '70FA4B', '70FA6F',
        })
        recoil = actual['recoil']
        self.assertEqual(len(recoil['boundary']), 42)
        for skill, velocity, local, requested, queued in recoil['boundary']:
            stopped = skill in (39, 40) and abs(velocity) <= 5
            self.assertEqual((requested, queued), (stopped, stopped and local))
        self.assertEqual(recoil['gates'], [[1, 0], [1, 0], [1, 0], [1, 1]])
        self.assertEqual(len(recoil['steps']), 20)
        for skill, held, limit, speed, span, step, at, velocity in recoil['steps']:
            initial = 250 if skill == 40 else 400 if held >= limit else 100 + 300 * held // limit
            self.assertEqual(abs(speed), initial)
            self.assertEqual(span, initial * 2)
            self.assertEqual(at, ((span - 10 + step - 1) // step) * step)
            self.assertLessEqual(abs(velocity), 5)
        male, female = actual['selections']
        for row, job, muzzle, glow, order, offset, layer, voices in (
            (male, 2, [303, 83], 3, 1000, [0, 0], -10, ['GN_LASER', 'R_GN_LASER_SHOT', 'GN_MVISION']),
            (female, 5, [270, 72], 4, 3000, [-25, 13], 0, ['R_FG_LSHOT', 'FG_LSHOT_SHOT', 'FG_MVISION']),
        ):
            self.assertEqual((row['job'], row['muzzle'], row['glow_frame'], row['glow_layer'],
                              row['offset'], row['extruder']), (job, muzzle, glow, order, offset, layer))
            self.assertEqual(row['names'][:2] + [row['names'][-2]], voices)
            for path in row['names'][2:-2]:
                self.assertEqual(Path(path).name.startswith('AT'), job == 5)
            self.assertEqual('/AT_Custom/' in row['names'][-1], job == 5)

    def test_vision_expiration(self):
        """原附加对象通过 4CD500 处理死亡，+74 另查本次挂接传入的驱散位。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ECX, UC_X86_REG_EBP, UC_X86_REG_EDI

        m = OriginalGameWindows()
        owner, nodes, alive, stale = [m.manager + i * 0x1000 for i in range(4)]
        # 72897E 调用的构造器以 mov [esi], D1FDAC 设置实例的虚表。
        self.assertEqual(bytes(m.cpu.mem_read(0x4725C2, 2)), b'\xc7\x06')
        table = m.read(0x4725C4)
        self.assertEqual([m.read(table + slot) for slot in (0x40, 0x50, 0x68, 0x74)],
                         [0x9A00B0, 0x578F40, 0x4712B0, 0x4712D0])
        m.write(owner, 0, nodes, nodes + 8)
        m.write(nodes, stale, alive)
        m.write(alive, table)
        m.write(stale, table)
        m.cpu.mem_write(alive + 0x50, bytes([1]))
        calls = []

        def death(cpu, address, size, opaque):
            """只记录经过死亡回调的附加实例，不替换虚表或该回调。"""
            calls.append(cpu.reg_read(UC_X86_REG_ECX))

        m.cpu.hook_add(UC_HOOK_CODE, death, begin=0x9A00B0, end=0x9A00B0)
        m.call(0x4CD500, owner)
        self.assertEqual(calls, [alive])
        self.assertEqual(m.call(m.read(table + 0x68), alive) & 255, 1)
        self.assertEqual(bytes(m.cpu.mem_read(0x728A35, 7)), bytes.fromhex('6a015656ff5350'))
        for flag in (0, 1):
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_EDI, alive)
            m.write(m.stack + 0x10, flag)
            m.cpu.emu_start(0x579092, 0x57909E, count=4)
            self.assertEqual(m.call(m.read(table + 0x74), alive) & 255, flag)

    def test_extruder_packet(self):
        """执行 712690 的附加实参判断和 666574 的同一物件参数消费，检查七项和八项两种 05。"""
        from at_launcher_overheat_evidence import float_bits
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn.x86_const import (UC_X86_REG_ESI, UC_X86_REG_EBX, UC_X86_REG_EBP,
                                       UC_X86_REG_ESP, UC_X86_REG_EIP)

        m = OriginalGameWindows()
        base = m.stack - 0x48
        actor = m.manager
        data = m.manager + 0x2000
        # 对象使用原 05 接收虚表。只替换主人的命中修正读数，不改乘法、截断和实参写入。
        self.assertEqual(m.read(0xD7D114 + 0x238), 0x666100)
        self.assertEqual(bytes(m.cpu.mem_read(0x942DBE, 6)), bytes.fromhex('ff9238020000'))
        m.cpu.mem_write(0x6FF240, bytes.fromhex('d94104c3'))
        for accuracy, expected in [(0., 0), (5., -50), (1.5, -15)]:
            m.write(actor + 4, float_bits(accuracy))
            m.write(base, 0, data, data + 28, data + 32)
            m.write(data, 71, 104, 410, 6111, 400, 0, 0, 0)
            m.write(m.stack + 12, 0xDEADBEEF)
            m.cpu.reg_write(UC_X86_REG_ESI, actor)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x200)
            m.cpu.emu_start(0x712690, 0x7126C7, count=5000)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x7126C7)
            self.assertEqual((m.read(base + 8) - data) // 4, 8 if accuracy else 7)
            self.assertEqual(m.read(data + 28), expected & 0xFFFFFFFF)
            m.cpu.reg_write(UC_X86_REG_EBX, base)
            m.cpu.emu_start(0x666574, 0x6665D7, count=100)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x6665D7)
            self.assertEqual(m.read(m.stack + 12), float_bits(-accuracy) if accuracy else 0xDEADBEEF)

    @unittest.skipUnless(SERVER.is_file(), '缺少本机 Citris60-Server 源码压缩包')
    def test_server(self):
        """检查本机原中继和装备磨损处理器，避免误用其他协议版本。"""
        self.assertEqual(json.loads(REPORT.read_text(encoding='utf-8'))['server'], server_sources())


if __name__ == '__main__':
    unittest.main()
