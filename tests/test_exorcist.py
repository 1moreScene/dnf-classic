"""同版驱魔师技能、武器虚表和物件工厂的离线对照。原脚本和角色执行分别验证。"""
import os
import struct
import unittest

from unicorn.x86_const import UC_X86_REG_EBP
from reference_game_windows_exe import OriginalGameWindows
from priest_learning import purchase, source, rows


IDS = (5, 12, 38, 39, 40, 41, 47, 48, 49, 50, 66, 67, 68, 69, 70, 71, 72, 82, 83, 85,
       88, 89, 92, 93, 94, 95, 96, 100, 101, 102)


class Exorcist(unittest.TestCase):
    """不依赖已启动的客户端，未执行的调用不作为实机验收。"""

    def test_awaken_and_prerequisites(self):
        """原 LST、CHR、SKL、技能导师和中文名字按编号关联，逐个检查六十级可达等级和前置。"""
        gifts, skills = source()
        doc = {int(parts[1]): parts for line in rows() if (parts := line.split('|'))[1].isdigit()}
        self.assertEqual(len(set(IDS)), 30)
        self.assertEqual([i for i in IDS if i in gifts[3]], [67, 68, 92, 96])
        self.assertEqual(gifts[0x13][89], 1)
        self.assertNotIn(89, gifts[3])
        for key in IDS:
            with self.subTest(key=key):
                skill = skills[key]
                self.assertEqual(doc[key][2], skill['name'])
                cap, start, end, total = purchase(0x13, key)
                self.assertGreater(end, 0)
                self.assertGreaterEqual(end, start)
                if end > start:
                    self.assertTrue(skill['teachers'])
                    self.assertGreater(total, 0)
                    self.assertLessEqual(end, cap)
                    self.assertLessEqual(skill['need'] + (end - 1) * skill['step'], 60)
                for parent, level in skill['pre']:
                    self.assertGreaterEqual(purchase(0x13, parent)[2], level)
        for key in (89, 93):
            self.assertEqual(purchase(3, key)[2], 0)
            self.assertGreater(purchase(0x13, key)[2], 0)
        self.assertEqual([purchase(profile, 65)[2] for profile in (0, 1, 2, 3, 0x11, 0x12, 0x13)], [0]*7)

    def test_original_weapon_offsets(self):
        """执行 756EF0、756F00、756F10，让 +644 在同一对象三次查询中取当前实际武器。"""
        exe = OriginalGameWindows()
        obj, table, accessor = exe.manager, exe.manager + 0x200, exe.manager + 0x2000
        exe.write(obj, table)
        exe.write(table + 0x644, accessor)
        exe.cpu.mem_write(accessor, bytes.fromhex("8b 41 04 c3"))
        # 每行先更换虚表的返回值，主体和常量保持映像原样。
        for weapon, expected in enumerate(((133, 88, 55), (125, 68, 50), (170, 104, 29),
                                            (186, 124, 52), (161, 102, 43))):
            exe.write(obj + 4, weapon)
            self.assertEqual(tuple(exe.call(addr, obj) for addr in (0x756EF0, 0x756F00, 0x756F10)), expected)
        self.assertEqual(struct.unpack('<5i', exe.cpu.mem_read(0xDE3BEC, 20)), (163, 151, 201, 209, 185))
        exe.cpu.reg_write(UC_X86_REG_EBP, exe.stack)
        for start, end, targets in ((0x76D1A3, 0x76D1C6, (.86, .76, .95, 1.02, 1.)),
                                    (0x773416, 0x773439, (.95, .80, 1., 1.1, 1.05))):
            exe.cpu.emu_start(start, end, count=6)
            self.assertEqual(bytes(exe.cpu.mem_read(exe.stack - 0x64, 20)), struct.pack('<5f', *targets))
        exe.cpu.emu_start(0x7739F7, 0x773A3D, count=11)
        self.assertEqual(struct.unpack('<10i', exe.cpu.mem_read(exe.stack - 0x78, 40)),
                         (40, -71, 23, -60, 52, -54, 77, -64, 60, -73))
        self.assertEqual(bytes(exe.cpu.mem_read(0xDC98F8, 20)), struct.pack('<5f', .90, .75, .94, 1.10, 1.))

    def test_damage_type_and_weapon_sounds(self):
        """原 CHR 对应的动作帧逐个查受击类型。额外的霸体覆盖既不写回资源也不授予其他动作。"""
        from pathlib import Path
        import re
        from reference_ani import parse
        from reference_pvf import Archive
        from item_script_research import decode

        pvf = Archive.open(Path(__file__).resolve().parents[1] / "dnf-client/Script.pvf")
        motions = decode(pvf.read("character/priest/priest.chr"))[1].split("[etc motion]")[1].split("[/etc motion]")[0]
        entries = re.findall(r"\x60([^\x60]*)\x60", motions)
        for i in [1, 4, 5, 6, 23, 24, 25, *range(29, 35), 45, 46, 47, 53, 54, 56, 57, 58]:
            frames = parse(pvf.read("character/priest/" + entries[i].lower()))["frames"]
            self.assertTrue(frames)
            actual = [next((x["value"]["value"] for x in f["parameters"] if x["code"] == 13), 0)
                      for f in frames]
            self.assertEqual(set(actual), {int(i in (1, 4, 5, 6, 29, 30, 31, 58))}, entries[i])
        exe = OriginalGameWindows()
        self.assertEqual(exe.read(0xdf389c + 0x6b8), 0x4e3e70)
        for at, slot in ((0x76d590, 1), (0x76d97f, 1), (0x76f343, 1), (0x773532, 1),
                         (0x77370c, 1), (0x765ebe, 1), (0x765cc5, 0)):
            self.assertEqual(bytes(exe.cpu.mem_read(at-4, 2)), bytes([0x6a, slot]))
            self.assertEqual(exe.read(at+2), 0x6b8)

    def test_object_lifecycle(self):
        """跟随工厂、RTTI、+374 创建器、附层翻转调用和投掷物状态虚表。"""
        exe = OriginalGameWindows()
        for index, branch, table, name, create in (
                (24014, 0x615BC3, 0xD6C034, 'CNThrowWeapon', 0x6B2A80),
                (24015, 0x615BFD, 0xD6ADCC, 'CNRepeatedSmashSub', 0x5F8300),
                (24016, 0x615C37, 0xD6F0EC, 'CNChargeWeaponSub', 0x5FA800),
                (24017, 0x615C71, 0xD6F484, 'CNAntiairUpperBlade', None),
                (24018, 0x615CAB, 0xD6F81C, 'CNAntiairUpperQuake', 0x5FA800)):
            self.assertEqual(exe.read(0x61ADFC + (index-0x5DC2)*4), branch)
            rtti = exe.read(exe.read(table-4) + 12)
            self.assertEqual(bytes(exe.cpu.mem_read(rtti+8, 60)).split(b'\0')[0], f'.?AV{name}@@'.encode())
            if create:
                self.assertEqual(exe.read(table+0x374), create)
        self.assertEqual(exe.read(0xD6C034 + 0x238), 0x6B29B0)
        self.assertEqual(exe.read(0xD6C034 + 0x194), 0x6B2760)
        for addr in (0x5F83B4, 0x5F83C3, 0x5F83D6, 0x5F83E9, 0x5F83FC, 0x5F840F):
            self.assertEqual(bytes(exe.cpu.mem_read(addr-2, 3)), b'\x6a\x01\xe8')
            self.assertEqual((addr+5+exe.read(addr+1)) & 0xFFFFFFFF, 0x4BA080)
        for addr, size in ((0xD6B15C, 340), (0xD6F47C, 298)):
            self.assertEqual(bytes(exe.cpu.mem_read(addr, 4)), struct.pack('<f', 1 / size))


