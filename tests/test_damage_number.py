"""复核 Citris-60 命中显示和即时攻击，执行原构造器分支及 Rust 离屏、组队测试。"""
import hashlib
import struct
import subprocess
import sys
import unittest
from pathlib import Path

from unicorn import Uc, UC_ARCH_X86, UC_MODE_32
from unicorn.x86_const import UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_ESI, UC_X86_REG_EBX, UC_X86_REG_EDI

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from exe_disasm import load_pe
from npk_img_probe import EXE_HASH
from reference_pvf import Archive
from reference_ani import parse


class DamageNumber(unittest.TestCase):
    """只读原始映像和本机素材，禁止启动或修改来源客户端。"""

    def test_passive_attack_success(self):
        """运行 4AA6D0 末段。替代外部查询，记录原指令向装备传递的事件、受体、物件和攻击资料。"""
        from unicorn import UC_HOOK_CODE
        from unicorn.x86_const import UC_X86_REG_ESP
        raw, _, _, off = load_pe(ROOT / "raw-exe/DNF.exe")
        self.assertEqual(hashlib.sha256(raw).hexdigest(), EXE_HASH)
        for table in (0xD11AD4, 0xD63634, 0xD4CB04):
            self.assertEqual(struct.unpack_from("<I", raw, off(table + 0x268))[0], 0x4AA6D0)
        cpu = Uc(UC_ARCH_X86, UC_MODE_32)
        cpu.mem_map(0x200000, 0x8000)
        for page in (0x4AA000, 0x402000, 0x438000, 0x4A8000, 0xF14000, 0x1091000):
            cpu.mem_map(page, 4096)
        cpu.mem_write(0x4AA888, raw[off(0x4AA888):off(0x4AA9BD)])
        cpu.mem_write(0xF14264, raw[off(0xF14264):off(0xF14264) + 4])
        obj, owner, item, atk, table = 0x201000, 0x202000, 0x203000, 0x204000, 0x205000
        frame, target, contact = 0x207000, 0x201800, 0x202800
        for ptr in (obj, owner, item):
            cpu.mem_write(ptr, struct.pack("<I", table))
        # 外部函数返回测试给定的 ATK、创建者、类型判定、控制权和装备槽。数值读取只返回明文输入。
        cpu.mem_write(0x402180, bytes.fromhex("8b 01 c3"))
        cpu.mem_write(0x438B60, bytes.fromhex("d9 01 c3"))
        cpu.mem_write(0x4A8E70, bytes.fromhex("8b 41 08 c3"))
        for slot, code in [(0x1A8, "8b 41 04 c3"), (0x2B8, "8b 41 08 c3"),
                           (0x37C, "c3"), (0x2C, "8b 41 04 c2 04 00"),
                           (0x44C, "8b 41 0c c2 04 00"), (0x1D0, "c2 18 00"), (0xD0, "c2 14 00")]:
            cpu.mem_write(table + slot, struct.pack("<I", 0x206000 + slot))
            cpu.mem_write(0x206000 + slot, bytes.fromhex(code))
        calls = []

        def record(uc, address, _size, _data):
            """记录压栈后的参数及原生装备回调范围。"""
            count = 6 if address == 0x4AA967 else 5
            args = struct.unpack("<" + "I" * count, uc.mem_read(uc.reg_read(UC_X86_REG_ESP), 4 * count))
            calls.append((args, uc.mem_read(0x1091F90, 1)[0]))

        for call in (0x4AA967, 0x4AA99A):
            cpu.hook_add(UC_HOOK_CODE, record, begin=call, end=call)
        for weapon, damage, absolute, blocked in [
            (1, 0., 0, None), (0, 0.5, 0, None), (0, 0., 1, None),
            (0, 0., 0, "empty"), (0, -1., -1, "negative"),
            *((1, 1., 1, reason) for reason in ("equipment", "atk", "stuck", "owner", "type", "control")),
        ]:
            calls.clear()
            cpu.reg_write(UC_X86_REG_ESI, obj)
            cpu.reg_write(UC_X86_REG_EBP, frame)
            cpu.reg_write(UC_X86_REG_ESP, frame - 0x80)
            cpu.mem_write(frame + 8, struct.pack("<III", target, contact, blocked == "stuck"))
            cpu.mem_write(obj + 4, struct.pack("<II", 0 if blocked == "atk" else atk,
                                               0 if blocked == "owner" else owner))
            cpu.mem_write(obj + 0x514, bytes([blocked == "equipment"]))
            cpu.mem_write(owner + 4, struct.pack("<III", blocked != "type", blocked != "control", item))
            cpu.mem_write(atk, struct.pack("<f4xi16xI", damage, absolute, weapon))
            cpu.emu_start(0x4AA888, 0x4AA9BD, count=3000)
            self.assertEqual(calls, [] if blocked else [
                ((0, target, 0, obj, contact, 0), 0), ((target, contact, 0, 1, atk), 1)
            ] * 23, blocked)
            self.assertEqual(cpu.mem_read(0x1091F90, 1)[0], 0)

    def test_equipment_source(self):
        """核对即时命中的注销请求，执行 944B49 的来源比较。来源查找结果是显式输入。"""
        raw, _, _, off = load_pe(ROOT / "raw-exe/DNF.exe")
        self.assertEqual(hashlib.sha256(raw).hexdigest(), EXE_HASH)
        table = struct.unpack_from("<I", raw, off(0x5F0A86) + 2)[0]
        self.assertEqual(table, 0xD56F7C)
        for slot, entry in [(0x268, 0x6BE880), (0x170, 0x4ABA40),
                            (0x374, 0x6BE9D0), (0x2B8, 0x43EE30)]:
            self.assertEqual(struct.unpack_from("<I", raw, off(table + slot))[0], entry)
        self.assertEqual(raw[off(0x6BE88F):off(0x6BE89B)],
                         bytes.fromhex("8b 06 6a 00 8b ce ff 90 70 01 00 00"))
        self.assertEqual(raw[off(0x4A5E05):off(0x4A5E09)], bytes.fromhex("6a 02 6a 17"))
        cpu = Uc(UC_ARCH_X86, UC_MODE_32)
        for page in (0x944000, 0x10DC000, 0x200000):
            cpu.mem_map(page, 4096)
        cpu.mem_write(0x944B49, raw[off(0x944B49):off(0x944B71)])
        cpu.reg_write(UC_X86_REG_EBP, 0x200400)
        cpu.mem_write(0x10DC134, struct.pack("<I", 1))
        cpu.mem_write(0x200400 - 0x28, struct.pack("<I", 2))
        from unicorn.x86_const import UC_X86_REG_ECX
        for source in (0, 1, 3):
            for critical in (0, 1):
                cpu.reg_write(UC_X86_REG_EDI, source)
                cpu.mem_write(0x20040B, bytes([critical]))
                cpu.emu_start(0x944B49, 0x944B71)
                self.assertEqual(cpu.reg_read(UC_X86_REG_ECX), (source == 1) | (critical << 4))

    def test_original_constructor(self):
        """直接运行 4A537E 至 4A541D，覆盖符号、上界和全部标志组合。"""
        raw, _, _, off = load_pe(ROOT / "raw-exe/DNF.exe")
        self.assertEqual(hashlib.sha256(raw).hexdigest(), EXE_HASH)
        self.assertEqual(struct.unpack_from("<I", raw, off(0xFCA498))[0], 30)
        cpu = Uc(UC_ARCH_X86, UC_MODE_32)
        cpu.mem_map(0x4A5000, 4096)
        cpu.mem_map(0x200000, 4096)
        cpu.mem_write(0x4A537E, raw[off(0x4A537E):off(0x4A541D)])
        cpu.reg_write(UC_X86_REG_EBP, 0x200400)
        cpu.reg_write(UC_X86_REG_ESI, 0x200500)
        cpu.reg_write(UC_X86_REG_EBX, 0)
        for n in [-2147483648, -999999, -1, 0, 9, 1000000]:
            for f in range(64):
                cpu.mem_write(0x200408, struct.pack("<iI", n, f))
                cpu.emu_start(0x4A537E, 0x4A541D)
                base = 143 if f & 1 else 54 if f & 2 else 74 if f & 8 else 64 if f & 4 and n >= 0 else 44
                self.assertEqual(cpu.reg_read(UC_X86_REG_EDI), min(abs(n), 999999))
                self.assertEqual(struct.unpack("<I", cpu.mem_read(0x200408, 4))[0], base)
                self.assertEqual(struct.unpack("<I", cpu.mem_read(0x2003F0, 4))[0],
                                 1 if f & 16 else 2 if f & 32 else 0)

    def test_equipment_amount(self):
        """执行 46D386 的单位分支及有符号乘除，核对取整和溢出时的低 32 位。"""
        raw, _, _, off = load_pe(ROOT / "raw-exe/DNF.exe")
        self.assertEqual(hashlib.sha256(raw).hexdigest(), EXE_HASH)
        cpu = Uc(UC_ARCH_X86, UC_MODE_32)
        cpu.mem_map(0x46D000, 4096)
        cpu.mem_map(0x200000, 4096)
        cpu.mem_write(0x46D386, raw[off(0x46D386):off(0x46D3AB)])
        cpu.reg_write(UC_X86_REG_EBP, 0x200400)
        cpu.mem_write(0x200418, struct.pack("<I", 0x200500))
        for unit in [0, 1]:
            for base, amount in [(123, 5), (0, 100), (99, 1), (251, 20), (100000000, 30)]:
                cpu.mem_write(0x20040C, struct.pack("<i", unit))
                cpu.mem_write(0x200500, struct.pack("<i", base))
                cpu.reg_write(UC_X86_REG_EAX, amount)
                cpu.emu_start(0x46D386, 0x46D3AB)
                product = struct.unpack("<i", struct.pack("<I", (base * amount) & 0xFFFFFFFF))[0]
                expected = int(product / 100) if unit == 1 else amount
                self.assertEqual(struct.unpack("<i", cpu.mem_read(0x200410, 4))[0], expected)

    def test_original_assets(self):
        """独立检查目录偏移和 IMG 正文，确认 ANI 与 48081 取自相同 PVF。"""
        root = ROOT / "dnf-client"
        data = (root / "ImagePacks2/damage_critical.npk").read_bytes()
        self.assertEqual(struct.unpack_from("<iii", data, 16), (1, 316, 3206))
        self.assertEqual(hashlib.sha256(data[316:]).hexdigest(),
                         "6a06a7f898a739e709c0718b354f2ee01996680c7acec16935cb6c43e88119fb")
        pvf = Archive.open(root / "Script.pvf")
        equipment = pvf.read("equipment/equipment.lst").splitlines()
        for item, required, percent in [(b"27098", [], b"30"),
                                        (b"28011", [b"[my active status]", b"`blind`"], b"50")]:
            path = equipment[equipment.index(item) + 1].strip(b"`").decode("ascii")
            lines = pvf.read("equipment/" + path).splitlines()
            effect = lines.index(b"[add absolute damage]")
            self.assertEqual(lines[effect - 7 - len(required):effect + 5],
                             [b"[if]", *required, b"[attack success]", b"1", b"[/if]",
                              b"[then]", b"[target]", b"`enemy`", b"[add absolute damage]",
                              b"`all`", b"`%`", percent, b"[/then]"])
        ani = parse(pvf.read("common/hiteffect/animation/criticalhit.ani"))
        self.assertEqual(ani["image_paths"][0]["text"].lower(), "common/hiteffect/criticalhit.img")
        lst = pvf.read("passiveobject/passiveobject.lst").splitlines()
        self.assertIn(b"commonabsolutenonedamageitem.obj", lst[lst.index(b"48081") + 1].lower())
        self.assertIn(b"[ignore defense]", pvf.read("passiveobject/common/attackinfo/commonabsolutenonedamageitem.atk"))

    def test_runtime(self):
        """运行 Rust 的真实归档读取、控制端结算和逐帧离屏绘制。"""
        subprocess.run(["cargo", "test", "-p", "dnf-game", "-p", "dnf-client",
                        "--lib", "damage_number"], cwd=ROOT, check=True)


if __name__ == "__main__":
    unittest.main()
