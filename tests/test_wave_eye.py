"""本地 Citris-60 暗天波动眼和鬼印珠。隔离执行原函数片段，核对素材及 Rust 双端回放。"""
import ast
import hashlib
import json
import re
import struct
import subprocess
import unittest

from unicorn.x86_const import (UC_X86_REG_ESP, UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_EBP,
                               UC_X86_REG_ESI, UC_X86_REG_EBX, UC_X86_REG_EAX, UC_X86_REG_EDX)

from reference_physics_exe import OriginalPhysics, ROOT
from version_manifest import load_sources


class WaveEye(unittest.TestCase):
    """验证实际的 x86 代码、重打包资源和角色入口。"""

    def test_launcher_age(self):
        """只读本地启动器，核对 launch_citris 传给 40DC19 的第八项。"""
        try:
            launcher = load_sources()['client'].parent / 'AradLauncher.exe'
        except (ValueError, FileNotFoundError) as error:
            self.skipTest(str(error))
        if not launcher.is_file():
            self.skipTest('未配置 Citris60-1.1.0-full 的 AradLauncher.exe')
        raw = launcher.read_bytes()
        self.assertEqual(hashlib.sha256(raw).hexdigest(),
                         'db8d7d3c1828a76a76a08d2cef3fd986b86e6da76912f828bcec1c2faaa1a790')
        self.assertEqual(raw[0xBC5324:0xBC5326], b'MZ')
        self.assertEqual(raw[0xBC6847:0xBC684C], bytes.fromhex('68 18 55 41 00'))  # push 415518
        self.assertEqual(raw[0xBC689F:0xBC68A5], bytes.fromhex('ff 15 64 50 41 00'))  # CreateProcessW
        command = raw[0xBD923C:0xBD923C+84].decode('utf-16le').rstrip('\0')
        argv = command.split(' ', 1)[1].split('?')
        self.assertEqual(len(argv), 15)
        age = (ROOT / 'crates/game/src/age_type.rs').read_text('utf8')
        self.assertEqual(argv[7], re.search(r'CITRIS_USER_AGE: i32 = (\d+)', age)[1])

    def test_age_type(self):
        """执行 423A7D 的小写转换、账号、服务器号和年龄分支，再追 64A79B 的三套 ANI。"""
        m = OriginalPhysics()
        cpu = m.cpu
        m.write_i(0x108BDD8, m.obj)
        m.write_i(m.obj + 0x34, m.owner)
        m.write_i(0x107F5AC, m.code + 0x900)
        # 不需要创建 UI、声音设备及调试日志。保留 43FB80 的写入和 BC92A0 对后缀的处理。
        for addr in [m.code + 0x900, 0x438E30, 0x5569A0]:
            cpu.mem_write(addr, b'\xc3')
        # 将受保护整数的存储替换成一个 DWORD，给 C5C171 提供原 ASCII 小写转换需要的 CRT 环境。
        cpu.mem_write(0x402180, b'\x8b\x01\xc3')
        cpu.mem_write(0xC65751, b'\xb8' + struct.pack('<I', m.code + 0xa00) + b'\xc3')
        m.write_i(m.code + 0xa64, m.code + 0xd00)
        m.write_i(0x10827FC, m.code + 0xd00)
        # 把当前 PVF 唯一的 [light server no] 键 8 放进 421300 查询的树。
        sentinel, node = m.obj + 0x600, m.obj + 0x640
        m.write_i(0x108CB68 + 0x20, sentinel)
        m.write_i(sentinel + 4, node)
        cpu.mem_write(sentinel + 0x15, b'\x01')
        cpu.mem_write(node, struct.pack('<5I', sentinel, sentinel, sentinel, 8, 1))
        # 92B830 的替代函数只记录调用数并返回所选奇偶值，保留真正的选图逻辑。
        counter = m.obj + 0x700
        cpu.mem_write(0x92B830, b'\xff\x05' + struct.pack('<I', counter)
                      + b'\xa1' + struct.pack('<I', counter + 4) + b'\xc3')
        cases = [(age, 0, 'user0001', kind) for age, kind in
                 [(-1, 2), (14, 2), (15, 0), (17, 0), (18, 1), (20, 1)]]
        cases += [(20, 0, s, 2) for s in ('testman111', 'DNFTEST248', 'dnftest249', 'Dnftest250')]
        cases += [(20, 8, 'user0001', 2), (20, 9, 'dnftest2500', 1)]
        for age, group, name, expected in cases:
            m.write_i(m.owner + 0x100, age)
            m.write_i(0x10873C0, group)
            cpu.reg_write(UC_X86_REG_EBP, m.vector)
            cpu.reg_write(UC_X86_REG_ESI, m.obj)
            cpu.reg_write(UC_X86_REG_EBX, 0)
            cpu.reg_write(UC_X86_REG_ESP, m.vector - 0x1000)
            cpu.reg_write(UC_X86_REG_ECX, m.table)
            m.write_i(m.obj + 0x70, m.table)
            m.write_i(m.obj + 0x74, m.table + 2 * len(name))
            cpu.reg_write(UC_X86_REG_EAX, m.obj + 0x70)
            cpu.reg_write(UC_X86_REG_EDX, m.obj + 0x74)
            m.write_i(m.vector - 0xA4C + 4, m.table)
            m.write_i(m.vector - 0xA4C + 0x14, len(name))
            m.write_i(m.vector - 0xA4C + 0x18, 31)
            cpu.mem_write(m.table, name.encode('utf-16le') + b'\0\0')
            cpu.emu_start(0x423A7D, 0x423B75, count=5000)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x423B75)
            self.assertEqual(m.read_i(m.obj + 0x15c), expected, (age, group, name))
            suffix = bytes(cpu.mem_read(0x128D380, 4)).decode('utf-16le').split('\0')[0]
            self.assertEqual(suffix, ('18', '', 'TN')[expected])
            for quality, draw in [(0, 0), (1, 0), (2, 0), (2, 1), (3, 1)]:
                m.write_i(0x114F90C, quality)
                m.write_i(counter, 0)
                m.write_i(counter + 4, draw)
                cpu.emu_start(0x64A79B, 0x64A7E5, count=80)
                self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x64A7E5)
                self.assertEqual(m.read_i(counter), int(expected != 2 and quality >= 2))
                addr = m.read_i(m.vector - 0x10)
                body = bytes(cpu.mem_read(addr, 90)).decode('utf-16le').split('\0')[0]
                variant = 'TN' if expected == 2 else 'Horror' if quality >= 2 and draw == 0 else ''
                self.assertEqual(body, 'Animation/WaveEye/FinishEye' + variant + '%d.ani')

    def test_points(self):
        """从 EXE 映像取波动枪偏移和 24 个眼坐标，与重写的两个表逐项对照。"""
        cpu = OriginalPhysics().cpu
        source = (ROOT / 'crates/game/src/passive_object/wave_eye.rs').read_text('utf8')
        for name, addr, width, count in [('SPEARS', 0xDEA2D8, 3, 7), ('EYES', 0xDBBBE0, 2, 24)]:
            expr = re.search(r'const ' + name + r'\s*:.*?=\s*(\[.*?\]);', source, re.S)[1]
            rows = list(struct.iter_unpack('<' + 'i'*width, cpu.mem_read(addr, 4*count*width)))
            self.assertEqual(ast.literal_eval(expr), [list(row) for row in rows])

    def test_claw_offsets(self):
        """只替换随机数入口，实际运行 649DD0 中的三次区间插值、截断和乘除。"""
        m = OriginalPhysics()
        c = m.cpu
        for n, target in [(0, (-160, 195, 135)), (49, (-150, 200, 148)),
                          (50, (-150, 200, 150)), (99, (-140, 205, 165))]:
            c.mem_write(0x92B830, b'\xb8' + struct.pack('<I', n) + b'\xc3')
            c.ctl_remove_cache(0x92B830, 0x92B838)
            c.reg_write(UC_X86_REG_ESP, m.vector)
            c.mem_write(m.vector, struct.pack('<4I', m.stop, m.obj, m.obj + 4, m.obj + 8))
            c.mem_write(m.obj, struct.pack('<3i', -150, 200, 150))
            c.emu_start(0x649DD0, m.stop, count=300)
            self.assertEqual(c.reg_read(UC_X86_REG_EIP), m.stop)
            self.assertEqual(struct.unpack('<3i', c.mem_read(m.obj, 12)), target)

    def test_bead_contact_pause(self):
        """执行 5FD230 → 4AA6D0 → 4F9350 → 4A7960 → 521B20 → 93CD80，区分停顿和成功计数。"""
        m = OriginalPhysics()
        cpu = m.cpu
        move, particle, target, effect = m.obj + 0x2000, m.obj + 0x3000, m.owner, m.owner + 0x3000
        m.write_i(m.obj, 0xD7571C)
        m.write_i(m.obj + 0xB4, 0x21)
        m.write_i(m.obj + 0xC8, move)
        m.write_i(m.obj + 0xE0, m.table)
        m.write_i(m.table, m.table)
        m.write_i(move + 0x78, particle)
        m.write_i(particle, 0xD22D94)
        m.write_i(target, 0xD7571C)
        # 仅替换计时器的外部时钟和数值存储。保留原对象、运动单元与 PTL 的暂停开关和恢复判断。
        clock = m.code + 0x800
        cpu.mem_write(0x402180, bytes.fromhex('8b 01 c3'))
        cpu.mem_write(0xBC3B90, b'\xa1' + struct.pack('<I', clock) + b'\xc3')
        cpu.mem_write(0xBC3DC0, bytes.fromhex('c6 01 01 c3'))
        cpu.mem_write(0xBC3E40, bytes.fromhex('c6 01 00 c3'))
        # 将动画分配和绘制替换为桩。5FD230 的实际分支仍决定是否创建动画并递增次数。
        cpu.mem_write(0x401E80, b'\xb8' + struct.pack('<I', effect) + b'\xc3')
        for address, size in [(0xADE330, 16), (0x4A1690, 12), (0x51F090, 28),
                              (m.code + 0x500, 12), (m.code + 0x510, 4)]:
            cpu.mem_write(address, b'\xc2' + struct.pack('<H', size))
        m.write_i(0xD248F4 + 0x8C, m.code + 0x500)
        m.write_i(0xD248F4 + 0xC8, m.code + 0x510)
        # 原初始化入口的 +3C 对应对象 +1D8+3C。
        cpu.reg_write(UC_X86_REG_ESI, m.obj + 0x1d8)
        cpu.reg_write(UC_X86_REG_ESP, m.vector)
        cpu.emu_start(0x439FF5, 0x439FF9, count=2)
        self.assertEqual(m.read_i(m.obj + 0x214), 1)
        for now, target_type, stuck, duration, hits, until in [
            (0, 0x21, 0, 0, 0, 0), (10, 0x11, 1, 100, 0, 110),
            (40, 0x11, 0, 10, 1, 110), (60, 0x11, 0, 100, 2, 160),
        ]:
            m.write_i(clock, now)
            m.write_i(target + 0xB4, target_type)
            m.write_i(m.obj + 0x3B4, duration)
            cpu.reg_write(UC_X86_REG_ESP, m.vector)
            cpu.reg_write(UC_X86_REG_ECX, m.obj)
            cpu.mem_write(m.vector, struct.pack('<4I', m.stop, target, m.table + 0x100, stuck))
            cpu.emu_start(0x5FD230, 0x4F93A2, count=500)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x4F93A2)
            self.assertEqual(m.read_i(m.obj + 0x892) & 0xffff, hits)
            self.assertEqual(m.read_i(m.obj + 0x188) + m.read_i(m.obj + 0x18C), until)
        for now in (159, 160):
            m.write_i(clock, now)
            cpu.reg_write(UC_X86_REG_ESP, m.vector)
            cpu.reg_write(UC_X86_REG_ECX, m.obj)
            cpu.emu_start(0x4A8980, 0x4A89BF, count=300)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x4A89BF)
            for offset in [m.obj + 0x184, m.obj + 0x50, move + 0xD0, particle + 0xB1, particle + 0x6C]:
                self.assertEqual(cpu.mem_read(offset, 1)[0], int(now < 160), hex(offset))
            self.assertEqual(cpu.mem_read(m.obj + 0x80, 1)[0], 0)

    def test_bead_trajectory(self):
        """核对 PTL、ATK 和 93D260 的实际整数落点。150 毫秒重置一次，扣掉 100 毫秒停顿。"""
        from reference_particle import OriginalParticle
        from reference_pvf import Archive
        pvf = Archive.open(ROOT / 'dnf-client/Script.pvf')
        ptl = pvf.read('character/swordman/particle/reflectguardbead.ptl')
        self.assertRegex(ptl, rb'\[straight line\].*?\s+\[move variable 1\]\s+180\s+180')
        attack = pvf.read('passiveobject/character/swordman/attackinfo/reflectguardbead.atk')
        self.assertRegex(attack, rb'\[hit info\]\s+`\[blow\]`\s+`\[no blood\]`\s+100\s+1.5')
        test = (ROOT / 'crates/game/src/dungeon/battle/peer/tests/reflect_guard_test.rs').read_text('utf8')
        offsets = ast.literal_eval(re.search(r'let offsets = (\[.+\]);', test)[1])
        m = OriginalParticle()
        for left in (0, 1):
            block = bytearray(103)
            struct.pack_into('<3i3H2i', block, 0, 330, 60, 68, 1, 0, 0, 180, 180)
            struct.pack_into('<BiH2i', block, 88, left, 3300, 0, 100, 100)
            positions = [m.motion(block, n * (150 - 100))[0] for n in range(10)]
            self.assertEqual(positions, [330 + (-dx if left else dx) for dx in offsets])

    def test_tau_captain_horn(self):
        """执行 59A30D 的装备选择、4E9CE0 的控制端和装备遍历、真实 +D8 与 5CB4C0 的满印门。"""
        m = OriginalPhysics()
        cpu = m.cpu
        cpu.reg_write(UC_X86_REG_EAX, 27111)
        cpu.emu_start(0x59A30D, 0x59A32B, count=7)
        self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x59A32B)
        self.assertEqual(m.read_i(0xD4251C + 0xd8), 0x5A96A0)
        self.assertEqual(m.read_i(0xDF1844 + 0x4d4), 0x77DA70)
        m.write_i(m.owner, 0xDF1844)
        m.write_i(m.obj, 0xD4251C)
        m.write_i(m.owner + 0x1DB0 + 4 * 9, m.obj)
        m.write_i(m.obj + 0x790, m.owner)
        # 隔离受保护整数、临时事件向量、脚本条件、调试 RTTI。保留 4A8E70 和 58E580 的 +918 写入。
        cpu.mem_write(0x402180, bytes.fromhex('8b 01 c3'))
        cpu.mem_write(0x407070, bytes.fromhex('c2 04 00'))
        cpu.mem_write(0x46C030, bytes.fromhex('c2 18 00'))
        cpu.mem_write(0xC5BA03, b'\xa1' + struct.pack('<I', m.table) + b'\xc3')
        for skill, local, swordman in [(50, True, True), (58, True, True), (20, True, True),
                                        (50, False, True), (58, True, False)]:
            m.write_i(m.table, m.owner if swordman else 0)
            m.write_i(0x10DC134, m.owner if local else 0)
            m.write_i(m.obj + 0x918, -1)
            cpu.reg_write(UC_X86_REG_ESP, m.vector)
            cpu.reg_write(UC_X86_REG_ECX, m.owner)
            cpu.mem_write(m.vector, struct.pack('<3I', m.stop, skill, 1))
            grant = local and swordman and skill in (50, 58)
            end = 0x7829C0 if grant else 0x4E9D8F
            cpu.emu_start(0x4E9CE0, end, count=600)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), end)
            self.assertEqual(m.read_i(m.obj + 0x918), skill if local else -1)
            if grant:
                sp = cpu.reg_read(UC_X86_REG_ESP)
                self.assertEqual(struct.unpack('<3I', cpu.mem_read(sp+4, 12)), (1, 0, 1))
                self.assertEqual(cpu.reg_read(UC_X86_REG_ECX), m.owner)
        # 替换 404540 的数值包装和 B2EB90 的外部词条读取，保留 5CACD0 和完整控制权判断。
        cpu.mem_write(0x404540, bytes.fromhex('8b 44 24 04 8b 00 89 01 c2 04 00'))
        cpu.mem_write(0xB2EB90, bytes.fromhex('8b 44 24 04 c3'))
        m.write_i(m.obj + 4, m.owner)
        m.write_i(0x108C6F0, m.table)
        for mode, count, local, manual, end in [
            (1, 5, True, True, 0xA5BD20), (1, 5, True, False, m.stop),
            (1, 5, False, True, m.stop), (4, 5, True, True, m.stop),
            (6, 5, True, True, m.stop), (1, 4, True, True, 0x5CB130),
        ]:
            m.write_i(0x10DC134, m.owner if local else 0)
            m.write_i(m.obj + 0x70, mode)
            m.write_i(m.obj + 0x8C, count)
            cpu.reg_write(UC_X86_REG_ESP, m.vector)
            cpu.reg_write(UC_X86_REG_ECX, m.obj)
            cpu.mem_write(m.vector, struct.pack('<8I', m.stop, 1, 5, 0, 0, 0, 0, int(manual)))
            cpu.emu_start(0x5CB4C0, end, count=300)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), end)
            if end == 0xA5BD20:
                sp = cpu.reg_read(UC_X86_REG_ESP)
                self.assertEqual(struct.unpack('<5I', cpu.mem_read(sp+4, 20)), (0xDF1, 0xff9bc8e6, 16, 0, 0))

    def test_bead_update(self):
        """只替换普通物件更新、PTL 读时钟和虚方法，执行原命中上限与寿命分支。"""
        m = OriginalPhysics()
        c = m.cpu
        c.mem_write(0x4AAE90, b'\xc3')
        m.write_i(m.obj, m.table)
        m.write_i(m.obj + 0xc8, m.owner)
        m.write_i(m.owner + 0x78, m.obj)
        m.write_i(m.obj + 0xf4, m.owner)
        m.write_i(m.obj + 0x59, 1600)
        m.write_i(m.table + 0x10, m.code + 0x400)
        m.write_i(m.table + 0x2c, m.code + 0x420)
        m.write_i(m.table + 0xfc, m.code + 0x440)
        m.write_i(m.table + 0x170, m.code + 0x450)
        c.mem_write(m.code + 0x400, b'\xb8' + struct.pack('<I', m.obj) + b'\xc3')
        c.mem_write(m.code + 0x420, b'\xa1' + struct.pack('<I', m.owner + 4) + b'\xc3')
        c.mem_write(m.code + 0x440, b'\xc2\x04\x00')
        c.mem_write(m.code + 0x450, b'\xc2\x04\x00')
        c.mem_write(0x4A8E70, b'\x33\xc0\xc3')
        for now, hits, ending in [(1299, 1, 0), (1300, 1, 1), (25, 2, 1)]:
            c.reg_write(UC_X86_REG_ESP, m.vector)
            c.reg_write(UC_X86_REG_ECX, m.obj)
            m.write_i(m.owner + 4, now)
            c.mem_write(m.obj + 0x890, struct.pack('<HHH', 0, hits, 2))
            c.emu_start(0x5FCE20, 0x5FCF91, count=100)
            self.assertEqual(c.reg_read(UC_X86_REG_EIP), 0x5FCF91)
            self.assertEqual(c.mem_read(m.obj + 0x890, 1)[0], ending)

    def test_material(self):
        """复核本地包内使用的图片和原脚本来源记录。"""
        client = ROOT / 'dnf-client'
        manifest = json.loads((client / 'waveeye-resources.json').read_bytes())
        self.assertEqual(manifest['exe_sha256'], hashlib.sha256((ROOT / 'raw-exe/DNF.exe').read_bytes()).hexdigest())
        self.assertTrue(manifest['packages'])
        paths = {item['path'] for pack in manifest['packages'] for item in pack['entries']}
        self.assertIn('sprite/character/swordman/effect/waveeye/(tn)eye.img', paths)
        scripts = {item['path'] for item in manifest['scripts']}
        for n in [1, 2]:
            self.assertIn(f'passiveobject/character/swordman/animation/waveeye/finisheyetn{n}.ani', scripts)
        for pack in manifest['packages']:
            self.assertTrue(pack['entries'])
            self.assertEqual(hashlib.sha256((client / pack['output']).read_bytes()).hexdigest(), pack['sha256'])
        audio = json.loads((client / 'swordman-skill-audio.json').read_bytes())
        cues = {'A_DARK', 'A_FINISH', 'A_GLASS_BREAK', 'A_FIREWAVE', 'A_ICEWAVE',
                'GHOST_BALL', 'BECK_HIT', 'FIRE_EXPLOSION_CREATE'}
        self.assertLessEqual(cues, set(audio['tags']))
        self.assertFalse(cues.intersection(audio['missing_roots']))

    def test_in_game(self):
        """无窗口运行状态、技能栏、判定框、提前终结、自动终结和创建包测试。"""
        subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game', '-p', 'dnf-client', '--lib',
                        '--', 'client_age_type_channel', 'wave_eye_', 'swordman_render_wave_eye',
                        'reflect_guard_bead_', 'tau_captain_horn_'], check=True, cwd=ROOT)


if __name__ == '__main__':
    unittest.main()
