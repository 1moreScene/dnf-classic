"""逐项复核同版格斗家 BUFF 指令、状态请求表、附加实参和快捷栏图标。"""
import re
import unittest

from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EDI, UC_X86_REG_EDX, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)

from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_fighter_skills_exe import dungeon_data
from reference_pvf import Archive

# 地下城原始一级整行。持续时间列随技能变化，物件 69 的寿命另读 8。
LEVEL_ONE = {
    8: [1, 7000, 75],
    20: [15000, 1400, 5],
    30: [100, 120000],
    31: [20, 120000, 20],
    36: [60000, 3, 900],
    37: [30000, 38],
    38: [60000, 1000, 23, 500, 52],
    39: [40, 30000, 10],
    40: [30, 30000, 20, 300, 3, 2],
    42: [12000, 220, 700],
    43: [10000],
    44: [10000, 400, 300, 0, 0, 0, 0, 0, 3],
    50: [18000, 2],
    69: [438],
    79: [80, 90, 100, 110, 140, 130, 120, 30000, 400, 41, 7000, 33, 20, 100, 200, 200],
    91: [1, 10000],
}


class FighterStatusAudit(unittest.TestCase):
    """只在隔离 CPU 运行本版片段。渲染、资源查找和外部对象由测试提供。"""

    def test_command_and_entry(self):
        """从 125 条列表读取命令，核对 6E9489 与 6EAB96 的原始请求次序。"""
        archive = Archive.open(ROOT / "dnf-client/Script.pvf")
        rows = re.findall(rb"(\d+)\s+\x60([^\x60]+)\x60", archive.read("skill/fighterskill.lst"))
        self.assertEqual(len(rows), 125)
        buffs = set()
        for index, path in rows:
            skill = int(index)
            filename = "skill/" + path.decode("cp949").lower()
            data = archive.read(filename)
            cmd = re.search(rb"\[command\](.*?)\[/command\]", data, re.S)
            if cmd and b"(BUFF)" in cmd[1]:
                buffs.add(skill)
                if skill in LEVEL_ONE:
                    width, values, _ = dungeon_data(archive, filename)
                    self.assertEqual(values[:width], LEVEL_ONE[skill], filename)
        self.assertEqual(buffs - {175, 176, 180}, set(LEVEL_ONE))
        exe = OriginalGameWindows()
        casting = [exe.read(0xFE800C + i * 4) for i in range(7)]
        self.assertEqual(casting, [8, 69, 15, 42, 36, 30, 31])
        self.assertEqual(exe.cpu.mem_read(0x6E9679, 2), bytes.fromhex("6A28"))
        buff = [exe.read(0xFE7FD4 + i * 4) for i in range(9)]
        self.assertEqual(buff, [20, 37, 38, 39, 43, 44, 50, 79, 91])
        self.assertEqual(buffs, (set(casting) - {15}) | set(buff) | {40, 175, 176, 180})

    def test_appendage_consumers(self):
        """分别取挂接、死亡与注销虚函数，避免把头顶特效当成 CNChangeStatus。"""
        exe = OriginalGameWindows()
        for table in (0xDCF334, 0xD201EC, 0xD2028C, 0xDCFDBC, 0xD1FDAC, 0xD468BC,
                      0xDCF5B4, 0xDCFA14, 0xDCF6F4):
            self.assertEqual(exe.read(table + 0x50), 0x578F40)
            self.assertEqual(exe.read(table + 0x40), 0x9A00B0)
        for table in (0xD20144, 0xDCFEFC):
            self.assertEqual(exe.read(table + 0x50), 0x5B5FC0)
            self.assertEqual(exe.read(table + 0x20), 0x5B6520)
        self.assertEqual(exe.read(0xD468BC + 0x20), 0x5CD240)
        self.assertEqual(exe.read(0xDCF5B4 + 0x0C), 0x5CCA90)
        self.assertEqual(exe.read(0xDCF6F4 + 0x20), 0x5CC0A0)

    def test_native_attach(self):
        """执行首个入栈到 +50 之前，再执行 57908A 的实参保存；资源查帧替身返回传入帧号。"""
        exe = OriginalGameWindows()
        cpu = exe.cpu
        actor = exe.manager
        target, table, effect = actor + 0x5000, actor + 0x6000, actor + 0x7000
        exe.write(actor + 0x2D28, target)
        exe.write(0x108C65C, table)
        exe.write(0x1298BC8, table)
        exe.write(table + 0x48, actor + 0x8000)
        exe.write(0x10, exe.stop)
        cpu.mem_write(exe.stop, bytes.fromhex("8B442408 C20800"))
        cpu.mem_write(0xBAC6E0, bytes.fromhex("C3"))
        for category in [1, 2, 3, 4, 5, 7, 8, 0xA1]:
            self.assertEqual(exe.read(0xFD63D8 + 4 * category), 1)
        # 起止地址、是否可驱散、头顶帧、分类。36 魔防子项、79 范围父子项单列。
        for start, end, dispel, icon, category in (
            (0x6F8FD6, 0x6F900E, 1, 0, 3),
            (0x6F764E, 0x6F7679, 1, 2, 1),
            (0x6F77E8, 0x6F780C, 1, 3, 2),
            (0x6F74FE, 0x6F7537, 1, 11, 4),
            (0x6F75AD, 0x6F75C1, 0, 0, 0),
            (0x6F982C, 0x6F9880, 1, 6, 5),
            (0x6F9A34, 0x6F9A56, 1, 8, 0),
            (0x6F936B, 0x6F938D, 1, 10, 7),
            (0x6F9B0E, 0x6F9B62, 1, 22, 0),
            (0x6E2B53, 0x6E2B78, 1, 23, 8),
            (0x6F9C05, 0x6F9C59, 1, 25, 0),
            (0x6DD8D3, 0x6DD8DF, 0, 0, 0),
            (0x6E21F0, 0x6E21FC, 0, 0, 0),
            (0x6F9F54, 0x6F9F85, 0, 0, 0),
            (0x6E2A4F, 0x6E2A60, 1, 0, 0xA1),
            (0x6E2ABE, 0x6E2ACF, 0, 0, 0),
            (0x6F9445, 0x6F9467, 1, 49, 0),
        ):
            with self.subTest(call=hex(end)):
                for reg in (UC_X86_REG_EAX, UC_X86_REG_EBX, UC_X86_REG_ECX,
                            UC_X86_REG_EDX, UC_X86_REG_EDI):
                    cpu.reg_write(reg, 0)
                cpu.reg_write(UC_X86_REG_ESI, actor)
                cpu.reg_write(UC_X86_REG_EBP, exe.stack)
                cpu.reg_write(UC_X86_REG_ESP, exe.stack - 0x80)
                exe.write(exe.stack + 0xC, target)
                cpu.emu_start(start, end, count=80)
                self.assertEqual(cpu.reg_read(UC_X86_REG_EIP), end)
                sp = cpu.reg_read(UC_X86_REG_ESP)
                self.assertEqual(sp, exe.stack - 0x80 - 7 * 4)
                self.assertEqual(exe.read(sp + 4), actor)
                self.assertEqual(exe.read(sp + 20), 0xFFFFFFFF)
                cpu.reg_write(UC_X86_REG_EBP, sp - 8)
                cpu.reg_write(UC_X86_REG_EDI, effect)
                cpu.emu_start(0x57908A, 0x5790A4, count=16)
                self.assertEqual(cpu.mem_read(effect + 0x52, 1)[0], dispel)
                self.assertEqual(exe.read(effect + 0x54), icon)
                self.assertEqual(exe.read(effect + 0x5C), category)

    def test_change_status_frames(self):
        """实际调用 A42BD0，校验有符号分帧，74h 跳过停顿及折颈的属性。"""
        exe = OriginalGameWindows()
        for skill, values, frames in (
            (31, [(10, 20), (30, 0), (12, 20)], [0x37, 0x74, 0x42]),
            (36, [(32, 900)], [4]),
            (37, [(10, -200), (0, 38), (30, 0)], [0x3C, 1, 0x74]),
            (39, [(15, 4), (33, -1)], [1, 0x6E]),
            (72, [(1, 10), (12, 1), (11, 1)], [2, 0x42, 0x36]),
            (75, [(34, -250)], [0x3E]),
            (81, [(19, 5)], [0x74]),
        ):
            self.assertEqual([exe.call(0xA42BD0, exe.manager, *v) for v in values], frames, skill)


if __name__ == "__main__":
    unittest.main()
