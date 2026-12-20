"""核对 Citris-60 罗刹附身偏移、双端预警、怪物碰撞和地面标记。"""
import hashlib
from pathlib import Path
import struct
import subprocess
import sys
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_AL, UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EIP, UC_X86_REG_ESP
from reference_ani import parse
from reference_physics_exe import OriginalPhysics
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / '.agents/skills/dnf-npk-maintenance/scripts'))
import npk_maintenance


class EpidemicRasa(unittest.TestCase):
    """仅读取工程内的原版素材和可执行文件，不连接服务器。"""

    def test_field_callbacks(self):
        """隔离原版附加比较、吞噬及周期计时函数，核实相等及迟到帧的处理。"""
        m = OriginalPhysics()
        cpu = m.cpu

        def invoke(address, this, *args):
            """按 thiscall 传入已知实例，检查指令已执行至函数返回。"""
            stack = m.vector - 0x400
            cpu.mem_write(stack, struct.pack('<' + 'i' * (len(args) + 1), m.stop, *args))
            cpu.reg_write(UC_X86_REG_ECX, this)
            cpu.reg_write(UC_X86_REG_ESP, stack)
            cpu.emu_start(address, m.stop, count=150)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), m.stop)
            return cpu.reg_read(UC_X86_REG_AL)

        # 只替代运行时类型转换、受保护字段读取和当前对象时钟。
        cpu.mem_write(0xc5ba03, b'\x8b\x44\x24\x04\xc3')
        cpu.mem_write(0x402180, b'\x8b\x01\xc3')
        cpu.mem_write(0x438b60, b'\xd9\x01\xc3')
        cpu.mem_write(0xbc3b90, b'\xb8' + struct.pack('<i', 1950) + b'\xc3')
        interface = m.obj + 0x87c
        compare = m.read_i(0xd5ea78 + 0x18)
        self.assertEqual(compare, 0x640ad0)
        m.write_i(m.owner + 0x74, m.vector)
        for value in (9, 10, 11):
            m.write_i(m.owner + 0x78, m.vector + 24)
            cpu.mem_write(m.vector + 0x10, struct.pack('<f', 10))
            m.write_i(interface + 8, 25)
            m.write_i(interface + 0x24, value)
            self.assertEqual(invoke(compare, interface, m.owner, 0), value <= 10)
            cpu.mem_write(m.vector + 0x10, struct.pack('<f', -10))
            m.write_i(interface + 0xc, value)
            self.assertEqual(invoke(0x5c23d0, interface, m.owner, 0), value >= 10)
            m.write_i(m.owner + 0x78, 10)
            m.write_i(interface + 8, 41)
            m.write_i(interface + 0x30, value)
            m.write_i(interface + 0x2c, 0)
            self.assertTrue(invoke(compare, interface, m.owner, 0))
            m.write_i(interface + 0x2c, value)
            self.assertEqual(invoke(compare, interface, m.owner, 0), value <= 10)
        for address, offset in [(0x6404d0, 0x88c), (0x63e740, 0x880)]:
            m.write_i(m.obj + offset, 1780)
            m.write_i(m.obj + offset + 4, 2100)
            invoke(address, m.obj)
            self.assertEqual((m.read_i(m.obj + offset), m.read_i(m.obj + offset + 4)), (1950, 2270))
        for interval, reset, immediate, frames, hits in [
            (100, 1, 1, [0, 99, 102, 200, 202], [0, 102, 202]),
            (250, 1, 1, [0, 249, 260, 500, 510], [0, 260, 510]),
            (250, 0, 1, [0, 249, 260, 500, 510], [0, 260, 500]),
            (1000, 0, 0, [0, 999, 1005, 2000], [1005, 2000]),
        ]:
            invoke(0xb2fa40, m.obj, interval, -1, reset, immediate)
            invoke(0xb2fa70, m.obj, 0)
            self.assertEqual([t for t in frames if invoke(0xb2faa0, m.obj, t)], hits)
        # 791F0F 读取范围，791F1A..791F1F 整除后压入 5C21E0。只替代对象距离。
        distance_check = m.read_i(0xdec528 + 0x10)
        self.assertEqual(distance_check, 0x577e00)
        m.write_i(m.obj + 4, m.owner)
        m.write_i(m.owner + 4, m.vector)
        m.write_i(m.vector, m.vector + 0x100)
        m.write_i(m.vector + 0x108, 0x4a6ce0)
        cpu.mem_write(0x4a6ce0, b'\x8b\x41\x04\xc2\x08\0')
        for diameter in (300, 301):
            stack = m.vector - 0x400
            cpu.reg_write(UC_X86_REG_ESP, stack)
            cpu.reg_write(UC_X86_REG_EAX, diameter)
            cpu.emu_start(0x791f1a, 0x791f20, count=8)
            radius = m.read_i(stack - 4)
            self.assertEqual(radius, 150)
            m.write_i(m.owner + 0x10, radius)
            for distance in (149, 150, 151):
                m.write_i(m.vector + 4, distance)
                self.assertEqual(invoke(distance_check, m.obj, m.owner), distance <= radius)

    def test_flying_mark_callback(self):
        """在隔离 CPU 中执行 63E820 全部分支，仅记录图形接口和首帧查询参数。"""
        m = OriginalPhysics()
        cpu = m.cpu
        calls = []
        hooks = {0xba9e40: 2, 0xbac6e0: 1, 0x54a6c0: 10, 0xba9eb0: 1}

        def record(cpu, address, size, data):
            """记录进入各绘制接口时的全部栈参数和读取 IMG 使用的实例。"""
            stack = cpu.reg_read(UC_X86_REG_ESP)
            if address == 0xbac6e0:
                self.assertEqual(cpu.reg_read(UC_X86_REG_ECX), m.owner)
            calls.append((address, tuple(m.read_i(stack + 4 * (n + 1)) for n in range(hooks[address]))))

        m.write_i(0x10a2ab0, m.owner)
        for address in hooks:
            cpu.hook_add(UC_HOOK_CODE, record, begin=address, end=address)
            cpu.mem_write(address, (b'\xb8' + struct.pack('<I', m.vector) + b'\xc2\x04\0')
                          if address == 0xbac6e0 else b'\xc3')
        callback = m.read_i(0xd7628c + 0x190)
        self.assertEqual(callback, 0x63e820)
        for phase in range(4):
            for bound in (0, 1):
                for after in (0, 1):
                    for mirrored in (0, 1):
                        calls.clear()
                        m.write_i(m.obj + 0x87c, phase)
                        m.write_i(m.obj + 0x8e0, bound)
                        stack = m.vector - 0x400
                        cpu.mem_write(stack, struct.pack('<5I', m.stop, after, 422, 340, mirrored))
                        cpu.reg_write(UC_X86_REG_ECX, m.obj)
                        cpu.reg_write(UC_X86_REG_ESP, stack)
                        cpu.emu_start(callback, m.stop, count=100)
                        self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), m.stop)
                        expected = [(0xba9e40, (2, 0)), (0xbac6e0, (0,)),
                                    (0x54a6c0, (170, 80, m.vector, 0x3f800000, 0x3f800000, 0, -1, 0, 0, 0)),
                                    (0xba9eb0, (2,))]
                        self.assertEqual(calls, expected if after and phase == 1 and not bound else [])

    def test_attachment_offset(self):
        """AD6285 和 63FEC1 取当前动画第零帧的右边界，再做有符号整除。"""
        archive = Archive.open(ROOT / 'dnf-client/Script.pvf')
        path = 'passiveobject/character/swordman/animation/epidemicrasa/stay.ani'
        motion = parse(archive.read(path))
        frame = motion['frames'][0]
        image = motion['image_paths'][frame['image_path_index']]['text']
        pack = ROOT / 'dnf-client/ImagePacks2/ghost_sprite_character_swordman_effect_epidemicrasa.npk'
        data = pack.read_bytes()
        key = npk_maintenance.filename_key(ROOT / 'raw-exe/DNF.exe')
        entries, _ = npk_maintenance.parse(data, key)
        entry, = (e for e in entries if e['path'] == 'sprite/' + image.lower())
        img = data[entry['offset']:entry['offset'] + entry['bytes']]
        self.assertEqual(hashlib.sha256(img).hexdigest(),
                         '22d1e1fa1ac6ba758423642939e4d06e48447354b26624e49129091a9e04c71a')
        self.assertEqual(struct.unpack_from('<2I', img, 24), (2, 33))
        cursor = 32
        for _ in range(frame['image_frame']):
            kind, compression = struct.unpack_from('<2I', img, cursor)
            cursor += 8 if kind == 17 else 20 if compression == 1 else 36
        width, _, _, left = struct.unpack_from('<4i', img, cursor + 8)
        self.assertEqual((frame['image_position'][0], left, width), (-47, 31, 32))
        self.assertEqual(int((frame['image_position'][0] + left + width) / 2), 8)

    def test_battle(self):
        """执行本机命中、异机状态收发、位置上限、回收和离屏绘制测试。"""
        result = subprocess.run(['cargo', 'test', '--offline', '--locked',
                                 '--target-dir', 'target/ghost-verification',
                                 '--config', 'profile.test.package.dnf-game.opt-level=0',
                                 '--config', 'profile.test.package.dnf-client.opt-level=0',
                                 '-p', 'dnf-game', '-p', 'dnf-client', '--lib', '--', '--nocapture',
                                 'epidemic_rasa', 'soulbringer_fields', 'swordman_khazan',
                                 'spirit_wave_dark_aura', 'spirit_wave_saya_battle',
                                 'swordman_stolen_casts', 'swordman_field_layers'], cwd=ROOT,
                                check=True, stdout=subprocess.PIPE)
        for name in (b'epidemic_rasa_monster_hit', b'epidemic_rasa_warning_and_binding',
                     b'epidemic_rasa_live_skill', b'soulbringer_fields_128_targets',
                     b'soulbringer_fields_overlap', b'soulbringer_fields_removal',
                     b'soulbringer_fields_dark_aura', b'spirit_wave_dark_aura',
                     b'soulbringer_fields_scaling', b'soulbringer_fields_confusion',
                     b'soulbringer_fields_dismiss', b'soulbringer_fields_distance',
                     b'epidemic_rasa_status_columns', b'epidemic_rasa_mark'):
            self.assertIn(name + b' ... ok', result.stdout)


if __name__ == '__main__':
    unittest.main()
