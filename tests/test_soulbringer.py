"""以本地原版分支、NPK 清单、真实快捷栏、双端物件和地图离屏渲染验证鬼泣技能。"""
import json
from pathlib import Path
import struct
import subprocess
import sys
import unittest

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_EDI,
                               UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
from reference_physics_exe import OriginalPhysics

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from swordman_evidence import EXE_HASH, load_pe, sha


class Soulbringer(unittest.TestCase):
    """只使用本机同一版本的客户端资料，角色和背包由测试进程独立创建。"""

    def test_ghost_step_slash_gate(self):
        """执行 78E3F9 的真实分支，只替换附加对象的有效性查询，至 78E423 取得开关。"""
        m = OriginalPhysics()
        cpu = m.cpu
        m.write_i(m.owner, m.owner_table)
        m.write_i(m.owner_table + 0x68, m.code + 0x400)
        cpu.mem_write(m.code + 0x400, bytes.fromhex('8b4104 c3'))
        for present in (False, True):
            for active in (0, 1):
                for phase in range(4):
                    m.write_i(m.obj + 0x3908, m.owner if present else 0)
                    m.write_i(m.obj + 0x390c, m.owner)
                    m.write_i(m.owner + 4, active)
                    m.write_i(m.owner + 0x84, phase)
                    cpu.reg_write(UC_X86_REG_EDI, 0)
                    cpu.reg_write(UC_X86_REG_ESI, m.obj)
                    cpu.reg_write(UC_X86_REG_ESP, m.vector - 0x400)
                    cpu.emu_start(0x78e3f9, 0x78e423, count=40)
                    self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x78e423)
                    self.assertEqual(cpu.reg_read(UC_X86_REG_EAX) & 255, present and active and phase == 1)

    def test_swamp_floor(self):
        """逐项对照 63BC89、63BC9F、63BD11 读取的缩放、首帧延时和锚点偏移。"""
        raw, _, _, offset = load_pe(ROOT / 'raw-exe/DNF.exe')
        self.assertEqual(sha(raw), EXE_HASH)
        self.assertEqual(raw[offset(0xdba104):offset(0xdba128)],
                         struct.pack('<9f', 1.5, 1.2, .85, 1.05, 1.2, 1.05, 1.05, .85, 1.2))
        self.assertEqual(struct.unpack_from('<9i', raw, offset(0xdba128)),
                         (0, 540, 810, 580, 830, 560, 850, 520, 840))
        self.assertEqual(struct.unpack_from('<18i', raw, offset(0xdba150)),
                         (0, 0, 186, -54, 339, 3, 214, 64, -7, 76, -202, 64, -303, 10, -243, -63, -67, -84))

    def test_blache_splash_origins(self):
        """只替换坐标和方向读取，执行两段 PTL 的定位分支至 +28，比较实际入栈 XYZ。"""
        m = OriginalPhysics()
        m.write_i(m.obj, m.table)
        m.write_i(m.obj + 0x8a0, m.owner)
        m.write_i(m.owner, m.owner_table)
        for right in (0, 1):
            for i, (slot, result) in enumerate(((0xcc, right), (0x98, 500), (0x9c, 200), (0xa0, 31))):
                address = m.code + 0x400 + right * 0x100 + i * 16
                m.write_i(m.table + slot, address)
                m.cpu.mem_write(address, b'\xb8' + struct.pack('<I', result) + b'\xc3')
            for start, stop, dx in [(0x63b4b2, 0x63b50f, -150), (0x63b67f, 0x63b6dc, 150)]:
                m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
                m.cpu.reg_write(UC_X86_REG_ESP, m.vector)
                m.cpu.emu_start(start, stop, count=80)
                self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), stop)
                self.assertEqual(struct.unpack('<3i', m.cpu.mem_read(m.cpu.reg_read(UC_X86_REG_ESP), 12)),
                                 (500 + (dx if right else -dx), 201, 231))

    def test_blache_kill_message(self):
        """执行 63A13B 与原 4F2E70 至发送前，只提供目标坐标、身高和消息缓冲区。"""
        m = OriginalPhysics()
        m.write_i(m.obj, m.table)
        m.cpu.mem_write(0xfc5cac, struct.pack('<3I', 6, m.owner, 0))
        for i, (slot, value) in enumerate(((0x98, -10), (0x9c, 199), (0xa0, 20), (0xf0, 101))):
            stub = m.code + 0x400 + i * 16
            m.write_i(m.table + slot, stub)
            m.cpu.mem_write(stub, bytes.fromhex('b8') + struct.pack('<i', value) + bytes.fromhex('c3'))
        m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
        m.cpu.reg_write(UC_X86_REG_ESP, m.vector)
        m.cpu.emu_start(0x63a13b, 0x63a1a3, count=200)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EIP), 0x63a1a3)
        self.assertEqual(struct.unpack('<4I', m.cpu.mem_read(m.cpu.reg_read(UC_X86_REG_ESP), 16)),
                         (87, m.owner, 6, 1))
        self.assertEqual(struct.unpack('<3h', m.cpu.mem_read(m.owner, 6)), (-10, 200, 70))

    def test_blache_reward_icon(self):
        """执行 783D00、5B5FDB 和 57908A 的原始传参与图像分支，跳过实际安装和属性分发。"""
        m = OriginalPhysics()
        cpu = m.cpu
        m.write_i(m.obj, 0xd20144)
        self.assertEqual(m.read_i(0xd20144 + 0x50), 0x5b5fc0)
        self.assertEqual(m.read_i(0xd20144 + 0x8c), 0x579160)
        cpu.reg_write(UC_X86_REG_EAX, m.obj)
        cpu.reg_write(UC_X86_REG_ESI, m.owner)
        cpu.reg_write(UC_X86_REG_ESP, m.vector)
        cpu.reg_write(UC_X86_REG_EBP, m.vector + 0x180)
        cpu.emu_start(0x783d00, 0x783d17, count=24)
        top = cpu.reg_read(UC_X86_REG_ESP)
        args = struct.unpack('<7i', cpu.mem_read(top, 28))
        self.assertEqual(args, (m.owner, m.owner, 0, 0, 0, -1, 0))
        cpu.reg_write(UC_X86_REG_EBP, top - 8)
        cpu.reg_write(UC_X86_REG_ESP, top - 0x80)
        cpu.emu_start(0x5b5fdb, 0x5b6000, count=36)
        top = cpu.reg_read(UC_X86_REG_ESP)
        self.assertEqual(struct.unpack('<7i', cpu.mem_read(top, 28)), args)
        cpu.reg_write(UC_X86_REG_EDI, m.obj)
        cpu.reg_write(UC_X86_REG_EBP, top - 8)
        cpu.reg_write(UC_X86_REG_ESP, top - 0x80)
        m.write_i(m.obj + 0x54, -1)
        cpu.emu_start(0x57908a, 0x5790b1, count=14)
        self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x5790b1)
        self.assertEqual(m.read_i(m.obj + 0x54), 0)

    def test_tombstone_armor(self):
        """只替换字段读取包装，执行原版施法阶段分派、霸体设置及无主体时的退出分支。"""
        m = OriginalPhysics()
        cpu = m.cpu
        m.write_i(m.obj, m.table)
        m.write_i(m.table + 0x2fc, 0x4f8d60)
        cpu.mem_write(0x402180, bytes.fromhex('8b01 c3'))
        for skill, phase, enabled in [(44, 0, 0), (44, 1, 1), (44, 2, 0), (74, 0, 0), (32, 0, 1)]:
            cpu.mem_write(m.obj + 0x49e, bytes(6))
            m.write_i(m.obj + 0x2cfc, skill)
            m.write_i(m.obj + 0x2cf0, phase)
            cpu.reg_write(UC_X86_REG_ESI, m.obj)
            cpu.reg_write(UC_X86_REG_EDI, 0)
            cpu.reg_write(UC_X86_REG_ESP, m.vector)
            cpu.emu_start(0x78873b, 0x78c221, count=80)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x78c221)
            self.assertEqual((cpu.mem_read(m.obj + 0x49e, 1)[0], m.read_i(m.obj + 0x4a0)), (enabled, enabled))
            if skill == 44 and enabled:
                cpu.reg_write(UC_X86_REG_EBX, m.obj + 0x2cfc)
                cpu.emu_start(0x7932a4, 0x793e16, count=80)
                self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), 0x793e16)
                self.assertEqual(cpu.mem_read(m.obj + 0x49e, 6), bytes(6))

    def test_assets(self):
        """重算小包散列，并确保新增音效标签均解析到了原始声明和样本。"""
        root = ROOT / 'dnf-client'
        manifest = json.loads((root / 'ghost-resources.json').read_bytes())
        self.assertEqual(manifest['exe_sha256'], EXE_HASH)
        self.assertTrue(manifest['packages'])
        for pack in manifest['packages']:
            self.assertEqual(sha((root / pack['output']).read_bytes()), pack['sha256'])
        audio = json.loads((root / 'swordman-skill-audio.json').read_bytes())
        cues = {'SM_KEIGA', 'KEIGA_SUMMON', 'KEIGA_SHIELD_SUMMON', 'SM_GHOSTSTEP', 'KEIGA_IN', 'KEIGA_OUT',
                'KEIGA_ATK', 'SM_RASA', 'SM_STONE_SHOWER', 'GHOSTSLASH_CHARGE_END', 'GHOSTSLASH_CRY', 'FLENSE_GET', 'KALA_THROW',
                'SM_KALRA_ATK', 'SM_KALRA_FIN', 'KALA_ATK_3', 'S_SWAMP_CREATION', 'S_SWAMP', 'S_LAND', 'GHOST_DRIVE_HIT', 'BUFF_MOONCURTAIN', 'SM_MOON_CURTAIN'}
        self.assertLessEqual(cues, set(audio['tags']))
        self.assertFalse(cues.intersection(audio['missing_roots']))

    def test_runtime(self):
        """验证真实测试名，防止筛选失效造成空跑。"""
        tests = ['soulbringer_saved_slots', 'soulbringer_hard_attack', 'soulbringer_casts', 'soulbringer_slash_damage', 'soulbringer_followups',
                 'soulbringer_blache_recovery', 'soulbringer_blache_kill', 'soulbringer_blache_camera',
                 'soulbringer_fields_128_targets', 'ghost_field_performance', 'ghost_revision_render',
                 'ghost_revision_charge', 'ghost_revision_kalla_finish', 'ghost_revision_pickup',
                 'ghost_revision_tombstone', 'ghost_revision_tombstone_armor', 'ghost_revision_passive_refresh', 'ghost_revision_moonlight_cancel',
                 'soulbringer_particles_follow_character', 'soulbringer_render_skills']
        result = subprocess.run(['cargo', 'test', '--offline', '--locked', '-p', 'dnf-game',
                                 '-p', 'dnf-client', '--lib', '--', 'soulbringer_', 'ghost_revision_',
                                 'ghost_field_performance', '--test-threads=2'],
                                cwd=ROOT, stdout=subprocess.PIPE, text=True, encoding='utf8')
        self.assertEqual(result.returncode, 0, result.stdout)
        for name in tests:
            self.assertIn(name + ' ... ok', result.stdout)


if __name__ == '__main__':
    unittest.main()
