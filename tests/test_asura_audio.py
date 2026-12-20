"""在本地 Citris-60 的隔离指令、PVF、重封资源和 Rust 混音器之间对照阿修罗声音。"""
import hashlib
import json
import struct
import subprocess
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_ani import parse
from reference_physics_exe import OriginalPhysics, ROOT
from reference_pvf import Archive


class Audio(OriginalPhysics):
    """替换对象虚表的播放与停组函数，记录其所有者、标签和组号。"""

    def __init__(self):
        """为当前原版映像创建独立声音日志。"""
        super().__init__()
        self.events = []
        self.stack = self.stop + 0x5000
        self.play = self.code + 0x800
        self.stop_group = self.code + 0x810
        self.write_i(self.owner, self.owner_table)
        self.write_i(self.obj + 4, self.owner)
        self.write_i(self.owner_table + 0x118, self.play)
        self.write_i(self.owner_table + 0x11c, self.stop_group)
        self.cpu.mem_write(self.play, bytes.fromhex('c21000'))
        self.cpu.mem_write(self.stop_group, bytes.fromhex('c20400'))
        for slot in (self.play, self.stop_group):
            self.cpu.hook_add(UC_HOOK_CODE, self.observe, begin=slot, end=slot)

    def observe(self, cpu, address, _size, _data):
        """接收真实 thiscall，按原宽字符串和带符号组号解析。"""
        sp = cpu.reg_read(UC_X86_REG_ESP)
        owner = cpu.reg_read(UC_X86_REG_ECX)
        if address == self.play:
            ptr, group, _, _ = struct.unpack('<4i', cpu.mem_read(sp + 4, 16))
            label = bytes(cpu.mem_read(ptr, 80)).decode('utf-16le', 'replace').split('\0')[0]
        else:
            group = self.read_i(sp + 4)
            label = None
        self.events.append((owner, label, group))

    def run(self, begin, end, instance, register=0, *params):
        """保留实例字段，重置局部栈和调用者寄存器。"""
        self.events.clear()
        for reg, value in ((UC_X86_REG_ESP, self.stack), (UC_X86_REG_EBP, self.vector),
                           (UC_X86_REG_ECX, instance), (UC_X86_REG_ESI, instance),
                           (UC_X86_REG_EBX, register), (UC_X86_REG_EDI, 0)):
            self.cpu.reg_write(reg, value)
        self.cpu.mem_write(self.stack, struct.pack('<' + 'I' * (1 + len(params)), self.stop, *params))
        self.cpu.emu_start(begin, end, count=600)
        if self.cpu.reg_read(UC_X86_REG_EIP) != end:
            raise ValueError('声音调用未按预期返回')
        return list(self.events)


