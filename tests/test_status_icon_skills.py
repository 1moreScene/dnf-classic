"""复核 Citris-60 的技能附加虚表、状态图标登记条件和 Rust 角色调用链。"""
import itertools
import os
import subprocess
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EDI,
    UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP,
)

from reference_game_windows_exe import OriginalGameWindows, ROOT


class SkillIconTests(unittest.TestCase):
    """仅在隔离 CPU 中执行原版判断，无需启动客户端。"""

    def test_vtables(self):
        """检查属性结算和登记使用的两个虚函数，区分头顶图标、专用投影与状态栏。"""
        exe = OriginalGameWindows()
        for table in (0xD20144, 0xDB9AEC, 0xDCFEFC):
            self.assertEqual(exe.read(table + 0x50), 0x5B5FC0)
            self.assertEqual(exe.read(table + 0x0C), 0x5B0470)
            self.assertEqual(exe.read(table + 0x40), 0x9A00B0)
        for category in (1, 2, 4, 5, 7, 9, 0x36, 0xB1):
            self.assertEqual(exe.read(0xFD63D8 + category * 4), 1)
        for table, consumer in (
            (0xDEA50C, 0x5C8A10), (0xDEA78C, 0x5C4B10), (0xDEAB3C, 0x5C3C60),
            (0xDCF334, 0x5BBA10), (0xDDC94C, 0x5DA150), (0xD2028C, 0x5AD820),
        ):
            self.assertEqual(exe.read(table + 0x50), 0x578F40)
            self.assertEqual(exe.read(table + 0x0C), consumer)
        self.assertEqual(exe.read(0xDEA50C + 0x98), 0x5C8AE0)
        self.assertEqual(exe.read(0xD20144 + 0x98), 0x5B3D30)
        self.assertEqual(exe.read(0xD20144 + 0x20), 0x5B6520)
        self.assertEqual(exe.read(0xDB9AEC + 0x20), 0x631570)
        self.assertEqual(exe.read(0xDCFEFC + 0x20), 0x5B6520)
        self.assertEqual(exe.read(0xD20144 + 0x58), 0x4A2350)
        self.assertEqual(exe.read(0xD4B4A4 + 4), 0x5E5090)

    def test_native_categories(self):
        """执行原生附加的入栈语句，在 +50 前检查第 5 个参数，隔开父对象的时限和类别。"""
        exe = OriginalGameWindows()
        for start, call, category in (
            (0x5D8AAF, 0x5D8AC7, 0x0F), (0x6319E0, 0x6319F6, 0x6F),
            (0x6C1E3E, 0x6C1E4A, 0), (0x6C57B2, 0x6C57BE, 0),
            (0x6C2F2A, 0x6C2F36, 0), (0x7B0C2B, 0x7B0C39, 0),
            (0x6E127B, 0x6E1290, 0), (0x5E946C, 0x5E947E, 0),
            (0x5E5218, 0x5E522D, 0),
        ):
            exe.cpu.reg_write(UC_X86_REG_EAX, exe.manager)
            exe.cpu.reg_write(UC_X86_REG_ESI, exe.manager + 0x100)
            exe.cpu.reg_write(UC_X86_REG_EBP, exe.stack)
            exe.cpu.reg_write(UC_X86_REG_ESP, exe.stack - 0x80)
            exe.cpu.emu_start(start, call, count=32)
            self.assertEqual(exe.cpu.reg_read(UC_X86_REG_EIP), call)
            self.assertEqual(exe.read(exe.cpu.reg_read(UC_X86_REG_ESP) + 16), category)

    def test_field_duration(self):
        """执行 5E5770 尾部到受体的参数转交，并用原 +58 读取罗刹附加的写入位置。"""
        exe = OriginalGameWindows()
        master, child, frame = exe.manager, exe.manager + 0x1000, exe.manager + 0x2000
        for duration in (0, 7013):
            exe.write(frame + 0x10, 2, duration, 1)
            exe.cpu.reg_write(UC_X86_REG_EBP, frame)
            exe.cpu.reg_write(UC_X86_REG_EDI, master)
            exe.cpu.reg_write(UC_X86_REG_ESP, exe.stack)
            exe.cpu.emu_start(0x5E58DB, 0x5E590B, count=16)
            self.assertEqual(exe.read(master + 0x52C), duration)
            exe.cpu.reg_write(UC_X86_REG_EDI, master + 0x70)
            exe.cpu.reg_write(UC_X86_REG_ESP, exe.stack)
            exe.cpu.emu_start(0x5E51EF, 0x5E520A, count=16)
            sp = exe.cpu.reg_read(UC_X86_REG_ESP)
            self.assertEqual([exe.read(sp + i * 4) for i in range(4)],
                             [master + 0x7C, 2, duration, 1])
        # 63FDDC 调 +58 后把 this+4 作为基准，63FDF4 再加 3Ch。
        base = exe.call(exe.read(0xD20144 + 0x58), child)
        self.assertEqual(base + 0x3C, child + 0x40)

    def test_gate(self):
        """替换 +60 场景查询和 402180 数值读取，执行 5B6005 至进入登记或提前返回。"""
        exe = OriginalGameWindows()
        actor, table, effect, rows = [exe.manager + i * 0x1000 for i in range(4)]
        exe.write(actor, table)
        exe.write(table + 0x60, table + 0x100)
        exe.cpu.mem_write(table + 0x100, b"\x8b\x41\x04\xc3")
        exe.cpu.mem_write(0x402180, b"\x8b\x01\xc3")

        def stop(cpu, address, size, data):
            """不执行后续界面分配和纹理绘制。"""
            cpu.emu_stop()

        exe.cpu.hook_add(UC_HOOK_CODE, stop, begin=0x5B6061, end=0x5B6061)
        gates = ""
        for local, scene, populated, timed, classified in itertools.product((False, True), repeat=5):
            exe.write(0x10DC134, actor if local else actor + 4)
            exe.write(effect + 0x40, 100 if timed else 0)
            exe.write(effect + 0x5C, 0x41 if classified else 0)
            exe.write(effect + 0x74, rows, rows + 24 if populated else rows)
            exe.write(actor + 4, int(scene))
            exe.cpu.reg_write(UC_X86_REG_EBP, exe.stack)
            exe.cpu.reg_write(UC_X86_REG_ESP, exe.stack - 0x80)
            exe.cpu.reg_write(UC_X86_REG_ESI, effect)
            exe.cpu.reg_write(UC_X86_REG_EDI, actor)
            exe.cpu.emu_start(0x5B6005, 0x5B643B, count=80)
            ip = exe.cpu.reg_read(UC_X86_REG_EIP)
            self.assertIn(ip, (0x5B6061, 0x5B643B))
            if local and scene:
                gates += "1" if ip == 0x5B6061 else "0"
            else:
                self.assertEqual(ip, 0x5B643B)
        self.assertEqual(gates, "00000111")
        subprocess.run(
            ["cargo", "test", "--locked", "--offline", "-p", "dnf-game", "--lib", "--",
             "skill_status_", "fighter_nen_party_personal_selection_and_expiry",
             "fighter_nen_dungeon_and_arena_tables", "mage_book_personal_cast",
             "mage_elemental_chain", "interruption_and_mind_flash", "berserker_sacrifice",
             "swordman_equipment_buff", "fighter_striker_status_aim", "battle_mage_chaser_groups",
             "noirpera_mage_doll_aura_lifecycle", "noirpera_overgrowth_bug_two_seats",
             "fighter_brawler_strikes_sting_and_back", "noirpera_native_change_sources",
             "epidemic_rasa_live_skill", "epidemic_rasa_warning_and_binding",
             "status_icon_khazan_recipient", "summoner_contract_aura_and_provocation",
             "noirpera_darksteel_weight_lifetime", "vehemos_swamp", "breakable_starfish_egg"],
            cwd=ROOT, check=True, env=dict(os.environ, DNF_SKILL_ICON_GATES=gates),
        )

    def test_elemental_chain_reuse(self):
        """执行 7375AE 元素点燃复用分支，替换有效位读取和 +9C 清表调用。"""
        exe = OriginalGameWindows()
        actor, effect, table = [exe.manager + i * 0x4000 for i in range(3)]
        exe.write(effect, table)
        exe.write(table + 0x68, table + 0x100)
        exe.write(table + 0x9C, table + 0x110)
        exe.cpu.mem_write(table + 0x100, b"\x8b\x41\x04\xc3")
        exe.cpu.mem_write(table + 0x110, b"\xc7\x41\x08\x00\x00\x00\x00\xc3")

        def stop(cpu, address, size, data):
            """分别在启动动画分配前和重挂对象查询前停止。"""
            cpu.emu_stop()

        for ip in (0x737606, 0x7376F8):
            exe.cpu.hook_add(UC_HOOK_CODE, stop, begin=ip, end=ip)
        for previous, active in ((False, False), (True, False), (True, True)):
            exe.write(actor + 0x33BC, effect if previous else 0, 2, 3)
            exe.write(effect + 4, int(active), 1)
            exe.cpu.reg_write(UC_X86_REG_ESI, actor)
            exe.cpu.reg_write(UC_X86_REG_ESP, exe.stack)
            exe.cpu.emu_start(0x7375AE, 0x737700, count=80)
            self.assertEqual(exe.cpu.reg_read(UC_X86_REG_EIP), 0x7376F8 if active else 0x737606)
            self.assertEqual(exe.read(actor + 0x33C4), 3 if active else 0)
            self.assertEqual(exe.read(effect + 8), int(not previous or active))


if __name__ == "__main__":
    unittest.main()
