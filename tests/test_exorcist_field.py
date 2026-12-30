"""执行本地 60 版 PE32 驱魔对象回调，参数取原始 PVF。"""
import hashlib
import os
from pathlib import Path
import re
import struct
import unittest

from reference_game_windows_exe import OriginalGameWindows, ROOT
from equipment_effect_evidence import Archive, decode, registry


class ExorcistField(unittest.TestCase):
    """原对象工厂和技能表的一致性及虚调用定向测试。"""

    @classmethod
    def setUpClass(cls):
        """固定版本和注册清单，防止误用其他版本的同名脚本。"""
        path = ROOT / "dnf-client/Script.pvf"
        with path.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        if digest != "a3c310fac8d741d1dea7a06ef6a33c356efc51901b0a4bb40ed2c7767ec54697":
            raise AssertionError("需要 Citris-60 PVF 50325")
        cls.pvf = Archive.open(path)
        cls.skills = {v["id"]: v["path"] for v in registry(cls.pvf, "skill/priestskill.lst")}
        cls.objects = {v["id"]: v["path"] for v in registry(cls.pvf, "passiveobject/passiveobject.lst")}

    def columns(self, skill):
        """取实际地下城的 [static data] 与一级 [level info]，保留静态零列。"""
        text = decode(self.pvf.read(self.skills[skill]))[1]
        static = text.split("[static data]", 1)[1].split("[/static data]", 1)[0]
        levels = text.split("[level info]", 1)[1].split("[/level info]", 1)[0]
        width, *values = [int(v) for v in levels.split()]
        return [int(v) for v in static.split()], values[:width]

    def test_object_motions(self):
        """不挤掉 ETC 空槽，检查 6A3BA5 读取的帧对以及实际子件攻击脚本。"""
        for index, count in [(24010, 20), (24011, 20), (24013, 2), (24019, 20), (24020, 27), (24021, 1)]:
            text = decode(self.pvf.read(self.objects[index]))[1]
            slots = re.findall(r"`([^`]*)`", text.split("[etc motion]")[1].split("[/etc motion]")[0])
            self.assertEqual(len(slots), count)
            if index in (24010, 24011):
                self.assertFalse(slots[1])
                self.assertTrue(slots[7].lower().endswith("floor4.ani"))
                pairs = text.split("[int data]")[1].split("[/int data]")[0].split()
                self.assertEqual(len(pairs) % 2, 0)
                self.assertGreaterEqual(len(pairs), 18)
            if index in (24013, 24019, 24021):
                self.assertIn("[attack info]", text)

    def test_baekho_members_and_period(self):
        """执行 6A3C30 的同队和状态筛选，6A3C90 选择技能 70 的四个周期列。"""
        m = OriginalGameWindows()
        src, other = m.manager, m.manager + 0x1000
        table = other + 0x2000
        m.write(src, table)
        m.write(other, table)
        m.write(table + 0x1D0, table + 0x400)
        m.write(table + 0x23C, table + 0x410)
        # 两个虚调用只返回传入对象的队伍和状态，资格分支保持原样。
        m.cpu.mem_write(table + 0x400, bytes.fromhex("8b4104c3"))
        m.cpu.mem_write(table + 0x410, bytes.fromhex("8b4108c3"))
        m.write(src + 4, 1)
        for team in [0, 1]:
            for state in range(2, 9):
                m.write(other + 4, team, state)
                self.assertEqual(m.call(0x6A3C30, src, other), int(team == 1 and state not in [2, 8]))
        static, _ = self.columns(70)
        m.write(src + 0x8A8, *static[10:14])
        for count in range(8):
            m.write(src + 0x8CC, count)
            self.assertEqual(m.call(0x6A3C90, src), static[10 + max(0, min(count - 2, 3))])

    def test_baekho_next_by_age(self):
        """执行 6A4500 的真实队伍、计时比较和回环，向两个观察席提供相反的同龄节点顺序。"""
        m = OriginalGameWindows()
        first, a, b, last = [m.manager + n * 0x1000 for n in range(4)]
        room, registry, table = [m.manager + n * 0x1000 for n in range(4, 7)]
        m.write(table + 0x1D0, table + 0x400)
        m.write(table + 0x23C, table + 0x410)
        m.cpu.mem_write(table + 0x400, bytes.fromhex("8b4104c3"))
        m.cpu.mem_write(table + 0x410, bytes.fromhex("8b4108c3"))
        # 只提供 +20 经过时间和已知白虎实体的 RTTI 转换结果。
        m.cpu.mem_write(0xBC3B90, bytes.fromhex("8b01c3"))
        m.cpu.mem_write(0xC5BA03, bytes.fromhex("8b442404c3"))
        for node, age in [(first, 5000), (a, 3000), (b, 3000), (last, 1000)]:
            m.write(node, table, 1, 5)
            m.write(node + 0x20, age)
            m.write(node + 0xD4, room)
        for x, y in [(a, b), (b, a)]:
            m.write(registry, x, last, y, first)
            m.write(room + 0x90, registry, registry + 16)
            for node, target in [(first, x), (x, last), (y, last), (last, first)]:
                m.call(0x6A4500, node)
                self.assertEqual(m.read(node + 0x8C4) & 255, int(node == first))
                self.assertEqual(m.read(node + 0x8C8), target)
                self.assertEqual(m.read(node + 0x8CC), 4)
        m.write(last + 8, 8)
        m.call(0x6A4500, a)
        self.assertEqual((m.read(a + 0x8C8), m.read(a + 0x8CC)), (first, 3))
        # 场上仅有两只同龄白虎，各席本机优先时，+8C8 都指向自身，6A490F 排除自连。
        m.write(room + 0x90, registry, registry + 8)
        for local, remote in [(a, b), (b, a)]:
            m.write(registry, local, remote)
            m.call(0x6A4500, local)
            self.assertEqual((m.read(local + 0x8C8), m.read(local + 0x8CC)), (local, 2))
        self.assertEqual(bytes(m.cpu.mem_read(0x6A490F, 8)), bytes.fromhex('3bc60f8447030000'))
        # 状态 6 经场景身份与 RTTI 解析目标，发射者和受体分别调用控制权判定。
        for site, target in [(0x6A57A6, 0x51CCE0), (0x6A57AC, 0xC5BA03), (0x6A57B7, 0x6A4DF0),
                             (0x6A4F24, 0x4A8E70), (0x6A50B5, 0x4A8E70)]:
            self.assertEqual(bytes(m.cpu.mem_read(site, 5)), b"\xe8" + struct.pack("<i", target - site - 5))

    def test_baekho_live_lookup(self):
        """执行 6A3E10 的阶段查询和 6A578C 的完整身份查找，保持两条路径相互独立。"""
        from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBX, UC_X86_REG_ESI, UC_X86_REG_ESP
        m = OriginalGameWindows()
        src, dst, other, room, args = (m.manager + i * 0x1000 for i in range(5))
        table = 0xD6FF9C
        self.assertEqual(m.read(table + 0x48), 0x408890)
        self.assertEqual(m.read(table + 0x23C), 0x43EDF0)
        # 仅把安全整数读取替换为测试区内明文值，+48 的域拼接和 +23C 状态查询保留。
        m.cpu.mem_write(0x402180, bytes.fromhex("8b01c3"))
        for obj, network, number in [(src, 0xF000, 1), (other, 0xF002, 2), (dst, 0xF001, 2)]:
            m.write(obj, table)
            m.write(obj + 0xB8, network, number)
        m.write(src + 0xD4, room)
        m.write(src + 0x8C8, dst, 3)
        m.write(dst + 0x8C8, src)
        for state in (3, 5, 6, 7, 8):
            m.write(dst + 0x7F4, state)
            self.assertEqual(m.call(0x6A3E10, src), dst if 5 <= state <= 7 else src)
        m.write(room + 0x100, src, other, dst)
        for size, packed, found in [(3, 0xF0010002, dst), (3, 0xF0020002, other),
                                    (3, 0xF0030002, 0), (2, 0xF0010002, 0)]:
            m.write(room + 0x10, room + 0x100, room + 0x100 + 4 * size)
            m.write(args + 4, args + 0x20)
            m.write(args + 0x20, packed)
            for reg, value in [(UC_X86_REG_ESI, src), (UC_X86_REG_EBX, args), (UC_X86_REG_ESP, m.stack)]:
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(0x6A578C, 0x6A57AB, count=300)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX), found)

    def test_baekho_delivery(self):
        """源席不归本机时继续执行目标控制检查、状态队列和两种时钟的写入。"""
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_EBX, UC_X86_REG_ESP
        m = OriginalGameWindows()
        src, dst, table, frame = (m.manager + i * 0x1000 for i in range(4))
        ptl = decode(self.pvf.read("passiveobject/character/priest/particle/baekho.ptl"))[1]
        speed = int(ptl.split("[move variable 1]")[1].split()[0])
        # 虚表保持原 +2A0。仅替换类型查询、控制归属和当前时钟来源。
        m.write(table + 0x2C, table + 0x400)
        m.cpu.mem_write(table + 0x400, bytes.fromhex("31c0c20400"))
        m.write(table + 0x2A0, m.read(0xD6FF9C + 0x2A0))
        self.assertEqual(m.read(table + 0x2A0), 0x4FC5B0)
        m.cpu.mem_write(0x4A8E70, bytes.fromhex("8b4104c3"))
        m.cpu.mem_write(0xBC3B90, bytes.fromhex("8b01c3"))
        m.write(src, table, 0)
        for distance, control in [(240, 0), (240, 1), (800, 1), (0, 1)]:
            m.write(dst, table, control)
            m.write(dst + 0x480, 1, -1, 0, 0, 0, 0, 0)
            m.write(frame + 8, dst)
            m.write(frame - 0x18, speed)
            m.write(m.stack, 0, 0, distance, 0, 1, 0, 0, 0)
            for reg, value in [(UC_X86_REG_ESI, src), (UC_X86_REG_EBP, frame), (UC_X86_REG_ESP, m.stack)]:
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(0x6A4F01, 0x6A5105, count=5000)
            life = max(distance * 1000 // speed, 1)
            self.assertEqual(m.read(frame - 0x14), life)
            self.assertEqual(m.read(dst + 0x484), 7 if control else 0xFFFFFFFF)
            if control:
                first = m.read(dst + 0x48C)
                self.assertEqual(m.read(dst + 0x490) - first, 4)
                self.assertEqual(m.read(first), life)
                m.write(dst + 0x80, 6400)
                m.cpu.reg_write(UC_X86_REG_ESI, dst)
                m.cpu.reg_write(UC_X86_REG_EBX, dst + 0x488)
                m.cpu.emu_start(0x6A57EA, 0x6A5762, count=20)
                self.assertEqual(m.read(dst + 0x8D0), 6400 + life)
            m.write(src + 0x50, 6380)
            m.cpu.reg_write(UC_X86_REG_ESI, src)
            m.cpu.emu_start(0x6A57BC, 0x6A57CF, count=20)
            self.assertEqual(m.read(src + 0x8D4), 6380 + 500)

    def test_baekho_native_removal(self):
        """执行 4A5DD0 的归属和防重判断，采集 17h、两段身份与发布标志。"""
        m = OriginalGameWindows()
        table = 0xD6FF9C
        self.assertEqual(m.read(table + 0x194), 0x6A47F0)
        self.assertEqual(m.read(table + 0x170), 0x4ABA40)
        from unicorn.x86_const import UC_X86_REG_EBX, UC_X86_REG_ESI, UC_X86_REG_ESP
        obj, vtable, msg, bus = (m.manager + i * 0x1000 for i in range(4))
        m.write(obj, vtable, 0, 0xF000, 1)
        m.write(vtable + 0x16C, vtable + 0x400, m.read(table + 0x170))
        m.write(vtable + 0x40, vtable + 0x410, vtable + 0x420)
        for off in (4, 8, 12):
            m.cpu.mem_write(vtable + 0x3F0 + 4 * off, bytes([0x8B, 0x41, off, 0xC3]))
        # 仅把消息构造和发送出口导向可查的缓存，三次实参与 +1BC 仍由原指令产生。
        m.write(0x108C6E8, msg)
        m.write(0x114F928, bus)
        m.write(msg, vtable + 0x500)
        m.write(bus, vtable + 0x500)
        m.write(vtable + 0x508, vtable + 0x430)
        m.cpu.mem_write(vtable + 0x430, bytes.fromhex("8b442404894104c20800"))
        m.write(vtable + 0x524, vtable + 0x440)
        m.cpu.mem_write(vtable + 0x440, bytes.fromhex("8b4424048b510c83410c048902c20400"))
        m.write(vtable + 0x544, vtable + 0x460)
        m.cpu.mem_write(vtable + 0x460, bytes.fromhex("8b44240c894104c21000"))
        for mine, owner, sent, publish in [(0, 0, 0, False), (9, 10, 0, False), (9, 9, 0, True), (9, 9, 1, False)]:
            m.write(0x10DC134, mine)
            m.write(obj + 4, owner)
            m.write(obj + 0x1BC, sent)
            m.write(msg + 4, 0, 0, msg + 0x100)
            m.write(bus + 4, 0)
            for reg, value in [(UC_X86_REG_ESI, obj), (UC_X86_REG_EBX, 0), (UC_X86_REG_ESP, m.stack)]:
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(0x6A4C52, 0x4ABA67, count=500)
            self.assertEqual(m.read(obj + 0x1BC), sent or publish)
            self.assertEqual(m.read(msg + 4), 0x17 if publish else 0)
            self.assertEqual(m.read(bus + 4), obj if publish else 0)
            if publish:
                self.assertEqual((m.read(msg + 0x100), m.read(msg + 0x104)), (0xF000, 1))

    def test_baekho_orb_lifetime(self):
        """核对 24021 虚表、PTL 失效前的控制席检查和 +170(0) 请求，避免观察席自行回收。"""
        m = OriginalGameWindows()
        table = 0xD70334
        self.assertEqual(m.read(table + 0x20), 0x6A5C40)
        self.assertEqual(m.read(table + 0x194), 0x4AAE90)
        self.assertEqual(m.read(table + 0x170), 0x4ABA40)
        for site, target in [(0x4AAEDA, 0x4A8E70), (0x4ABA62, 0x4A5DD0)]:
            self.assertEqual(bytes(m.cpu.mem_read(site, 5)), b"\xe8" + struct.pack("<i", target - site - 5))
        self.assertEqual(bytes(m.cpu.mem_read(0x4AAEFF, 6)), bytes.fromhex("ff9070010000"))

    def test_oppression_mob_rates(self):
        """6A2800 只查普通怪物的 1、2、3 和模板名，地狱标签不能遮蔽这些类别。"""
        m = OriginalGameWindows()
        src, target = m.manager, m.manager + 0x1000
        table = target + 0x3000
        static, levels = self.columns(39)
        m.write(src + 0x8A4, *static[2:5])
        m.write(target, table)
        m.write(table + 0x2C, table + 0x700)
        m.write(table + 0x630, table + 0x740)
        m.cpu.mem_write(table + 0x700, bytes.fromhex("8b4108c20400"))
        m.cpu.mem_write(table + 0x740, bytes.fromhex("8b4104c3"))
        # 仅转交两个原参并把原函数的 ST(0) 写为浮点数。
        wrapper, result = table + 0x800, table + 0x900
        m.cpu.mem_write(wrapper, bytes.fromhex("ff742408ff742408b8") + struct.pack("<I", 0x6A2800)
                        + bytes.fromhex("ffd0d91d") + struct.pack("<I", result) + bytes.fromhex("c20800"))
        for mob, named, kind, rate in [(1, 0, 1, static[2]), (1, 0, 2, static[2]), (1, 1, 3, static[3]),
                                       (1, 0, 3, static[4]), (1, 0, 6, 100), (1, 0, 8, 100), (0, 1, 3, 100)]:
            m.write(target + 4, named, mob)
            m.write(target + 0x2268, kind)
            m.write(target + 0x26BC, 1)
            for value in levels[1:4]:
                bits = struct.unpack("<I", struct.pack("<f", value * 0.1))[0]
                m.call(wrapper, src, bits, target)
                actual, = struct.unpack("<f", m.cpu.mem_read(result, 4))
                self.assertAlmostEqual(actual, value * 0.1 * rate / 100, places=5)

    def test_baekho_heading(self):
        """6A3EF0 对垂直连线保持当前朝向，普通连线面向目标。"""
        m = OriginalGameWindows()
        src, target = m.manager, m.manager + 0x1000
        table = target + 0x3000
        m.write(src, table)
        m.write(target, table)
        m.write(table + 0x98, table + 0x700)
        m.write(table + 0xCC, table + 0x740)
        m.cpu.mem_write(table + 0x700, bytes.fromhex("8b4104c3"))
        m.cpu.mem_write(table + 0x740, bytes.fromhex("8b4108c3"))
        for right in (0, 1):
            m.write(src + 4, 300, right)
            for x, facing in [(299, 0), (300, right), (301, 1)]:
                m.write(target + 4, x)
                self.assertEqual(m.call(0x6A3EF0, src, target), facing)

    def test_hyunmoo_concurrent_captors(self):
        """执行 6AAC00 的附加遍历及 6AB724 对同号、前号、后号的状态请求分支。"""
        from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_ESP
        m = OriginalGameWindows()
        self.assertEqual(m.read(0xD6FBDC + 0x44), 0x408880)
        self.assertEqual(m.read(0xD6FBDC + 0x48), 0x408890)
        src, other, target = m.manager, m.manager + 0x1000, m.manager + 0x2000
        hold, rival = target + 0x400, target + 0x500
        group, entries, table = target + 0x600, target + 0x700, target + 0x1000
        # 受体上两份同类型附加。替换 RTTI、活动标志、编号取值和最终的请求传递。
        m.cpu.mem_write(0xC5BA03, bytes.fromhex("8b442404c3"))
        methods = {0x3E8: "8b4108c3", 0x68: "8b410cc3", 0x44: "8b4110c3",
                   0x2A0: "8b442404894120c21400"}
        for i, (slot, code) in enumerate(methods.items()):
            entry = table + 0x800 + i * 32
            m.write(table + slot, entry)
            m.cpu.mem_write(entry, bytes.fromhex(code))
        m.write(src, table, 0, 0, 1, 7)
        m.write(src + 0x8CC, hold)
        m.write(target, table, 0, group, 1)
        m.write(hold, table, target, 0, 1)
        m.write(hold + 0x70, src)
        m.write(rival, table, target, 0, 1)
        m.write(rival + 0x70, other)
        m.write(entries, hold, rival)
        m.write(group + 4, entries, entries + 4)
        output = m.stack - 16
        self.assertEqual(m.call(0x6AAC00, src, target, output) & 0xFF, 0)
        m.write(group + 8, entries + 8)
        for number, state in [(6, 6), (7, 6), (8, 0)]:
            m.write(other, table, 0, 0, 1, number)
            self.assertEqual(m.call(0x6AAC00, src, target, output) & 0xFF, 1)
            self.assertEqual(m.read(output), other)
            m.write(src + 0x20, 0)
            m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESI, src)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 0x100)
            m.cpu.emu_start(0x6AB724, 0x6AB8C9, count=100)
            self.assertEqual(m.read(src + 0x20), state)

    def test_hyunmoo_receiver(self):
        """执行受体 5E2220，检查扑咬和停住时的相对位置、受阻、朝向、高度及挣脱许可。"""
        m = OriginalGameWindows()
        hold, src, target = m.manager, m.manager + 0x1000, m.manager + 0x2000
        table = target + 0x3000
        m.write(hold + 4, target)
        m.write(hold + 0x70, src)
        # 用同一个虚表存取坐标、动作、状态和许可，5E2220 及 449870 跑原逻辑。
        methods = {
            0x23C: "8b4118c3", 0x130: "31c0c3",
            0x100: "8b4114c3", 0x80: "8b442404c20400",
            0x494: "8b44240489411cc20400", 0xB8: "8b4120c20c00",
            0x98: "8b4104c3", 0x9C: "8b4108c3", 0xA0: "8b410cc3",
            0x88: "8b5424048b44240889449104c20800",
            0xCC: "8b4110c3", 0xC8: "8b442404894110c20400",
            0x2FC: "c20800", 0x52C: "c20400",
        }
        for i, (slot, code) in enumerate(methods.items()):
            entry = table + 0x800 + i * 32
            m.write(table + slot, entry)
            m.cpu.mem_write(entry, bytes.fromhex(code))
        for facing in [0, 1]:
            for x in [280, 320]:
                for z in [5, 20]:
                    for free in [0, 1]:
                        m.write(src, table, 300, 200, 10, facing, 7)
                        m.write(target, table, x, 180, z, facing, 0, 0, 0, free)
                        m.write(hold + 0x74, 0x100)
                        m.call(0x5E2220, hold)
                        self.assertEqual(m.read(target + 0x10), facing)
                        m.write(target + 0x18, 9)
                        m.call(0x5E2220, hold)
                        dest = max(x, 300) if facing else min(x, 300)
                        self.assertEqual(m.read(target + 4), dest if free else x)
                        self.assertEqual(m.read(target + 8), 199 if free else 180)
                        self.assertEqual(m.read(target + 12), min(z, 10))
                        self.assertEqual(m.read(target + 16), 1 - facing)
                        self.assertEqual(m.read(hold + 0x74), 0x100 + (1 - free))
                        self.assertEqual(m.read(target + 0x1C), 0)
                        m.write(src + 0x14, 9)
                        m.write(target + 0x20, 1)
                        m.call(0x5E2220, hold)
                        self.assertEqual(m.read(target + 4), 300 if free else x)
                        self.assertEqual(m.read(target + 0x1C), 1)
                        self.assertEqual(m.read(hold + 0x74), 1 - free)

    def test_hyunmoo_detach(self):
        """5E24D0 松口时保留站位，清除输入和附着锁定，仅由状态九返回待机。"""
        m = OriginalGameWindows()
        hold, target, table = m.manager, m.manager + 0x1000, m.manager + 0x3000
        m.write(hold + 4, target)
        # 留空移动虚表以捕获意外的位置写入，+2A0 等仅记录原函数请求的参数。
        for i, (slot, code) in enumerate({
            0x23C: "8b4104c3", 0x2A0: "8b442404894108c21400",
            0x2FC: "8b44240489410c8b442408894110c20800",
            0x52C: "8b442404894114c20400", 0x494: "8b442404894118c20400",
        }.items()):
            entry = table + 0x800 + i * 32
            m.write(table + slot, entry)
            m.cpu.mem_write(entry, bytes.fromhex(code))
        for state in (4, 9):
            m.write(target, table, state, 255, 1, 1, 0, 1)
            m.call(0x5E24D0, hold, 0)
            self.assertEqual(m.read(target + 8), 0 if state == 9 else 255)
            self.assertEqual([m.read(target + i) for i in (12, 16, 20, 24)], [0, 0, 1, 0])

    def test_hyunmoo_hold(self):
        """执行 6AA850 的优先级、等级时长、输入计数与松口扣时。ANI 长度由测试边界输入。"""
        m = OriginalGameWindows()
        src, target = m.manager, m.manager + 0x1000
        table = target + 0x3000
        static, levels = self.columns(69)
        m.write(src + 0x894, *static[6:11], static[11] // 3)
        m.write(src + 0x8B0, levels[1])
        m.write(src + 0xF4, table + 0x2000)
        m.write(target, table)
        m.write(table + 0x2C, table + 0x700)
        m.write(table + 0x630, table + 0x740)
        m.cpu.mem_write(table + 0x700, bytes.fromhex("b801000000c20400"))
        m.cpu.mem_write(table + 0x740, bytes.fromhex("8b4104c3"))
        m.cpu.mem_write(0xAD6F00, bytes.fromhex("b864000000c20400"))
        m.write(0x108D90C, 1)
        for kind, named, hell, rate in [(0, 0, 0, 100), (1, 0, 0, static[6]), (2, 0, 0, static[6]),
                                       (6, 0, 0, static[6]), (7, 0, 0, static[6]), (3, 0, 0, static[8]),
                                       (8, 0, 0, static[8]), (3, 1, 0, static[7]), (3, 1, 1, static[9])]:
            m.write(target + 4, named)
            m.write(target + 0x2268, kind)
            m.write(target + 0x26BC, hell)
            base = levels[1] * rate // 100
            self.assertEqual(m.call(0x6AA850, src, target, 0), max(0, base - 100))
            self.assertEqual(m.call(0x6AA850, src, target, static[11] // 3), max(0, base * static[10] // 100 - 100))


if os.environ.get("DNF_EXORCIST_FRAMES"):
    class ExorcistFrames(unittest.TestCase):
        """可选读取同一轮 exorcist_fields_party_touch 生成的原画布，避免复用固定行宽。"""

        def test_child_frames(self):
            """预警和落雷位置相同，落雷会进入上边缘。两只白虎在切换后发射独立的球。"""
            from test_ui_runtime import png
            root = Path(os.environ["DNF_EXORCIST_FRAMES"])
            frames = {}
            for skill, stage in [(40, "child-48012"), (40, "child-24013"), (70, "active"), (70, "child-24021")]:
                path, = root.glob(f"1067-*-field-{skill}-{stage}.png")
                w, h, rows = png(path)
                self.assertEqual((w, h), (1067, 480))
                frames[stage] = rows
            self.assertNotEqual(frames["child-48012"][0], frames["child-24013"][0])
            self.assertNotEqual(frames["active"], frames["child-24021"])

        def test_field_frames(self):
            """独立解码 32 帧。校验两种视口、各阶段的帧差和面向场地的一侧。"""
            from test_ui_runtime import png
            root = Path(os.environ["DNF_EXORCIST_FRAMES"])
            for width in [854, 1067]:
                for skill in [39, 40, 69, 70]:
                    with self.subTest(width=width, skill=skill):
                        frames = {}
                        for stage in ["start", "entry", "active", "exit"]:
                            path, = root.glob(f"{width}-*-field-{skill}-{stage}.png")
                            w, h, rows = png(path)
                            self.assertEqual((w, h), (width, 480))
                            self.assertTrue(all(len(row) == width * 3 for row in rows))
                            frames[stage] = rows
                        self.assertEqual(len({hashlib.sha256(b"".join(rows)).digest()
                                              for rows in frames.values()}), 4)
                        # 两名角色之间的着装和施法差异不能代替前方的场地表现。
                        region = slice(3 * (width * 3 // 4), None) if width == 854 else slice(0, 3 * (width // 2))
                        pairs = list(zip(frames["start"], frames["active"]))
                        self.assertTrue(any(a[region] != b[region] for a, b in pairs))
                        if width == 854 and skill == 39:
                            self.assertTrue(any(a[-3:] != b[-3:] for a, b in pairs))


if __name__ == "__main__":
    unittest.main()