class AsuraAudio(unittest.TestCase):
    """技能、原版声音入口和真实资源逐层对照。"""

    def test_marks(self):
        """每次追加和自然消退一次，循环只在模式集合边界切换。"""
        m = Audio()
        modes = {1, 2, 3}
        for old in (0, 1, 2, 3, 4, 6):
            for new in (0, 1, 2, 3, 4, 6):
                m.write_i(m.vector - 0x14, old)
                expected = []
                if new in (2, 3):
                    expected.append((m.owner, 'WAVE_CARVING' if new == 2 else 'WAVE_CARVING_END', -1))
                if (old in modes) != (new in modes):
                    expected.append((m.owner, 'WAVE_CARVING_LOOP' if new in modes else None, 14))
                start = {2: 0x5cb2f9, 3: 0x5cb375}.get(new, 0x5cb426)
                self.assertEqual(m.run(start, 0x5cb47b, m.obj, new), expected, (old, new))
            m.write_i(m.obj + 0x70, old)
            self.assertEqual(m.run(0x5ca5f0, m.stop, m.obj),
                             [(m.owner, 'WAVE_CARVING_LOOP', 14)] if old in modes else [])
        self.assertEqual(m.run(0x5c25a0, m.stop, m.obj), [(m.owner, 'KILL_WAVE_LOOP', 7)])

    def test_bead(self):
        """进入第 4 帧和跨帧抵达都触发一次，控制权判断发生在两个声音之后。"""
        m = Audio()
        for first in (4, 5):
            m.write_i(m.owner + 0x3c73, 0)
            self.assertEqual(m.run(0x78b766, 0x78ba13, m.owner, 3), [])
            self.assertEqual(m.run(0x78b766, 0x78b7a6, m.owner, first),
                             [(m.owner, 'GHOST_BALL', -1), (m.owner, 'SM_RETURN_DISK', -1)])
            self.assertEqual(m.run(0x78b766, 0x78b7a6, m.owner, first), [])

    def test_ani(self):
        """AD8290 使用每帧 +74 作播放标记，离开后再次回到该帧才可重播。"""
        m = Audio()
        m.write_i(m.obj + 0x60, m.vector)
        m.write_i(m.obj + 0x64, m.vector + 0x8c * 2)
        m.write_i(m.vector + 0x5c, m.table)
        m.write_i(m.vector + 0x6c, 11)
        m.write_i(m.vector + 0x70, 12)
        m.cpu.mem_write(m.table, 'A_EYE_FLASH\0'.encode('utf-16le'))
        for frame, count in [(0, 1), (0, 0), (1, 0), (0, 1)]:
            m.write_i(m.obj + 0xf8, frame)
            self.assertEqual(m.run(0xad8290, m.stop, m.obj, 0, m.owner),
                             [(m.owner, 'A_EYE_FLASH', -1)] * count)

    def test_assets(self):
        """核对 PVF 的攻击与附层声明、声音标签、数据库与重封 NPK，禁止依赖本机其它客户端。"""
        root = ROOT / 'dnf-client'
        manifest = json.loads((root / 'swordman-skill-audio.json').read_text('utf8'))
        for row in [manifest['database'], *manifest['packages']]:
            self.assertEqual(hashlib.sha256((root / row['path']).read_bytes()).hexdigest(), row['sha256'])
        pvf = Archive.open(root / 'Script.pvf')
        names = {'GHOST_BALL', 'SM_RETURN_DISK', 'WAVE_CARVING', 'WAVE_CARVING_GET', 'SM_WAVE_CARVING',
                 'WAVE_CARVING_END', 'WAVE_CARVING_LOOP', 'KILL_WAVE_LOOP', 'QUAKE_WAVE_LOOP'}
        for path, wanted in {
            'character/swordman/effect/animation/waveeye/wing1.ani': [(0, 'A_WING_CREATION'), (6, 'DRAWING_SWORD')],
            'passiveobject/character/swordman/animation/waveeye/wheelappear.ani': [(0, 'A_WHEEL_CREATION'), (2, 'A_WHEEL')],
            'passiveobject/character/swordman/animation/waveeye/finisheyelight.ani': [(0, 'A_EYE_FLASH')],
        }.items():
            cues = [(i, p['value']['value']['text']) for i, f in enumerate(parse(pvf.read(path))['frames'])
                    for p in f['parameters'] if p['tag'] == '[PLAY SOUND]']
            self.assertEqual(cues, wanted)
            names.update(tag for _, tag in cues)
        for obj, wanted in [('bead', 'BECK_HIT'), ('explosion', 'FIRE_EXPLOSION_CREATE')]:
            path = f'passiveobject/character/swordman/attackinfo/reflectguard{obj}.atk'
            self.assertIn(wanted, pvf.read(path).decode('cp949').split('[hit wav]')[1].splitlines()[1])
            names.add(wanted)
        self.assertFalse(names.difference(manifest['tags']))

    def test_runtime(self):
        """实际执行技能、两端物件与混音，确保筛选未空跑。"""
        out = subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game',
                              '-p', 'dnf-client', '--lib', '--', 'wave_eye_', 'wave_area', 'reflect_guard_bead_',
                              'asura_runtime_tests', 'asura_skill_audio', 'review_movement_owners',
                              'swordman_grand_charge', 'swordman_vane_target', 'stand_alone_wave_tests::release_and_peer'],
                             cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True, encoding='utf8').stdout
        for test in ('wave_switches_and_damage', 'wave_eye_combo', 'wave_eye_shortcuts',
                     'reflect_guard_bead_peer', 'reflect_guard_bead_monster', 'wave_spin_area',
                     'shock_wave_area', 'asura_skill_audio', 'review_movement_owners',
                     'swordman_grand_charge', 'swordman_vane_target', 'release_and_peer'):
            self.assertIn(f'::{test} ... ok', out)


if __name__ == '__main__':
    unittest.main()
