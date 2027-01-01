"""核对 60 客户端公会窗口、博肯商品表和 854×480 鼠标回放。"""
import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import unittest

from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]


class GuildInputs(unittest.TestCase):
    """入口与权限分别由原程序、原脚本和运行时回放交叉检查。"""

    def test_entry_points(self):
        """以固定版本 .text 的 VA 核对菜单角色、命令和道具战点的偏移。"""
        exe = (ROOT / "raw-exe/DNF.exe").read_bytes()
        for address, value in {
            0xA710ED: "83fb12", 0x9DCD3E: "6a12", 0x9DCD67: "68b6000000",
            0x9E7390: "6a47", 0x9E655B: "6a4c", 0x9E74E3: "68a6000000",
            0x9E3151: "68a4000000", 0x9E5993: "68ee000000",
            0x572112: "837e4401", 0x4A41BC: "68ab000000", 0x8D9D36: "898640020000",
            0x4804DA: "8b8b40020000898fd8000000", 0x48BE20: "8d4108c3",
            0x9A7D80: "8b80d0000000", 0x9A8198: "8b8ed0000000",
            0x9A8488: "8b9220020000", 0x484885: "6866540000",
            0xB20958: "6882000000", 0x572FFD: "898650010000",
            0x9E12CA: "81f980510100734c", 0x9E131E: "765481f98033e1017352",
            0x9E0B5A: "ff5004", 0xD26AC0: "d0df5600",
            0x424CCD: "e83e357a00", 0x424CDB: "e830357a00", 0x43996E: "8b87fc010000",
            0x576759: "68f4000000", 0x9A4798: "4050e8b11fbdff", 0xA7194F: "e8dc7c1500",
            0xA715B7: "6a15", 0xA6E901: "68a4000000", 0x9A519E: "83c005",
        }.items():
            self.assertTrue(exe.startswith(bytes.fromhex(value), address - 0x400000), hex(address))
        self.assertEqual(struct.unpack_from("<I", exe, 0xD20D0C + 0x18 - 0x400000)[0], 0x48BE20)

    def test_original_checks(self):
        """执行原版名册指令，读取其中文字条及状态 IMG 帧参数。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn.x86_const import (UC_X86_REG_EBP, UC_X86_REG_ECX, UC_X86_REG_EIP,
                                       UC_X86_REG_ESI, UC_X86_REG_ESP)

        vm = OriginalGameWindows()
        entry, player = 0x2020000, 0x2021000
        # 截止 B2EB90，读取原指令选择的词条和压入栈中的格式化数值。
        for channel, seconds, expected, number in [
                (2, 0, 25000, None), (-1, 0, 25001, 1), (-1, 3599, 25001, 1),
                (-1, 3600, 25001, 2), (-1, 86399, 25001, 24), (-1, 86400, 25003, None),
                (-1, 86401, 25002, 2), (-1, 31535999, 25002, 365), (-1, 31536000, 25003, None)]:
            vm.write(entry + 0x30, channel)
            vm.write(entry + 0x150, seconds)
            vm.write(vm.stack + 8, entry)
            vm.cpu.reg_write(UC_X86_REG_EBP, vm.stack)
            vm.cpu.reg_write(UC_X86_REG_ESP, vm.stack - 0x100)
            vm.cpu.emu_start(0x9E127E, 0xB2EB90, count=64)
            self.assertEqual(vm.cpu.reg_read(UC_X86_REG_EIP), 0xB2EB90)
            argument = vm.cpu.reg_read(UC_X86_REG_ESP) + 4
            self.assertEqual(vm.read(argument), expected, seconds)
            if number is not None:
                self.assertEqual(vm.read(argument + 4), number, seconds)
        # 9DBE50 真正调用 56D570，在 BAC6E0 首次取图前停下。
        for user, activity, party, frame in [
                (0, 0, 0, 269), (player, 0, 0, 155), (player, 7, 1, 158),
                (player, 5, 0, 154), (player, 6, 1, 154), (player, 1, 0, 154)]:
            vm.write(entry + 0x38, user)
            vm.write(player + 0x2C, activity)
            vm.write(player + 0x274, party)
            vm.write(vm.stack, vm.stop, 0, 0, entry)
            vm.cpu.reg_write(UC_X86_REG_ESP, vm.stack)
            vm.cpu.reg_write(UC_X86_REG_ECX, vm.manager)
            vm.cpu.emu_start(0x9DBE50, 0xBAC6E0, count=64)
            self.assertEqual(vm.cpu.reg_read(UC_X86_REG_EIP), 0xBAC6E0)
            self.assertEqual(vm.read(vm.cpu.reg_read(UC_X86_REG_ESP) + 4), frame)
        # 4B5F2F 在头顶公会名所在行选择势力配色，普通公会保持原文字色。
        for power, expected in enumerate([0xFFFFFFFF, 0xFF3232FF, 0xFFEDD568, 0xFF3232FF, 0xFFEDD568]):
            vm.write(vm.stack + 0x14, player)
            vm.write(player + 0x20C, power)
            vm.write(vm.stack - 0x10, 0xFFFFFFFF)
            vm.cpu.reg_write(UC_X86_REG_EBP, vm.stack)
            vm.cpu.emu_start(0x4B5F2F, 0x4B5FA2, count=16)
            self.assertEqual(vm.cpu.reg_read(UC_X86_REG_EIP), 0x4B5FA2)
            self.assertEqual(vm.read(vm.stack - 0x10), expected, power)
        # 跳过 5765E0 的图包加载，用原分派确定排名边界和取图帧。此测试不推断字段的网络来源。
        for rank, frame in [(0, None), (1, 0), (2, 1), (5, 1), (6, 2), (10, 2),
                            (11, 3), (20, 3), (21, 4), (50, 4), (51, 5), (100, 5), (101, None)]:
            vm.write(player + 0xD, rank)
            vm.cpu.reg_write(UC_X86_REG_ESI, player)
            vm.cpu.reg_write(UC_X86_REG_ESP, vm.stack)
            stop = 0x576664 if frame is None else 0xBAC6E0
            vm.cpu.emu_start(0x576609, stop, count=32)
            self.assertEqual(vm.cpu.reg_read(UC_X86_REG_EIP), stop)
            if frame is not None:
                self.assertEqual(vm.read(vm.cpu.reg_read(UC_X86_REG_ESP) + 4), frame, rank)

    def test_rank_medal_placement(self):
        """原版段位模式以实际纹理宽度合并勋章、公会名，验证奇数宽度取整与裁切偏移。"""
        from reference_game_windows_exe import OriginalGameWindows
        from reference_npk import parse_img, resolve
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EDI,
                                       UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
        vm = OriginalGameWindows()
        # 真正执行 440150 的频道类型比较。转播频道在查公会号和勋章前结束绘制。
        vm.write(0x108BDD8, vm.manager)
        for kind, stop in ((1, 0x4B5E09), (4, 0x4B5E09), (7, 0x4B6088),
                           (9, 0x4B5E09), (10, 0x4B5E09)):
            vm.write(vm.manager + 0x4E8, kind)
            vm.cpu.reg_write(UC_X86_REG_ESP, vm.stack - 0x300)
            vm.cpu.emu_start(0x4B5DF6, stop, count=15)
            self.assertEqual(vm.cpu.reg_read(UC_X86_REG_EIP), stop)
        packed = (ROOT / 'dnf-client/ImagePacks2/guild_rank.npk').read_bytes()
        start, size = struct.unpack_from('<II', packed, 20)
        image = parse_img(packed[start:start + size])
        self.assertEqual(len(image['frames']), 6)
        for frame, (width, trim) in enumerate(((11, 0), (10, 1), (8, 2), (8, 2), (8, 2), (8, 2))):
            _, info = resolve(image, frame)
            self.assertEqual((info['width'], info['trim_x'], info['height']), (width, trim, 13))
            for text_width in (46, 47):
                texture = 0x2020000
                vm.write(texture + 0x1C, width | (13 << 16))
                vm.write(vm.stack + 8, 320)
                vm.write(vm.stack - 0x1C, 0)
                vm.cpu.reg_write(UC_X86_REG_EAX, texture)
                vm.cpu.reg_write(UC_X86_REG_ESI, 0)
                vm.cpu.reg_write(UC_X86_REG_EDI, 188)
                vm.cpu.reg_write(UC_X86_REG_ESP, vm.stack - 0x300)
                vm.cpu.reg_write(UC_X86_REG_EBP, vm.stack)
                vm.cpu.emu_start(0x4B5E39, 0x4B5E5F, count=32)
                self.assertEqual(vm.read(vm.stack - 0x18), width)
                vm.cpu.reg_write(UC_X86_REG_EAX, text_width)
                vm.cpu.emu_start(0x4B5EC9, 0xBCBAF0, count=64)
                self.assertEqual(vm.cpu.reg_read(UC_X86_REG_EIP), 0xBCBAF0)
                args = vm.cpu.reg_read(UC_X86_REG_ESP) + 4
                left = 320 - (text_width + width + 3) // 2
                self.assertEqual((vm.read(args), vm.read(args + 4), vm.read(args + 8)), (left, 158, texture))
                self.assertEqual(vm.cpu.reg_read(UC_X86_REG_ESI), left + width + 3)

    def test_power_party_notice(self):
        """运行原模式 5 的标记写入和本人队伍分支，只替换取词、消息及两个场景的外部调用。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                                       UC_X86_REG_EIP, UC_X86_REG_ESI, UC_X86_REG_ESP)
        vm = OriginalGameWindows()
        party, battle, town = 0x2020000, 0x2021000, 0x2022000
        vm.write(0x108C6F0, vm.manager)
        vm.write(0x10DC134, battle, town)
        seen = []

        def observe(cpu, addr, _, data):
            """消息取词条和类别，动画取实际接收者，无须打开原版进程。"""
            args = cpu.reg_read(UC_X86_REG_ESP) + 4
            if addr == 0xB2EB90:
                seen.append(vm.read(args))
            elif addr == 0xA5BD20:
                seen.append(vm.read(args + 8))
            else:
                seen.append(cpu.reg_read(UC_X86_REG_ECX))

        for fn in (0xB2EB90, 0xA5BD20, 0x4F15B0, 0x4B9D20):
            vm.cpu.mem_write(fn, bytes.fromhex("c21400" if fn == 0xA5BD20 else "c3"))
            vm.cpu.hook_add(UC_HOOK_CODE, observe, begin=fn, end=fn)
        vm.cpu.mem_write(0x580EA0, b"\xc3")
        for own in (0, 1):
            for value in (0, 1, 2):
                seen.clear()
                vm.write(vm.stack - 0x11, own)
                vm.write(vm.stack - 0x125, value)
                vm.cpu.reg_write(UC_X86_REG_ESP, vm.stack - 0x800)
                vm.cpu.reg_write(UC_X86_REG_EBP, vm.stack)
                vm.cpu.reg_write(UC_X86_REG_EBX, 0)
                vm.cpu.reg_write(UC_X86_REG_ESI, party)
                vm.cpu.emu_start(0x42634E, 0x4263B6, count=80)
                self.assertEqual(vm.cpu.reg_read(UC_X86_REG_EIP), 0x4263B6)
                self.assertEqual(vm.call(0x570970, party) & 255, int(bool(value)))
                self.assertEqual(seen, [19180, 31, battle, town] if own else [])
        # D015F8 的系统时钟由输入值提供。城镇内联计算，其余两条执行原 4A2510 和截断。
        vm.write(0xD015F8, vm.stop + 128)
        vm.cpu.mem_write(vm.stop + 128, b"\xc3")
        for start, stop in [(0xA43D4F, 0xA43D8F), (0xA47093, 0xA470AB), (0xA53082, 0xA5309A)]:
            for tick, alpha in [(0, 0), (300, 127), (600, 255), (900, 127), (1200, 0)]:
                vm.cpu.reg_write(UC_X86_REG_ESP, vm.stack)
                vm.cpu.reg_write(UC_X86_REG_EAX, tick)
                vm.cpu.emu_start(start, stop, count=220)
                self.assertEqual(vm.cpu.reg_read(UC_X86_REG_EIP), stop)
                self.assertEqual(vm.cpu.reg_read(UC_X86_REG_EAX), alpha)

    def test_donation_window(self):
        """执行 164 号窗口的余额保存、行数计算、确认及取消，取原虚表分派结果。"""
        from reference_game_windows_exe import OriginalGameWindows
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP

        vm = OriginalGameWindows()
        window, accept, cancel, text = 0x2020000, 0x2021000, 0x2022000, 0x2023000
        vm.write(window, 0xEB2E1C)
        vm.write(window + 0xC, text)
        vm.write(window + 0xD0, accept, cancel)
        vm.write(0x107F0A0, 7)
        seen = []

        def observe(cpu, address, size, user):
            """记录传给原格式化器、窗口尺寸调整以及确认和关闭函数的参数。"""
            args = cpu.reg_read(UC_X86_REG_ESP) + 4
            if address == 0x401CD0:
                seen.append((vm.read(args + 4), vm.read(args + 8), vm.read(args + 12)))
            elif address == 0x991360:
                seen.append((vm.read(args), vm.read(args + 4)))
            else:
                seen.append(address)

        # 文本控件只回报 3 行，窗口实际加行数和按钮回调均执行 PE 原指令。
        for fn, code in ((0x401CD0, 'c3'), (0xBC2BD0, 'c20400'), (0xBC2E00, 'c20400'),
                         (0xBC2BF0, 'c20800'), (0xBC2F20, 'b803000000c3'), (0x991360, 'c20800'),
                         (0x990760, 'c20400'), (0x991800, 'c3'), (0x4498C0, 'c3'), (0x991AF0, 'c3')):
            vm.cpu.mem_write(fn, bytes.fromhex(code))
        for fn in (0x401CD0, 0x991360, 0x9A5130, 0x991AF0, 0xB3CA20):
            vm.cpu.hook_add(UC_HOOK_CODE, observe, begin=fn, end=fn)
        for balance in (0, 1, 123, 65537):
            seen.clear()
            self.assertEqual(vm.call(vm.read(0xEB2E1C + 0x10), window, text, balance) & 255, 1)
            self.assertEqual(vm.read(window + 0xD8), balance)
            self.assertEqual(seen, [(256, text, balance), (14, 8)])
        for clicked, trace in ((None, []), (accept, [0x9A5130, 0x991AF0]), (cancel, [0x991AF0])):
            seen.clear()
            for button in (accept, cancel):
                vm.write(button + 0xC, 7)
                vm.write(button + 0x11, int(button == clicked))
            vm.call(vm.read(0xEB2E1C + 8), window)
            self.assertEqual(seen, trace)

    def test_birken_tables(self):
        """逐文件检查仓库角色、商品登记和经验书脚本，避免把无编号脚本当成现有商品。"""
        pvf = Archive.open(ROOT / "dnf-client/Script.pvf")
        paths = list(pvf.by_path)
        npcs = [p for p in paths if p.endswith(".npc")]
        shops = [p for p in paths if p.endswith(".shp")]
        self.assertEqual((len(npcs), len(shops)), (76, 43))
        self.assertFalse(any(b"[guild storage]" in pvf.read(p).lower() for p in npcs))
        self.assertFalse(any(b"[upgrade guild agit]" in pvf.read(p).lower() for p in npcs))
        self.assertFalse(any(b"[donate power war point]" in pvf.read(p).lower() for p in npcs))
        self.assertEqual([p for p in shops if re.search(rb"\b120[012]\b", pvf.read(p))], ["itemshop/birken.shp"])
        registered = re.findall(rb"(\d+)\s+`(book_expguild\d.stk)`", pvf.read("stackable/stackable.lst").lower())
        self.assertEqual(registered, [(b"1200", b"book_expguild1.stk")])
        data = pvf.read("stackable/book_expguild1.stk").lower()
        self.assertRegex(data, rb"\[guild power war point\]\s+500\b")
        self.assertNotIn(b"[guild exp amount]", data)


