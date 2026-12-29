"""原版六表、鬼剑士及通用 BUFF 的附加参数、清理和实际角色回归。"""
import re
import struct
import subprocess
import unittest

from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
    UC_X86_REG_EDI, UC_X86_REG_EDX, UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)
from reference_game_windows_exe import OriginalGameWindows, ROOT
from equipment_effect_evidence import Archive, decode, registry


class SwordmanStatusTests(unittest.TestCase):
    """使用同版原始脚本和隔离的原映像指令。"""

    def test_skill_lists(self):
        """展开六份职业表，以实际指令中的 BUFF 键划分本职和公共条目。"""
        pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
        jobs = {
            job["id"]: {r["id"]: r["path"] for r in registry(pvf, job["path"])}
            for job in registry(pvf, "skill/skilllist.lst")
        }
        self.assertEqual(set(jobs), set(range(6)))
        common = {
            i for i in set.intersection(*(set(s) for s in jobs.values()))
            if len({s[i].rsplit("/", 1)[1] for s in jobs.values()}) == 1
        }
        self.assertEqual(common, {*range(169, 195), 200, 201})
        for job, paths in jobs.items():
            buffs = set()
            for i, path in paths.items():
                if job and i not in common:
                    continue
                fields = " ".join(decode(pvf.read(path))[1].split())
                if re.search(r"\[command\] [^[]*\(BUFF\) [^[]*\[/command\]", fields):
                    buffs.add(i)
            self.assertEqual(buffs & common, {175, 176, 180})
            if job == 0:
                self.assertEqual(len(paths), 122)
                self.assertEqual(buffs - common, {3, 18, 23, 25, 30, 34, 36, 38, 40, 41, 47, 52, 75, 76, 84})

    def test_install(self):
        """保留原版的参数压栈。替换图包读取与 BAC6E0，让图片指针返回值等于所选帧号。"""
        e = OriginalGameWindows()
        e.write(e.manager, e.manager)
        e.write(e.manager + 0x10, e.manager + 0x30)
        e.cpu.mem_write(e.manager + 0x30, b"\xc2\x04\x00")
        e.cpu.mem_write(0xBAC6E0, b"\x8b\x44\x24\x04\xc2\x04\x00")
        for skill, start, end, expected in [
            (3, 0x7924AD, 0x7924CB, (1, 48, 0)), (6, 0x640F48, 0x640F56, (0, 0, 0)),
            (18, 0x79EBFA, 0x79EC18, (0, 20, 0)), (23, 0x79DE7E, 0x79DE8C, (1, 0, 0x36)),
            (30, 0x7867F8, 0x78681C, (1, 1, 6)), (31, 0x78AF36, 0x78AF49, (1, 0, 9)),
            ("34/47", 0x79EAD8, 0x79EAE4, (0, 0, 0)), (38, 0x79228F, 0x7922AD, (1, 7, 0)),
            (40, 0x79235B, 0x792379, (1, 12, 0x36)), (52, 0x792627, 0x792633, (1, 0, 0)),
            (25, 0x640D30, 0x640D60, (0, 0, 0x0D)), (47, 0x782A5C, 0x782A68, (0, 0, 0)),
            (41, 0x640D37, 0x640D60, (0, 0, 0x0E)), (75, 0x63FE1B, 0x63FE33, (0, 0, 0)),
            (52, 0x7926D1, 0x7926DC, (0, 0, 0)), (52, 0x5C3356, 0x5C3364, (0, 0, 0x35)),
            (53, 0x78649A, 0x7864A1, (1, 0, 0x10)), (53, 0x786645, 0x786652, (1, 0, 0xA0)),
            (76, 0x79F696, 0x79F6A2, (0, 0, 0)), (82, 0x79F9BE, 0x79F9CA, (0, 0, 0)),
            (84, 0x79F042, 0x79F04E, (1, 0, 0)), (85, 0x79F850, 0x79F85C, (0, 0, 0)),
            (85, 0x79F8F2, 0x79F8FD, (0, 0, 0)), (87, 0x783D02, 0x783D17, (0, 0, 0)),
            (87, 0x63B901, 0x63B915, (0, 0, 0x3D)), (88, 0x5C998C, 0x5C999A, (0, 0, 0x3E)),
            (88, 0x5C9B01, 0x5C9B0F, (0, 0, 0x3F)), (89, 0x5C24D0, 0x5C24DE, (0, 0, 0x41)),
            (175, 0x4E73D1, 0x4E73EF, (1, 4, 0)), (176, 0x4E754A, 0x4E7568, (1, 5, 0)),
            (180, 0x4E76A9, 0x4E76C7, (1, 21, 0)),
            (200, 0x4E7078, 0x4E7084, (0, 0, 0)), ("critical", 0x4E7232, 0x4E7240, (0, 0, 0)),
        ]:
            with self.subTest(skill=skill, entry=hex(start)):
                for reg in [UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EDX]:
                    e.cpu.reg_write(reg, e.manager)
                if skill == 41:
                    e.cpu.reg_write(UC_X86_REG_EAX, skill)
                if skill == 75:
                    e.cpu.reg_write(UC_X86_REG_EAX, e.manager + 0x800)
                e.cpu.reg_write(UC_X86_REG_EBX, 0)
                e.cpu.reg_write(UC_X86_REG_EDI, 0)
                e.cpu.reg_write(UC_X86_REG_ESI, e.manager + 0x1000)
                e.cpu.reg_write(UC_X86_REG_EBP, e.stack)
                e.cpu.reg_write(UC_X86_REG_ESP, e.stack - 0x80)
                e.cpu.emu_start(start, end, count=40)
                self.assertEqual(e.cpu.reg_read(UC_X86_REG_EIP), end)
                stack = e.cpu.reg_read(UC_X86_REG_ESP)
                self.assertEqual(tuple(e.read(stack + i * 4) for i in [2, 3, 4]), expected)
                if end == 0x7926DC:
                    self.assertEqual(e.read(stack + 24), e.manager)
        self.assertEqual([e.read(0xFD63D8 + i * 4) for i in [0, 6, 9, 0x36]], [0, 1, 1, 1])
        self.assertEqual(e.read(0xDBAA24 + 0x50), 0x578F40)
        self.assertEqual(e.read(0xD20144 + 0x50), 0x5B5FC0)
        for constructor in [0x4E6F2F, 0x4E70FD, 0x4E71B0, 0x79F74D]:
            self.assertEqual(e.cpu.mem_read(constructor, 4), b"\x6a\x00\x6a\x00")

    def test_table_signs(self):
        """逐列覆盖地下城、决斗场的所有基础等级，保留截断为零的一级恐惧光环。"""
        pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
        paths = {r["id"]: r["path"] for r in registry(pvf, "skill/swordmanskill.lst")}
        for skill, columns in [(23, (1, 3, 4, 5, 6)), (34, (2, 3)), (52, (2, 3)),
                               (75, (2, 3, 4)), (89, (0, 1))]:
            fields = " ".join(decode(pvf.read(paths[skill]))[1].split())
            rows = re.findall(r"\[level info\] ([\d -]+)", fields)
            self.assertEqual(len(rows), 1 if skill in (23, 52) else 2)
            for mode, row in enumerate(rows):
                width, *values = map(int, row.split())
                self.assertEqual(len(values) % width, 0)
                for col in columns:
                    self.assertGreater(min(values[col::width]), 0)
                if skill == 52:
                    self.assertGreaterEqual(min(values[2::width] + values[3::width]), 10)
                if skill == 89:
                    self.assertEqual([n for n in values[1::width] if n < 10], [5] if mode else [])

    def test_death(self):
        """执行 4E92CC 本人 +84 门槛和 4CAE04 → 4CD500 回调，使用 CNSwordman 原虚表。"""
        e = OriginalGameWindows()
        actor, manager, rows = [e.manager + i * 0x4000 for i in range(3)]
        tables = [0xD1FDAC, 0xD20144, 0xD2028C, 0xDEA50C, 0xDEA78C, 0xDEA8CC,
                  0xDEA6EC, 0xDEA82C, 0xDEAB3C, 0xDEABDC, 0xDEC2FC, 0xDEC3C4, 0xD1FDAC]
        effects = [rows + 0x100 * (i + 1) for i in range(len(tables))]
        e.write(actor, 0xDF1844)
        e.write(0x10DC134, actor)
        e.write(actor + 0x1B90, manager)
        e.write(manager + 4, rows, rows + len(effects) * 4)
        e.write(rows, *effects)
        for table, effect in zip(tables, effects):
            e.write(effect, table)
            e.call(0x578D60, effect)
            e.call(e.read(table + 0x64), effect, 1)
            self.assertEqual(e.read(effect + 0x6C), 0)
            self.assertEqual(e.read(table + 0x40), 0x5E3F60 if table in (0xDEC2FC, 0xDEC3C4) else 0x9A00B0)
        # 末项是阳性对照。原 +80 写入 +6C，使第一道死亡检查执行 +64(0)。
        e.call(e.read(tables[-1] + 0x80), effects[-1], 1)
        for start, end, live in [(0x4E92CC, 0x4E936F, 12), (0x4CAE04, 0x4CAE0F, 10)]:
            e.cpu.reg_write(UC_X86_REG_EBP, e.stack)
            e.cpu.reg_write(UC_X86_REG_ESI, actor)
            e.cpu.reg_write(UC_X86_REG_ESP, e.stack - 0x80)
            e.cpu.emu_start(start, end, count=3000)
            self.assertEqual(e.cpu.reg_read(UC_X86_REG_EIP), end)
            self.assertEqual([e.read(v + 0x50) & 1 for v in effects], [int(i < live) for i in range(len(tables))])
        # 4E2F26 的余额不足另调 +6B0，同时撤销两个开关，已生成的印仍然有效。
        for offset, table in [(0x3860, 0xDEA6EC), (0x3910, 0xDEC2FC), (0x385C, 0xDEABDC)]:
            effect = effects[tables.index(table)]
            e.write(actor + offset, effect)
            e.call(e.read(table + 0x64), effect, 1)
        e.call(e.read(e.read(actor) + 0x6B0), actor)
        self.assertEqual([e.read(e.read(actor + offset) + 0x50) & 1 for offset in [0x3860, 0x3910, 0x385C]], [0, 0, 1])

    def test_auto_guard_references(self):
        """限定原 CNSwordman 代码区，复查 +3C60 缓存的初始化、析构、格挡消费与安装引用。"""
        e = OriginalGameWindows()
        start = 0x77D000
        code = bytes(e.cpu.mem_read(start, 0x7A3000 - start))
        self.assertEqual(
            [start + m.start() - 2 for m in re.finditer(re.escape(struct.pack("<I", 0x3C60)), code)],
            [0x77FCBF, 0x780CDE, 0x780CF8, 0x784E37, 0x7923D2, 0x7923FF, 0x79244D, 0x7924A3, 0x7924C0],
        )

    def test_runtime(self):
        """用真实 PVF 跑角色、场景目标、状态消息和范围投影，包括头顶与下栏分流。"""
        subprocess.run(
            ["cargo", "test", "--locked", "--offline", "-p", "dnf-game", "--lib", "--",
             "--test-threads=3", "swordman_dispel", "swordman_buff_lifetime", "swordman_auto_guard",
             "swordman_overdrive", "swordman_equipment_buff", "berserker_buffs", "berserker_frenzy",
             "berserker_hellbenter", "berserker_sacrifice", "berserker_passives", "swordman_blood_lust",
             "soulbringer_casts", "soulbringer_keiga_lifetime", "soulbringer_followups",
             "soulbringer_blache_recovery", "soulbringer_saved_slots", "ghost_drive", "swordman_khazan",
             "maintain_and_room_change", "wave_switches_and_damage", "interruption_and_mind_flash",
             "status_icon_khazan_recipient", "epidemic_rasa_warning_and_binding", "epidemic_rasa_live_skill",
             "dark_moon", "spirit_wave_", "swordman_field_layers", "skill_status_cast", "skill_status_common_six_jobs",
             "wave_eye_combo", "wave_eye_timeout", "wave_eye_shortcuts", "skill_status_mind_flash_dispel"],
            cwd=ROOT, check=True,
        )


if __name__ == "__main__":
    unittest.main()