if os.environ.get("DNF_EXORCIST_PHYSICAL"):
    class PhysicalFrames(unittest.TestCase):
        """复核真实绘制和触控回放生成的宽屏帧，每行按 PNG 声明的 RGB 步长读取。"""

        def frames(self, root, width, prefix, phases):
            """起手、主体和消失必须分别产生新的可见内容。"""
            from pathlib import Path
            from test_ui_runtime import png
            result = []
            for phase in phases:
                w, h, rows = png(Path(root) / f"{width}-{prefix}-{phase}.png")
                self.assertEqual((w, h), (width, 480))
                self.assertEqual({len(row) for row in rows}, {width*3})
                # 41 和 88 起手和结束都能采到待机姿势，比较相邻阶段。
                if result:
                    self.assertTrue(rows != result[-1], (prefix, phase))
                result.append(rows)
            return result

        def test_throw_weapon_phases(self):
            """五种武器及空手的左右朝向共六十帧。消失动画至 17h 注销的帧差应落在投掷一侧。"""
            root = os.environ.get("DNF_EXORCIST_WEAPONS", os.environ["DNF_EXORCIST_PHYSICAL"])
            for width in (854, 1067):
                for i, item in enumerate((35001, 35300, 35600, 35900, 36200, 0)):
                    with self.subTest(width=width, weapon=item):
                        _, _, stay, end, gone = self.frames(root, width, f"{i%5}-throw-{item}",
                                                           ("begin", "flight", "stay", "end", "gone"))
                        section = slice(width*3*3//4, None) if width == 854 else slice(0, width*3//3)
                        for rendered in (stay, end):
                            self.assertTrue(any(a[section] != b[section] for a, b in zip(rendered, gone)))
                        # 相同位置的消失动作已无装备附层，对照仍有装备层的原地阶段。
                        self.assertTrue(any(a[section] != b[section] for a, b in zip(stay, end)))

        def test_physical_touch(self):
            """六组技能环和独立按键共十八帧，视口、武器和技能身份须对应。"""
            for subtype, skill in enumerate((1, 5, 41, 49, 85, 88)):
                with self.subTest(skill=skill):
                    self.frames(os.environ["DNF_EXORCIST_PHYSICAL"], 1067,
                                f"{subtype%5}-physical-{skill}", ("start", "active", "end"))


if __name__ == '__main__':
    unittest.main()
