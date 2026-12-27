"""固定 EXE 独立执行次数、空中上限、伤害倍率和滑铲写入，技能查询从同版 SKL 读取。"""
import re
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP,
)

from reference_game_windows_exe import OriginalGameWindows, ROOT
from reference_gunner_melee_exe import skill_data
from reference_pvf import Archive


class GunnerAmmo(unittest.TestCase):
    """物件和技能容器使用受控内存，动作分支、取列和算术均执行原指令。"""

    @classmethod
    def setUpClass(cls):
        """每轮只读取一次原客户端档案。"""
        cls.archive = Archive.open(ROOT / "dnf-client/Script.pvf")

    def setUp(self):
        """用普通整数替代角色的容器存取接口和公共时钟边界。"""
        m = self.m = OriginalGameWindows()
        self.table, self.actor, self.buff = m.manager, m.manager + 0x1000, m.manager + 0x6000
        m.write(self.actor, self.table)
        m.write(self.buff, self.table)
        m.write(self.table + 0x68, m.stop + 0x100)
        m.cpu.mem_write(m.stop + 0x100, bytes.fromhex("b001c3"))
        for address, code in (
            (0x402180, "8b01c3"),
            (0x404540, "8b4424048b108911c20400"),
            (0x4AE350, "8b4424048b102911c20400"),
            (0xBC3B90, "b80a000000c3"),
        ):
            m.cpu.mem_write(address, bytes.fromhex(code))

    def test_arrow_terrain(self):
        """675F10 经过公共碰撞后只取第一次碰撞的位置。位置访问器由本次样本提供。"""
        m, o = self.m, self.actor
        self.assertEqual(m.read(0xD60034 + 0x288), 0x675F10)
        m.cpu.mem_write(0x4AB330, bytes.fromhex("c20c00"))
        m.write(self.table + 0x94, m.stop + 0x500)
        m.write(self.table + 0xA0, m.stop + 0x600)
        m.cpu.mem_write(m.stop + 0x500, bytes.fromhex("8b4424048b848100010000c20400"))
        m.cpu.mem_write(m.stop + 0x600, bytes.fromhex("8b8108010000c3"))
        for z, flag in [(-1, 2), (0, 2), (1, 0)]:
            m.write(o + 0x8FC, -1)
            m.write(o + 0x100, 311, 302, z)
            m.call(0x675F10, o, 0, 0, 0)
            m.write(o + 0x100, 321, 315, -z)
            m.call(0x675F10, o, 0, 0, 0)
            self.assertEqual(m.read(o + 0x8FC), flag)
            self.assertEqual([m.read(o + 0x904 + 4 * i) for i in range(3)], [311, 302, z & 0xffffffff])

    def test_arrow_lifetime(self):
        """6791F8 从模拟 PTL 时钟读寿命和经过时间，在原指令选中对应绘制分支后停止。"""
        m, o, timer = self.m, self.actor, self.buff
        self.assertEqual(m.read(0xD60034 + 0x168), 0x6791A0)
        m.write(o + 0xC8, o + 0x200)
        m.write(o + 0x278, timer)
        m.write(self.table + 0x10, m.stop + 0x500)
        m.write(self.table + 0x2C, m.stop + 0x600)
        m.cpu.mem_write(m.stop + 0x500, bytes.fromhex("8d8100010000c3"))
        m.cpu.mem_write(m.stop + 0x600, bytes.fromhex("8b8108010000c3"))
        branches = []

        def stop_branch(cpu, address, size, user):
            """观察通用碰撞、弩箭、跳过绘制或到期路径，不执行图形分配器。"""
            if address in (0x679313, 0x67924B, 0x6793DC, 0x679415):
                branches.append(address)
                cpu.emu_stop()

        m.cpu.hook_add(UC_HOOK_CODE, stop_branch)
        m.write(timer + 0x159, 450)
        for kind, branch in enumerate([0x679313, 0x679313, 0x679313, 0x6793DC, 0x67924B]):
            m.write(o + 0x880, kind)
            for t in (449, 450, 451):
                m.write(timer + 0x108, t)
                m.cpu.reg_write(UC_X86_REG_ESI, o)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
                branches.clear()
                m.cpu.emu_start(0x6791F8, m.stop, count=100)
                self.assertEqual(branches, [branch if t < 450 else 0x679415])

    def test_remaining_bullets(self):
        """5D1630 逐发消耗，6FD910 归零立即不再提供参数，图标仍留满退出时间。"""
        m = self.m
        _, rows, static = skill_data(self.archive, "skill/gunner/silverbullet.skl")
        self.assertEqual(static, [0, 900])
        self.assertEqual(rows[:3], [20, 36, 9])
        self.assertEqual(m.read(0xDD5824 + 0xA8), 0x5D1630)
        m.write(self.table + 0xAC, m.read(0xDD5824 + 0xAC))
        m.write(self.actor + 0x34C4, self.buff)
        m.write(self.buff + 0x88, rows[0])
        for n in reversed(range(rows[0])):
            self.assertEqual(m.call(0x6FD910, self.actor), self.buff)
            self.assertEqual(m.call(0x5D1630, self.buff) & 255, 1)
            self.assertEqual(m.read(self.buff + 0x88), n)
            self.assertEqual(m.read(self.buff + 0x40), 0 if n else 1210)
        self.assertEqual(m.call(0x6FD910, self.actor), 0)
        self.assertEqual(m.call(0x5D1630, self.buff) & 255, 0)

    def test_weapon_and_slide(self):
        """6FF160 与 7178A0 按角色子类型和技能等级读列，未生效不得覆盖原始值。"""
        m = self.m
        tables = {
            33: skill_data(self.archive, "skill/gunner/stayonjumpshoot.skl"),
            37: skill_data(self.archive, "skill/gunner/highanglesliding.skl"),
        }
        for offset, stub, code in (
            (0x6A0, 0x200, "8b442404c20400"),
            (0x670, 0x300, "b801000000c20400"),
            (0x644, 0x400, "c3"),
        ):
            m.write(self.table + offset, m.stop + stub)
            m.cpu.mem_write(m.stop + stub, bytes.fromhex(code))
        m.cpu.mem_write(0x562690, bytes.fromhex("c22000"))

        def query(cpu, address, size, user):
            """外部只回答枪械子类型和 562690 请求的实际修正前原表值。"""
            if address == m.stop + 0x400:
                cpu.reg_write(UC_X86_REG_EAX, kind)
            elif address == 0x562690:
                skill = cpu.reg_read(UC_X86_REG_EAX)
                column = m.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
                cpu.reg_write(UC_X86_REG_EAX, tables[skill][1][column])

        m.cpu.hook_add(UC_HOOK_CODE, query)
        rows = self.archive.read("etc/gunnerdefaultguninfo.etc").split(b"[sub type]")[1:]
        self.assertEqual(len(rows), 5)
        for active in (False, True):
            m.write(self.actor + 0x3498, self.buff if active else 0)
            m.write(self.actor + 0x34BC, self.buff if active else 0)
            for kind, extra in enumerate([4, 6, 3, 2, 7]):
                numbers = rows[kind].split(b"[integer]")[1].split(b"[/integer]")[0]
                for base in (int(numbers.split()[1]), 9):
                    m.write(self.actor + 0x3354, base)
                    self.assertEqual(m.call(0x6FF160, self.actor), base + extra * active)
            m.write(self.actor + 0x32C, 17)
            m.cpu.reg_write(UC_X86_REG_ESI, self.actor)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack + 512)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.emu_start(0x7178A0, 0x7178F2, count=500)
            self.assertEqual(m.read(self.actor + 0x32C), 350 if active else 17)

    def test_air_shot(self):
        """只运行到 677B5F 的有符号结果，观察有无跳射增益时对原攻击的乘算顺序。"""
        from unicorn.x86_const import UC_X86_REG_EDX
        m = self.m
        _, values, _ = skill_data(self.archive, "skill/gunner/stayonjumpshoot.skl")
        m.write(self.actor + 0x3498, self.buff)
        m.write(self.actor + 0x349C, values[1])
        bullet = m.manager + 0x8000
        m.write(bullet + 0x87C, 2)
        for original, result in [(0, 5), (30, 36), (-64, -63), (200, 215)]:
            m.write(bullet + 0x244, original)
            m.cpu.reg_write(UC_X86_REG_ESI, bullet)
            m.cpu.reg_write(UC_X86_REG_EDI, self.actor)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.emu_start(0x677B1D, 0x677B5F, count=500)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EDX), result & 0xffffffff)


