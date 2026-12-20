"""用同版脚本、原版函数片段和双端角色测试核对鬼泣及阿修罗的接入部分。"""
import json
from pathlib import Path
import re
import struct
import subprocess
import sys
import unittest

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_physics_exe import OriginalPhysics

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from soulbringer_asura_evidence import OUT, build, sha


class SoulbringerAsura(unittest.TestCase):
    """只执行本地受控片段，测试过程不启动原客户端。"""

    def test_sources(self):
        """检查转职和觉醒没有错列，重算脚本、程序和选取的素材包散列。"""
        data = build()
        self.assertEqual(data, json.loads(OUT.read_bytes()))
        page = (ROOT / 'docs/pvf-script/soulbringer-asura.md').read_text('utf8')
        self.assertCountEqual(re.findall(r'^\| (\d+) \| ([^|]+) \|', page, re.M),
                              [(i, s['name']) for group in data['skills'].values() for i, s in group.items()])
        self.assertEqual([len(data['skills'][g]) for g in ('2', '4')], [17, 18])
        for growth, expected in [('2', {'87', '89'}), ('4', {'88', '92'})]:
            self.assertEqual({i for i, s in data['skills'][growth].items() if s['awakening']}, expected)
        root = ROOT / 'dnf-client'
        audio = json.loads((root / 'swordman-skill-audio.json').read_bytes())
        cues = {'SM_GHOST_SAYA', 'GHOST_SAYA', 'WAVE_HIT', 'SM_ICEWAVE', 'SM_FIREWAVE',
                'G_ICEWAVE_MOVING', 'ICEWAVE_CREATE', 'R_SLASH_HIT'}
        self.assertLessEqual(cues, set(audio['tags']))
        self.assertFalse(cues.intersection(audio['missing_roots']))
        for group in ('saya', 'asurawave'):
            manifest = json.loads((root / f'{group}-resources.json').read_bytes())
            self.assertEqual(data['exe_sha256'], manifest['exe_sha256'])
            self.assertTrue(manifest['packages'])
            for pack in manifest['packages']:
                self.assertEqual(sha((root / pack['output']).read_bytes()), pack['sha256'])

    def test_wear_and_aura(self):
        """从 780F8E 直接执行非武器损耗，从 5C2419 执行同类附加效果比较。"""
        m = OriginalPhysics()
        cpu = m.cpu
        for value in (0, 1, 13, 99, 100, 999, 1000):
            for reduction in (0, 20):
                cpu.reg_write(UC_X86_REG_EDI, m.obj)
                cpu.reg_write(UC_X86_REG_EAX, value)
                cpu.reg_write(UC_X86_REG_ESP, m.vector)
                m.write_i(m.obj + 0x3bf4, reduction)
                cpu.emu_start(0x780f8e, 0x780fb1, count=40)
                self.assertEqual(cpu.reg_read(UC_X86_REG_EAX), value * (100 - reduction) // 100)
        for new, old in [(-4, 6), (-6, 6), (-9, 6)]:
            cpu.reg_write(UC_X86_REG_EAX, new)
            cpu.reg_write(UC_X86_REG_EBP, m.vector)
            cpu.reg_write(UC_X86_REG_ESP, m.vector - 16)
            m.write_i(m.vector + 4, m.stop)
            cpu.mem_write(m.vector - 4, struct.pack('<f', old))
            cpu.emu_start(0x5c2419, m.stop, count=30)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EAX) & 255, abs(new) >= old)

    def test_saya_timer(self):
        """578430 传入计时值。验证延迟首次更新和单次卡顿跨过三个周期的情况。"""
        m = OriginalPhysics()
        m.write_i(m.obj, 1000)
        m.write_i(m.obj + 4, -1)
        m.write_i(m.obj + 8, 0x100)
        for now, expected in [(37, 1), (1036, 0), (1037, 1), (4200, 1),
                              (4201, 1), (4202, 1), (4203, 0), (5037, 1)]:
            m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
            m.cpu.reg_write(UC_X86_REG_ESP, m.vector)
            m.write_i(m.vector, m.stop)
            m.write_i(m.vector + 4, now)
            m.cpu.emu_start(0xb2faa0, m.stop, count=100)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX) & 255, expected)

    def test_wave_coordinates(self):
        """645BD8..645CB9 直接读取原版生成的下一枚对象、打包参数及世界坐标。"""
        m = OriginalPhysics()
        m.write_i(m.obj, m.table)
        for right in (0, 1):
            for index, (vfunc, value) in enumerate([(0xcc, right), (0x98, 600), (0x9c, 100),
                                                    (0xa0, 0), (0x198, m.owner)]):
                # 只替换位置、方向和所有者读取，保留寻址、浮点截断和参数压栈。
                address = m.code + 0x400 + 0x100 * right + 16 * index
                m.write_i(m.table + vfunc, address)
                m.cpu.mem_write(address, b'\xb8' + struct.pack('<I', value) + b'\xc3')
            for step in range(12):
                m.write_i(m.obj + 0x1d8, 20002 + step % 6)
                m.write_i(m.obj + 0x87c, step)
                m.write_i(m.obj + 0x880, 20)
                m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
                m.cpu.reg_write(UC_X86_REG_EBP, m.vector)
                m.cpu.reg_write(UC_X86_REG_ESP, m.vector - 0x100)
                m.cpu.emu_start(0x645bd8, 0x645cb9, count=300)
                args = struct.unpack('<12i', m.cpu.mem_read(m.cpu.reg_read(UC_X86_REG_ESP), 48))
                x = 600 + (1 if right else -1) * (21 + int(step * 1.2))
                self.assertEqual(args, (m.owner, 20002 + (step + 1) % 6, ((step + 1) << 16) | 20,
                                        x, 100 + (-8 if step % 2 else 8), 0, right, 0, 0, 0, 0, 0))

    def test_blache_selection(self):
        """隔离执行 63ADB0 与 63AFD0，分开验证数量、权值和令鬼神消失的条件。"""
        m = OriginalPhysics()
        cpu = m.cpu
        room, items = m.owner, m.owner + 0x1000
        m.write_i(m.obj, m.table)
        m.write_i(room + 0x90, items)
        m.write_i(0x102a120, 29)

        def method(offset, body):
            """为原调用方提供读取模拟对象字段的虚函数。"""
            address = m.code + 0x1200 + offset * 8
            m.write_i(m.table + offset, address)
            cpu.mem_write(address, body)

        method(0x60, b'\xb8' + struct.pack('<I', room) + b'\xc3')
        method(0x6a0, b'\xb8' + struct.pack('<I', m.owner_table) + b'\xc2\x04\x00')
        method(0x2c, bytes.fromhex('b8 01000000 c20400'))
        method(0x98, bytes.fromhex('8b4104 c3'))
        method(0x9c, bytes.fromhex('8b4108 c3'))
        method(0x198, bytes.fromhex('8b410c c3'))
        method(0x68, bytes.fromhex('8b4110 c3'))
        method(0x64, bytes.fromhex('8b442404 894110 c20400'))
        # 动态类型转换只在模拟类型标识相等时返回指针。静态列读取用各异的列号来区分取值。
        cpu.mem_write(0xc5ba03, bytes.fromhex('8b442404 8b542410 395014 7402 31c0 c3'))
        cpu.mem_write(0x562570, bytes.fromhex('8b442404 c20800'))
        cpu.mem_write(0xbc3b90, bytes.fromhex('b8 64000000 c3'))
        fields = []
        for i, (skill, x, owner) in enumerate([(25, 0, m.obj), (36, 465, m.obj), (41, 10, m.obj),
                                               (75, 10, m.obj), (25, 466, m.obj), (36, 0, m.owner)]):
            ptr = m.obj + 0x5000 + i * 0x1000
            fields.append(ptr)
            m.write_i(items + i * 4, ptr)
            cpu.mem_write(ptr, struct.pack('<6i', m.table, x, 0, owner, 1, 0xfe3df0 if skill == 75 else 0xfe3144))
            m.write_i(ptr + 0x884, skill)
            for key in ([0x880, 0x884] if skill == 75 else [0x88c, 0x890]):
                m.write_i(ptr + key, 1000 if key in (0x880, 0x88c) else 1320)
        m.write_i(room + 0x94, items + 4 * len(fields))
        for i, offset in enumerate((0x390c, 0x3908, 0x36d4)):
            ptr = m.obj + 0xc000 + i * 32
            m.write_i(m.obj + offset, ptr)
            m.write_i(ptr, m.table)
            m.write_i(ptr + 0x10, 1)

        def run(entry, weighted):
            """执行地图遍历、归属和距离、身上附加效果检查，跳转到测试返回点。"""
            cpu.reg_write(UC_X86_REG_ESP, m.vector)
            cpu.mem_write(m.vector, struct.pack('<6i', m.stop, m.obj, 0, 0, 465, weighted))
            cpu.emu_start(entry, m.stop, count=8000)
            return cpu.reg_read(UC_X86_REG_EAX)

        self.assertEqual(run(0x63adb0, 0), 7)
        self.assertEqual(run(0x63adb0, 1), sum(range(9, 16)))
        m.write_i(m.obj + 4, 466)
        self.assertEqual(run(0x63adb0, 0), 4)
        m.write_i(m.obj + 4, 0)
        run(0x63afd0, 0)
        self.assertEqual(run(0x63adb0, 0), 4)
        for i, ptr in enumerate(fields):
            start = ptr + (0x880 if i == 3 else 0x88c)
            self.assertEqual(struct.unpack('<2i', cpu.mem_read(start, 8)),
                             (100, 420) if i < 4 else (1000, 1320))

    def test_wave_eye_input(self):
        """直接执行 78C9AF 和 793EAE，核对状态替换表、用技标志和普通攻击标记。"""
        m = OriginalPhysics()
        cpu = m.cpu
        m.write_i(m.obj, m.table)
        m.write_i(m.obj + 0x3b00, m.owner)
        m.write_i(m.owner, m.owner_table)
        m.write_i(m.owner_table + 0x68, m.code + 0x400)
        cpu.mem_write(m.code + 0x400, bytes.fromhex('8b4104 c3'))
        m.write_i(m.table + 0x760, m.code + 0x420)
        cpu.mem_write(m.code + 0x420, bytes.fromhex('8b442404 c20800'))
        # 输入只命中传入编号，成功用技后停在原虚调用，读取尚未入栈的返回地址之前的参数。
        cpu.mem_write(0x56b360, b'\x31\xc0\x3b\x0d' + struct.pack('<I', m.vector + 8) +
                      bytes.fromhex('0f95c0 f7d8 c3'))
        m.write_i(m.table + 0x78c, m.code + 0x440)
        cpu.mem_write(m.code + 0x440, bytes.fromhex('b801000000 c21000'))
        cpu.mem_write(0x402180, bytes.fromhex('b8ffffffff c3'))
        for enabled in (0, 1):
            m.write_i(m.owner + 4, enabled)
            for skill, state in ((20, 53), (21, 52), (22, 54)):
                m.write_i(m.vector + 8, skill)
                for register, value in ((UC_X86_REG_ESI, m.obj), (UC_X86_REG_EDI, 0),
                                        (UC_X86_REG_EBP, m.vector), (UC_X86_REG_ESP, m.vector - 0x400)):
                    cpu.reg_write(register, value)
                stop = 0x78ca26 if enabled else 0x78ca2e
                cpu.emu_start(0x78c9af, stop, count=250)
                self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), stop)
                if enabled:
                    args = struct.unpack('<5i', cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP), 20))
                    self.assertEqual(args, (state, 0, 1, 0, 0))
            cpu.reg_write(UC_X86_REG_EBX, 0)
            cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.write_i(m.obj + 0x3b14, 0)
            cpu.emu_start(0x793eae, 0x79c78a if enabled else 0x793ede, count=80)
            self.assertEqual(m.read_i(m.obj + 0x3b14), enabled)

    def test_rust(self):
        """断言每条回归实际执行，避免筛选名失效时空跑。"""
        result = subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game',
                                 '--lib', 'spirit_wave'], cwd=ROOT, check=True,
                                stdout=subprocess.PIPE, text=True, encoding='utf8')
        for suffix in ('passives', 'dark_aura', 'saya_battle', 'chains', 'shortcuts'):
            self.assertIn(f'spirit_wave_{suffix} ... ok', result.stdout)
        client = subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-client',
                                 '--lib', 'swordman_saya_player_hit'], cwd=ROOT, check=True,
                                stdout=subprocess.PIPE, text=True, encoding='utf8')
        self.assertIn('swordman_saya_player_hit ... ok', client.stdout)


if __name__ == '__main__':
    unittest.main()
