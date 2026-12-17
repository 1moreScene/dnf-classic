"""用本地同版指令和归档独立检查 MOB 的等级字段、能力分派与掉落资源。"""
import hashlib
import json
import re
import struct
import unittest
from pathlib import Path

from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX,
                               UC_X86_REG_ECX, UC_X86_REG_EDI, UC_X86_REG_ESI)

from test_monster_health import OriginalHealth
from reference_pvf import Archive

ROOT = Path(__file__).resolve().parents[1]


class Mob(unittest.TestCase):
    """原指令边界输入与 Rust monster::tests 和 battle::health 使用相同样本。"""

    def test_scaling_and_abilities(self):
        """隔离运行 92AC90 和 925B60，检查同级上界、带符号截断以及四个非 HP 字段。"""
        exe = ROOT / "raw-exe/DNF.exe"
        self.assertEqual(hashlib.sha256(exe.read_bytes()).hexdigest(),
                         "93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a")
        machine = OriginalHealth()
        for a, b, delta, count, expected in (
                (30, 40, -1, 0, 30), (30, 40, 0, 0, 40),
                (20, 9, 1, 3, 17), (-20, -9, 1, 3, -17)):
            result = machine.call(0x92ac90, 0, a, b, delta, count)
            self.assertEqual(result, expected & 0xffffffff)
        machine.field(machine.attr + 8, 1)
        machine.field(machine.attr + 16, 1.0)
        for offset in (0x238, 0x228, 0x258):
            machine.field(machine.attr + offset, 1000)
        machine.field(machine.attr + 0x150, 10)
        machine.modify([(0, 1, 150), (1, 0, -199), (11, 1, 50), (12, 0, 300)], False)
        self.assertEqual(machine.call(0x402180, machine.attr + 0x150), 13)
        self.assertEqual([machine.call(0x402180, machine.attr + offset)
                          for offset in (0x238, 0x228, 0x258)], [1499, 999, 499])

    def test_template_defaults(self):
        """直接执行 559390 的端点初始化和 4D7420 的 AI 参数写入，预填非零值避免假阳性。"""
        machine = OriginalHealth()
        machine.cpu.reg_write(UC_X86_REG_EBP, machine.stack + 0x800)
        machine.cpu.reg_write(UC_X86_REG_ESI, machine.mob)
        for offset in range(0x454, 0x6ac, 8):
            machine.field(machine.mob + offset, 123)
        machine.execute(0x55951d, 0x5598af)
        for offset in (0x5c4, 0x5cc, 0x5d4, 0x5dc, 0x5f4, 0x5fc):
            self.assertEqual(machine.call(0x402180, machine.mob + offset), 0)
        ai = machine.mob + 0x13c
        machine.cpu.reg_write(UC_X86_REG_ESI, ai)
        machine.execute(0x4d7428, 0x4d7433)
        machine.execute(0x4d74ee, 0x4d7521)
        self.assertEqual([machine.read(ai + n) for n in
                          (4, 8, 0x238, 0x23c, 0x240, 0x244, 0x248)],
                         [1000, 1000, 100, 100, 5000, 1500, 1500])

    def test_ai_random(self):
        """执行 542830 的条件与结果寄存逻辑，仅替换映射容器寻址和随机源。"""
        machine = OriginalHealth()
        machine.write(machine.mob, 0xd2f5bc)
        machine.write(0x10a2e7c, machine.tmp)
        # 53DFC0 返回键对应的四字节地址。92B830 从样本槽取一次固定输入。
        machine.cpu.mem_write(0x53dfc0, bytes.fromhex("8b4424040fb7008d0481c20400"))
        machine.cpu.mem_write(0x92b830, b'\xa1' + struct.pack('<I', machine.rows) + b'\xc3')
        last = machine.tmp + 0x20 + 7 * 4
        for kind, lower, roll, expected, stored in (
                (0, 70, 169, 1, 0), (0, 70, 170, 0, 0),
                (6, 10, 179, 1, 99), (6, 10, 180, 1, 10)):
            machine.write(machine.rows, roll)
            machine.write(last, 0)
            machine.write(machine.mob + 0x18, kind, 0)
            machine.cpu.mem_write(machine.mob + 0x38, struct.pack('<ff', lower, 100))
            self.assertEqual(machine.call(0x542830, machine.mob) & 255, expected)
            self.assertEqual(struct.unpack('<f', machine.cpu.mem_read(last, 4))[0], stored)
            if kind == 6:
                machine.write(machine.mob + 0x18, 11, 7)
                self.assertEqual(machine.call(0x542830, machine.mob) & 255, int(stored <= lower))

    def test_missing_ai(self):
        """542550 初始化结果、类型和子节点，缺少脚本时 542D10 仍从原槽取 -1。"""
        m = OriginalHealth()
        m.write(m.mob, 0xd2f5bc, 0)
        m.cpu.reg_write(UC_X86_REG_ECX, m.mob)
        m.execute(0x542550, 0x542575)
        m.write(m.mob + 0x44, -1)
        self.assertEqual(m.call(0x542d10, m.mob), 0xffffffff)

    def test_ai_health(self):
        """用原函数交叉验证百分比临界值，当前值和上限分别寻址。"""
        machine = OriginalHealth()
        machine.write(machine.mob, 0xd2f5bc)
        machine.write(0x10a2e7c, machine.tmp)
        machine.cpu.mem_write(0x53dfc0, bytes.fromhex("8b4424040fb7008d0481c20400"))
        for current, maximum, threshold in [(7, 10, 70), (69, 100, 70), (71, 100, 70)]:
            for offset, value in [(0x20, current), (0x2c, maximum)]:
                machine.cpu.mem_write(machine.tmp + offset + 8, struct.pack('<f', value))
            machine.cpu.mem_write(machine.mob + 0x38, struct.pack('<f', threshold))
            for kind, expected in [(2, current * 100 >= threshold * maximum),
                                   (10, current * 100 <= threshold * maximum)]:
                machine.write(machine.mob + 0x18, kind, 2)
                self.assertEqual(machine.call(0x542830, machine.mob) & 255, expected,
                                 (current, maximum, threshold, kind))

    def test_hp_regeneration(self):
        """从本版 +5A4 两个端点执行到 +208 恢复率双副本写回，核对 Rust 的插值输入。"""
        m = OriginalHealth()
        m.base([[40, 1, 2, 3, 4, 1000, 6, 7, 8, 9, 10]], 0, 40, (30, 50))
        m.field(m.attr + 0x10, 1.)
        for index, value in enumerate([100, 300, 0, 0]):
            m.field(m.mob + 0x5a4 + index * 8, value)
        m.cpu.reg_write(UC_X86_REG_EBP, m.stack + 0x800)
        m.cpu.reg_write(UC_X86_REG_ESI, m.mob)
        m.execute(0x927bab, 0x927e48)
        self.assertEqual(m.call(0x402180, m.attr + 0x208), 200)

    def test_destroy_count(self):
        """只替换 +410 的 HP 写入函数，运行原始乘积、一次性标志及伤害返回分支。"""
        m = OriginalHealth()
        m.write(m.mob, m.table)
        m.write(m.table + 0x410, m.tmp)
        m.cpu.mem_write(m.tmp, bytes.fromhex("8b442404a3") + struct.pack("<I", m.rows)
                        + bytes.fromhex("c20c00"))
        for count, damage, expected in [(5, 1, 5), (3, 4, 12), (0, 7, 600), (9, 0, 600)]:
            m.write(m.mob + 0x23e0, count, damage, 0)
            for initial, result in [(600, expected), (2, 2)]:
                m.write(m.rows, initial)
                m.cpu.reg_write(UC_X86_REG_ESI, m.mob)
                m.execute(0x7ad8bf, 0x7ad8f7)
                self.assertEqual(struct.unpack("<I", m.cpu.mem_read(m.rows, 4))[0], result)
            m.cpu.reg_write(UC_X86_REG_EDI, 123)
            m.cpu.reg_write(UC_X86_REG_ESI, m.mob)
            m.execute(0x7ab631, 0x7ab63d)
            self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX), damage or 123)

    def test_cooltime(self):
        """运行槽位装载和计时比较，负数保留符号，缺省补零，等于时仍在冷却。"""
        machine = OriginalHealth()
        cpu = machine.cpu
        timers = machine.tmp + 0x1200
        cpu.reg_write(UC_X86_REG_EBP, machine.stack + 0x800)
        cpu.reg_write(UC_X86_REG_EBX, machine.obj)
        machine.write(machine.stack + 0x808, machine.mob)
        machine.write(machine.mob + 0x130, machine.rows, machine.rows + 8)
        machine.write(machine.rows, 5, 0xffffffff)
        machine.write(machine.obj + 0x2bc8, timers)
        for index, expected in enumerate((5, 0xffffffff, 0)):
            cpu.reg_write(UC_X86_REG_ESI, index)
            addr = timers + index * 4
            machine.write(addr, 123)
            machine.execute(0x5144c0, 0x514510)
            self.assertEqual(machine.read(addr), expected)
            for elapsed in (0, 5, 6):
                cpu.reg_write(UC_X86_REG_ECX, addr)
                cpu.reg_write(UC_X86_REG_EAX, elapsed)
                ready = elapsed > expected or expected == 0xffffffff
                machine.execute(0x50d86b, 0x50d873 if ready else 0x50d8ff)

    def test_tag_documentation(self):
        """对照清单的原始拼写，防止重新生成时遗漏已核对的说明。"""
        base = ROOT / "docs/pvf-script"
        for ext in ("mob", "ai"):
            data = json.loads((base / f"{ext}-meanings.json").read_bytes())
            lines = (base / f"generated/types/{ext}.md").read_text(encoding="utf8").splitlines()
            table = {line.split(" | ")[0][2:]: line.split(" | ")[-1][:-2]
                     for line in lines if line.startswith("| [")}
            if ext == "mob":
                self.assertEqual(len(table), 217)
                self.assertEqual(data.keys(), table.keys())
            for key, explanation in data.items():
                self.assertEqual(table[key], explanation, key)

    def test_drop_images(self):
        """逐个检查普通地图 MOB 的追加掉落 ID 与现有客户端场地图集，包含列表后的独立行。"""
        root = ROOT / 'dnf-client'
        archive = Archive.open(root / 'Script.pvf')
        manifests = [json.loads((root / f"{name}-resources.json").read_bytes()) for name in
                     ("dungeon-monsters", "town", "town-area", "town-object", "town-player",
                      "game-ui", "ui", "dungeon", "dungeon-maps", "job")]
        images = {image for manifest in manifests for image in manifest["image_candidates"]}
        ids = set()
        for path in manifests[0]["scripts"]:
            if not path.lower().endswith(".mob"):
                continue
            script = re.sub(rb'//[^\r\n]*', b'', archive.read(path))
            for tag, values in re.findall(rb'(?ms)^\[([^\]]+)\](.*?)(?=^\[|\Z)', script):
                if tag in (b"common champion drop item", b"super champion drop item", b"list"):
                    ids.update(map(int, values.split()[::2]))
                if tag in (b"independent drop", b"/list"):
                    ids.update(map(int, values.split()[::11]))
        self.assertIn(3171, ids)
        stack = {int(i): "stackable/" + name for i, name in re.findall(
            r"(\d+)\s+`([^`]+)`", archive.read("stackable/stackable.lst").decode("cp949", "replace"))}
        for item in sorted(ids - {0}):
            script = archive.read(stack[item])
            tag = b"field image" if b"[field image]" in script else b"icon"
            image = re.search(rb"\[" + tag + rb"\]\s+`([^`]+)`", script)[1]
            self.assertIn("sprite/" + image.decode("cp949").lower(), images, item)

