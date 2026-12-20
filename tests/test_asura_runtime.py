"""复核 Citris-60 的刻印、挫折、鬼印珠通行和蓄满绘制。"""
from pathlib import Path
import json
import struct
import subprocess
import sys
import unittest

from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_ESP, UC_X86_REG_ECX
from reference_physics_exe import OriginalPhysics, ROOT

sys.path.insert(0, str(ROOT / 'tools'))
from asura_runtime_evidence import OUT, build


class AsuraRuntime(unittest.TestCase):
    """原程序只在隔离 CPU 内执行，测试不操作用户窗口。"""

    def test_sources(self):
        """核对程序、脚本和重打包的原始素材来源及音频索引。"""
        self.assertEqual(build(), json.loads(OUT.read_bytes()))
        data = json.loads((ROOT / 'dnf-client/swordman-skill-audio.json').read_bytes())
        needed = set('SM_WAVE_CARVING WAVE_CARVING_GET WAVE_CARVING WAVE_CARVING_END '
                     'WAVE_CARVING_LOOP SM_KILL_WAVE KILL_WAVE_LOOP QUAKE_WAVE_LOOP '
                     'HOOP_SHIELD SM_RETURN_DISK GHOST_BALL FIRE_EXPLOSION_CREATE BECK_HIT'.split())
        self.assertLessEqual(needed, set(data['tags']))
        self.assertFalse(needed.intersection(data['missing_roots']))

    def test_mark_entry(self):
        """按代码节复查增加刻印的五个直接调用点，隔离执行模式四和六的早退以及飞行物判定。"""
        import re
        from exe_disasm import load_pe
        data, base, sections, _ = load_pe(ROOT / 'raw-exe/DNF.exe')
        sites = []
        for name, _, rva, size, raw in sections:
            if name.rstrip(b'\0') != b'.text':
                continue
            for call in re.finditer(b'\xe8', data[raw:raw+size-4]):
                address = base + rva + call.start()
                displacement = struct.unpack_from('<i', data, raw + call.start() + 1)[0]
                if address + 5 + displacement == 0x7829c0:
                    sites.append(address)
        self.assertEqual(sites, [0x5a96fb, 0x5cade2, 0x794057, 0x7978ec, 0x799c01])
        m = OriginalPhysics()
        stack = m.stop + 0x5000
        for mode in (4, 6):
            m.write_i(m.obj + 0x70, mode)
            m.cpu.mem_write(stack, struct.pack('<8I', m.stop, 1, 5, 0, 0, 0, 0, 1))
            m.cpu.reg_write(UC_X86_REG_ESP, stack)
            m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
            m.cpu.reg_write(UC_X86_REG_EAX, 1)
            m.cpu.emu_start(0x5cb4c0, m.stop, count=40)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX) & 255, 0)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_ESP), stack + 32)
        self.assertEqual(m.read_i(0xd7571c + 0x1c0), 0x4f8d30)
        m.write_i(m.obj, m.table)
        m.write_i(m.table + 0x2c, m.code)
        m.write_i(m.obj + 0xc8, m.vector)
        m.cpu.mem_write(m.code, b'\xa1' + struct.pack('<I', m.vector) + b'\xc2\x04\x00')
        for flags, ptl in [(True, m.owner), (True, 0), (False, m.owner)]:
            m.write_i(m.vector, int(flags))
            m.write_i(m.vector + 0x78, ptl)
            m.write_i(stack, m.stop)
            m.cpu.reg_write(UC_X86_REG_ESP, stack)
            m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
            m.cpu.emu_start(0x4f8d30, m.stop, count=40)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX), int(flags and bool(ptl)))

    def test_mask(self):
        """直接执行 4A2510 与 4A4B30。两个通道从 255 到 220，回到 255 时撤销掩码。"""
        m = OriginalPhysics()
        stack = m.stop + 0x5000
        m.write_i(m.obj + 0x194, 0x5980ffff)
        for elapsed, expected in [(0, 255), (50, 237), (100, 220), (150, 237), (200, 255)]:
            m.cpu.mem_write(stack, struct.pack('<5I', m.stop, 255, 220, elapsed, 100))
            m.cpu.reg_write(UC_X86_REG_ESP, stack)
            m.cpu.emu_start(0x4a2510, m.stop, count=800)
            value = m.cpu.reg_read(UC_X86_REG_EAX) & 255
            self.assertEqual(value, expected)
            m.cpu.mem_write(stack, struct.pack('<3I', m.stop, 0xffff, value * 257))
            m.cpu.reg_write(UC_X86_REG_ESP, stack)
            m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
            m.cpu.emu_start(0x4a4b30, m.stop, count=200)
            self.assertEqual(m.read_i(m.obj + 0x194), 0x59800000 | value * 257)
            self.assertEqual(m.read_i(m.obj + 0x198), 0 if value == 255 else 0xffff)

    def test_obstacle(self):
        """在原 +288 中只替换 ACT、渲染对象访问和销毁出口，保留控制权判断与所有早退。"""
        m = OriginalPhysics()
        stack = m.stop + 0x5000
        # 20032 的表项是从构造、更新、碰撞和退场四个独立入口交叉核对的。
        for offset, target in [(0xb8, 0x4f81e0), (0x170, 0x4aba40), (0x168, 0x5fd110),
                               (0x194, 0x5fce20), (0x288, 0x4ab330)]:
            self.assertEqual(m.read_i(0xd7571c + offset), target)
        m.write_i(m.obj, m.table)
        m.write_i(m.obj + 0xd8, m.vector)
        m.write_i(m.owner, m.owner_table)
        m.write_i(0x10dc134, m.owner)
        # INC 只记录入口调用次数。虚函数 +16C 返回测试赋予的实际控制者。
        m.cpu.mem_write(0x4f9130, b'\xff\x05' + struct.pack('<I', m.vector) + b'\xc2\x0c\x00')
        m.write_i(m.table + 0x170, m.code)
        m.cpu.mem_write(m.code, b'\xff\x05' + struct.pack('<I', m.vector+4) + b'\xc2\x04\x00')
        m.write_i(m.table + 0x16c, m.code + 32)
        m.cpu.mem_write(m.code+32, b'\xa1' + struct.pack('<I', m.vector+8) + b'\xc3')
        m.write_i(m.table + 0x2f0, m.code + 64)
        m.write_i(m.owner_table + 0x100, m.code + 64)
        m.write_i(m.owner_table + 0x2f8, m.code + 96)
        m.cpu.mem_write(m.code+64, bytes.fromhex('b8 01000000 c3'))
        m.cpu.mem_write(m.code+96, bytes.fromhex('31c0 c3'))
        for other in (0, m.owner):
            for local, vanish in [(True, True), (True, False), (False, True), (False, False)]:
                m.write_i(m.vector+8, m.owner if local else m.obj)
                m.write_i(m.obj + 0x538, int(vanish))
                m.write_i(m.vector, 0)
                m.write_i(m.vector + 4, 0)
                m.cpu.mem_write(stack, struct.pack('<4I', m.stop, 0xffffffff, 0, other))
                m.cpu.reg_write(UC_X86_REG_ESP, stack)
                m.cpu.reg_write(UC_X86_REG_ECX, m.obj)
                m.cpu.emu_start(0x4ab330, m.stop, count=300)
                self.assertEqual(m.read_i(m.vector), 1)
                self.assertEqual(m.read_i(m.vector+4), int(local and vanish))
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_ESP), stack+16)

    def test_runtime(self):
        """实际快捷键、施法、命中时钟、双端对象注销，以及左右朝向的离屏差分。"""
        run = subprocess.run(['cargo', 'test', '--locked', '--offline', '-p', 'dnf-game',
                              '-p', 'dnf-client', '--lib', '--', 'asura_runtime', 'swordman_grand_charge',
                              'swordman_vane_target', 'mastery_actions_guard', 'additive_empty_tiles_match_repaint'],
                             cwd=ROOT, capture_output=True, encoding='utf8', errors='replace')
        self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
        for name in ['bead_move_collision', 'damage_aura_owner', 'wave_switches_and_damage', 'interruption_and_mind_flash',
                     'swordman_render_asura_runtime', 'swordman_grand_charge', 'maintain_and_room_change',
                     'consume_marks_together', 'asura_runtime_aura_cost', 'reflect_guard_mark',
                     'swordman_vane_target', 'mastery_actions_guard', 'additive_empty_tiles_match_repaint']:
            self.assertIn(name + ' ... ok', run.stdout)


if __name__ == '__main__':
    unittest.main()
