"""在同版映像复核三种命中图片的模板，再走 Rust 双向结算与洛兰离屏渲染。"""
import hashlib
import struct
import subprocess
import sys
import unittest
from pathlib import Path

from unicorn import Uc, UC_ARCH_X86, UC_MODE_32
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBX, UC_X86_REG_ESI

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from exe_disasm import load_pe
from npk_img_probe import EXE_HASH


class HitLabels(unittest.TestCase):
    """固定映像的图片、位移、时钟和客户端落点。"""

    def test_templates(self):
        """执行 54BDA0 三处取图返回后的指令，包含奇数画布宽度的截断。"""
        raw, _, _, off = load_pe(ROOT / "raw-exe/DNF.exe")
        self.assertEqual(hashlib.sha256(raw).hexdigest(), EXE_HASH)
        cpu = Uc(UC_ARCH_X86, UC_MODE_32)
        for page in (0x54B000, 0x10A2000, 0x200000):
            cpu.mem_map(page, 4096)
        cpu.mem_write(0x54B000, raw[off(0x54B000):off(0x54C000)])
        cpu.reg_write(UC_X86_REG_EBX, 0)
        cpu.reg_write(UC_X86_REG_ESI, 0x200000)
        for event, (push, start, end, frame, width) in enumerate([
            (0x54BDBE, 0x54BDCE, 0x54BE16, 87, 78),
            (0x54BE7F, 0x54BE8F, 0x54BEDB, 86, 113),
            (0x54BF50, 0x54BF60, 0x54BFAC, 85, 72),
        ]):
            self.assertEqual(raw[off(push):off(push) + 2], bytes([0x6A, frame]))
            cpu.reg_write(UC_X86_REG_EAX, 0x200000)
            cpu.mem_write(0x20001C, struct.pack("<H", width))
            cpu.emu_start(start, end, count=40)
            self.assertEqual(struct.unpack("<I", cpu.mem_read(0x200750, 4))[0], event)
            self.assertEqual(struct.unpack("<3I", cpu.mem_read(0x10A2E88 + event * 12, 12)),
                             (200, 500, 200))
            self.assertEqual(struct.unpack("<3I", cpu.mem_read(0x10A2EE8 + event * 12, 12)),
                             (width + width // 2, 0, width))

    def test_runtime(self):
        """同时回归 STUCK、暴击和致死追加段，避免新提示改变原伤害或命中消费。"""
        subprocess.run(["cargo", "test", "-p", "dnf-game", "-p", "dnf-client", "--lib", "--",
                        "hit_labels", "atk_hit_consumption", "stuck_hit_layers", "damage_number"],
                       cwd=ROOT, check=True)


if __name__ == "__main__":
    unittest.main()