class GuildWindows(unittest.TestCase):
    """执行原资源和真实控件的回放，核实每个目标测试确实运行。"""

    def test_windows(self):
        """可用 DNF_GUILD_FRAMES 指定离屏帧目录，未指定时不留下测试文件。"""
        tests = ("guild_ui_roster_pages", "guild_ui_dialogs", "guild_ui_book_quote", "guild_ui_agit",
                 "guild_ui_town_inviter", "registered_npc_command_order", "common_skill_town_panels",
                 "guild_profile_and_community", "guild_chat_edit", "guild_blacklist_cooldown",
                 "guild_ui_party_power", "guild_ui_insignia")
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(os.environ.get("DNF_GUILD_FRAMES", temporary)).resolve()
            output.mkdir(parents=True, exist_ok=True)
            env = {**os.environ, "RUST_MIN_STACK": "33554432", "DNF_GUILD_FRAMES": str(output)}
            env.setdefault("RUST_TEST_THREADS", "1")
            binary = os.environ.get("DNF_GUILD_CLIENT_TEST")
            command = [str(Path(binary).resolve())] if binary else [
                 "cargo", "test", "--offline", "--locked",
                 "--config", "profile.dev.package.dnf-client.opt-level=0",
                 "--config", "profile.dev.package.dnf-game.opt-level=0",
                 "--config", "profile.dev.package.dnf-pvf.opt-level=0",
                 "--config", "profile.dev.package.dnf-protocol.opt-level=0",
                 "--config", 'profile.dev.package."*".opt-level=0',
                 "-p", "dnf-client", "--lib", "--",
            ]
            with subprocess.Popen(
                [*command, *tests],
                cwd=ROOT / "crates/client" if binary else ROOT, env=env, text=True,
                stdout=subprocess.PIPE,
            ) as result:
                lines = []
                for line in result.stdout:
                    print(line, end="", flush=True)
                    lines.append(line)
                self.assertEqual(result.wait(), 0)
            output_text = "".join(lines)
            for name in tests:
                self.assertIn(f"::{name} ... ok", output_text)
            for stem in ("intro", "registration", "name-checked", "upgrade", "empty-guild",
                         "members", "member-info", "editor", "draft", "notice", "memo-page",
                         "memo", "memo-retry", "memo-full", "invite", "town-invite", "rank",
                         "level", "apc", "left", "blacklist", "blacklist-edit",
                         "blacklist-menu", "blacklist-confirm", "guild-chat", "portrait", "portrait-hat", "portrait-away",
                         "alliance-1", "alliance-2", "alliance-3", "alliance-4", "agit", "birken",
                         "storage-new", "storage-upgrade", "storage-open", "storage-gold", "storage-items",
                         "storage-log", "party-list", "party-own", "party-start", "party-mid", "party-end",
                         "party-bars", "party-glow", "donation", "donation-new",
                         "guild-ranks", "guild-ranks-refresh"):
                image = (output / f"{stem}.png").read_bytes()
                self.assertEqual(struct.unpack_from(">II", image, 16), (854, 480), stem)
            for a, b, equal in [
                    ("alliance-1", "alliance-3", True), ("alliance-2", "alliance-4", True),
                    ("alliance-1", "alliance-2", False), ("rank", "alliance-1", False),
                    ("portrait", "portrait-hat", False), ("member-info", "portrait-away", True),
                    ("party-start", "party-mid", False), ("party-mid", "party-end", False),
                    ("party-bars", "party-glow", False), ("donation", "donation-new", False)]:
                self.assertEqual((output / f"{a}.png").read_bytes() == (output / f"{b}.png").read_bytes(),
                                 equal, (a, b))


if __name__ == "__main__":
    unittest.main()
