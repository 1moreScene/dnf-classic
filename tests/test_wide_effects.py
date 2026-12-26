"""离屏验证宽屏视野遮罩、屏幕层和闪屏，沿用地图测试的 GPU 读回开关。"""
import struct
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class WideEffectsTests(unittest.TestCase):
    """通过实际副本场景与绘制器检查屏幕特效。"""

    def test_original_particle_origins(self):
        """在隔离映像中执行 CNParticleFactory 的宽度分支及波动眼两处取点，截止到位置虚调用前。"""
        from reference_particle import OriginalParticle
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                                      UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI,
                                      UC_X86_REG_ESP)
        exe = OriginalParticle()
        cpu = exe.cpu
        actor, world, room, camera, emitter = (exe.manager + i * 0x1000 for i in range(5))
        exe.write(actor + 0xd4, world)
        exe.write(world + 0x114, room)
        exe.write(room + 0x40, camera)
        exe.write(actor + 0xac4, emitter, emitter, emitter)
        exe.write(camera + 0x60, 50)
        exe.write(camera + 0x6c, 75)
        exe.write(camera + 0x27c, 690, 44)
        for start, end in [(0x64c3f1, 0x64c43a), (0x64c5b7, 0x64c618)]:
            cpu.reg_write(UC_X86_REG_EBP, exe.stack)
            cpu.reg_write(UC_X86_REG_ESP, exe.stack - 0x100)
            cpu.reg_write(UC_X86_REG_ESI, actor)
            cpu.emu_start(start, end, count=150)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), end)
            point = struct.unpack('<3i', cpu.mem_read(cpu.reg_read(UC_X86_REG_ESP), 12))
            self.assertEqual(point, (345 + 320, 33 + 200, 0))
        for columns in (4, 6, 9):
            exe.write(camera + 0x218, world, world + columns * 36)
            span = exe.call(0x438b20, camera)
            self.assertEqual(span, columns * 224)
            cpu.reg_write(UC_X86_REG_EBX, span)
            cpu.reg_write(UC_X86_REG_EDI, emitter)
            cpu.mem_write(emitter, struct.pack('<f', 100.))
            exe.write(emitter + 0x10, 640)
            cpu.emu_start(0x621c27, 0x621c44, count=30)
            self.assertEqual(struct.unpack('<f', cpu.mem_read(emitter, 4))[0], 100 * (span // 640))
            cpu.emu_start(0x621c66, 0x621c69, count=2)
            self.assertEqual(exe.read(emitter + 0x10), span)
            cpu.emu_start(0x621c7f, 0x621c86, count=10)
            self.assertEqual(cpu.reg_read(UC_X86_REG_EAX), span // 2)

    def test_particles_and_shake(self):
        """核对近景 PTL 的相机取点、距离衰减、震屏顺序和终结命中。"""
        subprocess.run(
            ["cargo", "test", "--offline", "--locked", "-p", "dnf-game", "--lib",
             "--", "particle_scene::tests::", "soulbringer_blache_camera",
             "soulbringer_blache_recovery", "wave_eye_shortcuts", "--nocapture"],
            cwd=ROOT, check=True,
        )

    def test_effects(self):
        """同一套用例覆盖原画幅、桌面、移动端和保留画幅。"""
        subprocess.run(
            ["cargo", "test", "--offline", "--locked", "-p", "dnf-client", "--lib",
             "--", "dungeon::wide_effects_test::", "swordman_render_wave_eye",
             "soulbringer_ghost_step_render", "skill_cutscene_hundred", "berserker_render_hellbenter",
             "canvas::tests::vignette_replay", "berserker_render_personal_cast",
             "common_skill_dialog_windows", "town::background_test::wide_",
             "scrolling_background_pixels", "elemental_hit_raster_matches_sprite", "--nocapture"],
            cwd=ROOT, check=True,
        )


if __name__ == "__main__":
    unittest.main()