class GunnerWeaponTables(unittest.TestCase):
    """按男枪手脚本路径审计全部 EQU、ETC 和三种方向的对象发射器。"""

    def test_weapon_data(self):
        """防止新增装备的字符串覆盖、不同轴或同类换装的贯穿覆盖被忽略。"""
        archive = Archive.open(ROOT / "dnf-client/Script.pvf")
        rows = archive.read("etc/gunnerdefaultguninfo.etc").split(b"[sub type]")[1:]
        self.assertEqual(len(rows), 5)
        folders = ["revolver", "automatic", "musket", "hcannon", "bowgun"]
        sizes = [0] * len(rows)
        overrides = set()
        for path in archive.by_path:
            if not path.startswith("equipment/character/gunner/weapon/") or not path.endswith(".equ"):
                continue
            raw = archive.read(path)
            kind = folders.index(path.split("/")[-2])
            self.assertEqual(int(raw.split(b"[sub type]")[1].split()[0]), kind, path)
            sizes[kind] += 1
            self.assertNotIn(b"[string data]", raw, path)
            if b"[int data]" in raw:
                values = raw.split(b"[int data]")[1].split(b"[/int data]")[0]
                numbers = tuple(map(int, values.split()))
                self.assertEqual(len(numbers), 10)
                overrides.add(numbers)
        self.assertEqual(sizes, [149, 144, 138, 144, 143])
        self.assertEqual(len(overrides), 15)
        for kind, row in enumerate(rows):
            paths = re.findall(rb"`([^`]+\.ptl)`", row)
            self.assertEqual(len(paths), 3)
            for mode, path in enumerate(paths):
                ptl = archive.read(path.decode().lower())
                self.assertEqual(ptl.count(b"[object]"), 1)
                self.assertEqual(int(ptl.split(b"[object]")[1].split()[1]), 22001 + kind * 3 + mode)
                self.assertEqual(b"[x axis]" in ptl, kind != 3)
                lifetime = [500, 400, 550, (300, 300, 350)[mode], 450][kind]
                self.assertEqual(int(ptl.split(b"[life time]")[1].split()[0]), lifetime)


if __name__ == "__main__":
    unittest.main()
