"""本地 Citris-60 原图标分派与 Rust 离屏副本回归。"""
import os
from pathlib import Path
import subprocess
import unittest

from reference_game_windows_exe import OriginalGameWindows

ROOT = Path(__file__).resolve().parents[1]


class FairyBuffs(unittest.TestCase):
    """使用已锁定哈希的 PE32 映像作为选帧依据。"""

    def test_factory(self):
        """逐个核对七组构造调用、虚表和 +3CC，避免按函数地址顺序混淆祝福与加速。"""
        exe = OriginalGameWindows()
        for call, ctor, method in (
            (0x611D5F, 0x60E0F0, 0x636440), (0x611D99, 0x60E1A0, 0x6364F0),
            (0x611DD3, 0x60E250, 0x636590), (0x611E2C, 0x60E300, 0x636680),
            (0x611E66, 0x60E510, 0x635ED0), (0x611EA0, 0x60E460, 0x637770),
            (0x611F09, 0x60E3B0, 0x637670),
        ):
            self.assertEqual(exe.read(call) & 0xff, 0xE8)
            self.assertEqual((call + 5 + exe.read(call + 1)) & 0xffffffff, ctor)
            self.assertEqual(exe.read(ctor + 0x15) & 0xffff, 0x06C7)
            self.assertEqual(exe.read(exe.read(ctor + 0x17) + 0x3CC), method)

    def test_departure(self):
        """执行原离场通知，核对清除来源时受体、活动标志、期限和记录边界仍保留。"""
        exe = OriginalGameWindows()
        manager = exe.manager
        slots, source, target = manager + 0x100, manager + 0x200, manager + 0x300
        # HP、MP、霸体、伪装、CNChangeStatus、CNEnchantWeapon 的 +44。
        tables = [0xD1FE4C, 0xD1FEEC, 0xD1FF8C, 0xD2002C, 0xD20144, 0xD201EC]
        objects = [manager + 0x1000 + i * 0x200 for i in range(len(tables))]
        exe.write(manager + 4, slots, slots + 4 * len(tables))
        exe.write(slots, *objects)
        for obj, table in zip(objects, tables):
            self.assertEqual(exe.read(table + 0x44), 0x578DA0)
            exe.write(obj, table, target)
            exe.write(obj + 0x38, source)
            exe.write(obj + 0x40, 7000)
            exe.write(obj + 0x50, 1)
        exe.call(0x579780, manager, source)
        for obj in objects:
            self.assertEqual([exe.read(obj + offset) for offset in (4, 0x38, 0x40, 0x50)],
                             [target, 0, 7000, 1])
        slot, row = manager + 0x3000, manager + 0x4000
        exe.write(slot + 0x38, row, row + 0xEC)
        exe.write(row + 0x34, source, source)
        exe.call(exe.read(0xD25FE4 + 0x1C), slot, source)
        self.assertEqual([exe.read(row + offset) for offset in (0x34, 0x38)], [0, 0])
        self.assertEqual(exe.read(slot + 0x3C) - exe.read(slot + 0x38), 0xEC)

    def test_buffs(self):
        """执行原分支并与 Rust 逐行比较，同时验证实际房间、角色、过门、HUD 和到期。"""
        exe = OriginalGameWindows()
        rows = []
        for kind in range(-1, 51):
            for amount in (-1, 0, 1):
                frame = exe.call(0xA42BD0, exe.manager, kind, amount)
                rows.append(f"{kind} {amount} {frame}")
        for kind in range(19):
            frame = exe.call(0xA42AF0, exe.manager, kind)
            rows.append(f"{kind} {frame}")
        subprocess.run(
            ["cargo", "test", "--locked", "--offline", "-p", "dnf-client", "--lib", "breakable_fairy"],
            cwd=ROOT, check=True, env=dict(os.environ, DNF_FAIRY_FRAMES="\n".join(rows)),
        )


if __name__ == "__main__":
    unittest.main()
