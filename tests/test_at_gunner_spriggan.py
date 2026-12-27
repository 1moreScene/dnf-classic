"""以 Citris-60 本地角色、技能资料和原 x86 片段分别检查钉刺射与踏射。"""
import re
import struct
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EDI, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_gunner_melee_exe import skill_data
from reference_pvf import Archive


class Spriggan(unittest.TestCase):
    """仅读取本地映像，替换外部容器、虚函数和计时器并保留动作分派与算术指令。"""

    @classmethod
    def setUpClass(cls):
        """动作资源和数值来自同一份 Script.pvf。"""
        pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
        cls.width, cls.levels, cls.static = skill_data(pvf, "skill/atgunner/punisher.skl")
        sd = pvf.read("data/skill/gunner.sd").decode("cp949")
        cls.params = {key: int(value) for key, value in re.findall(r"`(ts [^`]+)`\s*(-?\d+)", sd)}
        cls.motions = [pvf.read("character/gunner/atanimation/" + p + ".ani")
                       for p in ("trytread", "treadshoot")]

    def setUp(self):
        """虚调用由槽号区分，真实跳转与寄存器传参交由 CPU 执行。"""
        m = self.m = OriginalGameWindows()
        self.table, self.actor, self.motion, self.victim, self.trodden, self.bullet = (
            m.manager + x for x in (0, 0x1000, 0x6000, 0x7000, 0x8000, 0x9000))
        self.bp = m.stack + 2048
        self.calls = []
        self.right, self.dead, self.free = True, False, True
        self.position = [300, 200, 40]
        for obj in (self.actor, self.victim, self.bullet):
            m.write(obj, self.table)
        m.write(self.actor + 0xD8, self.motion)
        m.write(self.actor + 0x2414, 1)
        m.write(self.actor + 0x3554, self.victim)
        m.write(self.trodden + 0x70, self.actor)
        for slot, count in ((0x84, 3), (0x98, 0), (0x9C, 0), (0xA0, 0), (0xB8, 3),
                            (0xCC, 0), (0x100, 0), (0x1DC, 1), (0x2CC, 13), (0x3B0, 1), (0x400, 0),
                            (0x4B0, 6), (0x4C4, 3), (0x670, 2), (0x6A0, 1)):
            target = m.stop + slot
            m.write(self.table + slot, target)
            m.cpu.mem_write(target, struct.pack("<BH", 0xC2, count * 4))
        for pc, arg_count in ((0x405FB0, 1), (0x562570, 2), (0x562760, 6),
                              (0x4D9B00, 4), (0x9292F0, 1), (0xAD6F00, 1),
                              (0x522130, 2), (0x522C00, 2), (0x4C9380, 2), (0x5221C0, 2),
                              (0x521A60, 1), (0xADAF80, 1), (0x4C9620, 1)):
            m.cpu.mem_write(pc, struct.pack("<BH", 0xC2, arg_count * 4))
        for pc, code in ((0x402180, "8b01c3"), (0x404540, "8b4424048b108911c20400"),
                         (0x40FF90, "8b4424048b100111c20400")):
            m.cpu.mem_write(pc, bytes.fromhex(code))
        m.cpu.hook_add(UC_HOOK_CODE, self.record)

    def record(self, cpu, pc, size, data):
        """返回该样本的 SD、技能列、位置以及动画时钟，记录真正传出的运动参数。"""
        m = self.m
        if pc in (0x721CC6, 0x721BE6, 0x721D1C):
            cpu.emu_stop()
            return
        slot = pc - m.stop
        if not (0 <= slot < 0x700 or pc in (0x9292F0, 0x562570, 0x562760, 0x4D9B00,
                0xAD6F00, 0x522130, 0x522C00, 0x4C9380, 0x5221C0, 0x521A60, 0x4C9620)):
            return
        sp = cpu.reg_read(UC_X86_REG_ESP)
        arg = [m.read(sp + 4 * i) for i in range(1, 7)]
        self.calls.append((slot if slot >= 0 else pc, arg))
        value = None
        if slot in (0x98, 0x9C, 0xA0):
            value = self.position[(slot - 0x98) // 4]
        elif slot in (0xB8, 0xCC, 0x400):
            value = int({0xB8: self.free, 0xCC: self.right, 0x400: self.dead}[slot])
        elif slot in (0x100, 0x3B0):
            value = self.motion
        elif pc == 0x9292F0:
            text = bytes(cpu.mem_read(arg[0], 64)).decode("utf-16le", errors="ignore").split("\0")[0]
            value = self.params[text]
        elif pc == 0xAD6F00:
            value = (0, 80, 9000, 9125)[arg[0]]
        elif pc in (0x562760, 0x4D9B00):
            value = self.levels[arg[0]]
        elif pc == 0x562570:
            value = self.static[arg[0]]
        if value is not None:
            cpu.reg_write(UC_X86_REG_EAX, value & 0xFFFFFFFF)

    def execute(self, start, stop, actor=None, edi=0, eax=0):
        """执行指定原地址区间，限制指令数并检查退出位置。"""
        m = self.m
        self.calls.clear()
        for register, value in ((UC_X86_REG_EAX, eax), (UC_X86_REG_EBX, 0),
                                (UC_X86_REG_EDI, edi), (UC_X86_REG_ESI, actor or self.actor),
                                (UC_X86_REG_ECX, self.actor), (UC_X86_REG_EBP, self.bp),
                                (UC_X86_REG_ESP, m.stack)):
            m.cpu.reg_write(register, value)
        m.cpu.emu_start(start, stop, count=500)
        pc = m.cpu.reg_read(UC_X86_REG_EIP)
        self.assertIn(pc, (stop, 0x721CC6, 0x721BE6, 0x721D1C))
        return pc

    def args(self, address, width):
        """按原函数参数宽度截取调用记录。"""
        return [arg[:width] for pc, arg in self.calls if pc == address]

    def test_movement(self):
        """执行滑行、后跳与逐发反冲的原加速度、截止时间及方向选择。"""
        self.assertEqual([struct.unpack_from("<H", b)[0] for b in self.motions], [4, 6])
        self.assertIn(b"FG_SPGUN_SLIDING", self.motions[0])
        self.assertIn(b"R_FG_SPGUN", self.motions[1])
        for self.right in (False, True):
            self.execute(0x70DBF2, 0x70DC9A)
            self.assertEqual(self.args(0x4B0, 6), [[0, 500, 500, 0, -1500 & 0xFFFFFFFF, 1],
                                                  [1, 0, 0, 0, 0, 0]])
            self.assertEqual(self.args(0x4C4, 3), [[int(self.right), 4, 0]])
            self.execute(0x71CCD4, 0x71CD62)
            self.assertEqual(self.args(0x4B0, 6), [[0, 250, 250, 0, -3125 & 0xFFFFFFFF, 1]])
            self.assertEqual(self.args(0x4C4, 3), [[int(not self.right), 4, 0]])
            self.assertEqual(self.args(0x521A60, 1), [[2]])
            for self.free in (False, True):
                self.execute(0x70E400, 0x70E576)
                x = 303 if self.right else 297
                self.assertEqual(self.args(0xB8, 3), [[x, 200, 0]])
                self.assertEqual(self.args(0x84, 3), [[x, 200, 37]] if self.free else [])
                self.assertEqual(self.args(0x4B0, 6), [[0, 250, 250, 0, -2000 & 0xFFFFFFFF, 0]])
                self.assertEqual(self.args(0x5221C0, 2), [[0, 125], [2, 125]])
        self.execute(0x70E5F4, 0x70E659)
        self.assertEqual(self.args(0x4C9620, 1), [[4]])
        self.assertEqual(self.args(0x4C9380, 2), [[0, -1500 & 0xFFFFFFFF]])

    def test_slide_rate(self):
        """在原公共方向和物理写入调用中核对滑行沿用进招前倍率，后续同向请求不重启减速。"""
        m, actor = self.m, self.actor
        m.cpu.mem_write(0x4A8E70, bytes.fromhex("b001c3"))
        m.write(self.table + 0x434, m.stop + 0x434)
        m.cpu.mem_write(m.stop + 0x434, bytes.fromhex("31c0c20400"))
        m.write(self.table + 0x4C0, 0x4C8C80)
        m.write(actor + 0x1E88, self.params["ts x velocity"])
        m.write(actor + 0x1EA8, self.params["ts x accel"])
        m.write(actor + 0x1EB8, 1)
        for direction in (0, 1):
            self.calls.clear()
            m.write(actor + 0x1EBC, 4, 4)
            m.write(actor + 0x1ECC, 850)
            m.call(0x4C8DE0, actor, direction, 4, 0)
            m.write(actor + 0x1ECC, 1000)
            m.call(0x4C8DE0, actor, direction, 4, 0)
            speed = [struct.unpack("<f", struct.pack("<I", v))[0]
                     for axis, v in self.args(0x522130, 2) if axis == 0]
            accel = [v for axis, v in self.args(0x522C00, 2) if axis == 0]
            self.assertEqual(speed, [425.0 if direction else -425.0])
            self.assertEqual(accel, [(-1275 if direction else 1275) & 0xFFFFFFFF])

    def test_target_and_attack(self):
        """执行受体快照、指定接触坐标及百分比加固定伤害的原算术。"""
        m = self.m
        self.assertEqual((self.width, self.levels[:3], self.static), (3, [80, 396, 16], [5, 500]))
        for self.right in (False, True):
            self.position = [300, 200, 0]
            self.execute(0x5D46D4, 0x5D4746, self.trodden)
            self.position = [m.read(self.trodden + off) for off in (0x7C, 0x80, 0x84)]
            self.assertEqual(self.position, [360 if self.right else 240, 201, 0])
            self.execute(0x67839F, 0x678444, self.bullet, self.actor)
            contact = [struct.unpack("<f", m.cpu.mem_read(self.bp - off, 4))[0]
                       for off in (0x70, 0x68, 0x60)]
            self.assertEqual(contact, [370 if self.right else 230, 201, 16])
        m.write(self.bullet + 0x888, 6, 1)
        for bonus in (0, 20):
            m.write(self.bullet + 0x244, bonus)
            self.execute(0x67790B, 0x677A6A, self.bullet, self.actor, 6)
            self.assertEqual(m.read(self.bullet + 0x244), (bonus - 20) & 0xFFFFFFFF)
            fixed = struct.unpack("<f", m.cpu.mem_read(self.bullet + 0x234, 4))[0]
            self.assertEqual(fixed, 1600 // (80 + bonus))

    def test_phase(self):
        """分性别执行起踩、发射、次数耗尽和落地判断，包含目标消失及死亡。"""
        m = self.m
        for female, shock, first, shot, next_frame in ((1, 0, 1, 2, 3), (0, 3, 8, 9, 12)):
            m.write(self.actor + 0x2414, female)
            self.execute(0x676626, 0x676647 if female else 0x67665F, self.bullet, eax=self.actor)
            self.assertAlmostEqual(struct.unpack("<f", m.cpu.mem_read(self.bullet + 0x8A0, 4))[0],
                                   -0.785 if female else -1.04)
            self.execute(0x70E10B, 0x70E127)
            self.assertEqual(self.args(0x4C9620, 1), [[shot]])
            for frame in (shock - 1, shock, first - 1, first):
                m.write(self.actor + 0x3570, 0)
                m.write(self.motion + 0xF8, frame)
                pc = self.execute(0x721B18, 0x721D4B)
                self.assertEqual(m.read(self.actor + 0x3570), int(frame >= shock))
                if frame >= shock:
                    self.assertEqual(self.args(0x2CC, 5), [[22207, 396, 0, 0, 0 if female else 60]])
                    self.execute(0x721B18, 0x721D4B)
                    self.assertFalse(self.args(0x2CC, 1))
                self.assertEqual(pc == 0x721BE6, frame >= first)
            for frame in (next_frame - 1, next_frame):
                m.write(self.motion + 0xF8, frame)
                for self.dead, victim in ((False, self.victim), (False, 0), (True, self.victim)):
                    m.write(self.actor + 0x3554, victim)
                    for count in (4, 5):
                        m.write(self.actor + 0x3424, count)
                        pc = self.execute(0x721C3C, 0x721D4B, eax=1)
                        self.assertEqual(pc == 0x721CC6, frame == next_frame)
                        if pc == 0x721CC6:
                            self.assertEqual(m.read(self.bp - 16),
                                             1 if victim and not self.dead and count < 5 else 2)
        m.write(self.actor + 0x2414, 1)
        for z in (1, 0, -1):
            self.position[2] = z
            self.assertEqual(self.execute(0x721D04, 0x721D4B) == 0x721D1C, z <= 0)


if __name__ == "__main__":
    unittest.main()
