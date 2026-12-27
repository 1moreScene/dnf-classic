"""第一、第二脊椎的艾力斯与树怪。独立检查攻击表、横向距离以及树魔扎根种类和槽开关。"""
import re
import unittest

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_EBP, UC_X86_REG_EBX, UC_X86_REG_ECX,
                               UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP)
from test_sky_dragon import ROOT, scene
from reference_ani import parse
from audit_box_monsters import Archive, load_sources
from audit_skycastle_expellers import registry
from monster_condition_callbacks import Conditions


class SpineJungle(unittest.TestCase):
    """保留原 EXE 条件和 96 字节攻击行，场景回调和加密字段写入作为执行边界。"""

    def test_slots(self):
        """原版和安装档的 MOB、攻击概率、初始开关、范围和 ANI 完全一致。"""
        source = Archive.open(load_sources()["client"] / "Script.pvf")
        installed = Archive.open(ROOT / "dnf-client/Script.pvf")
        mobs = registry(source, "monster")
        for index, rows in {
            201: {1: [30, 0, 0, 1, 300, 0, 100, 0, 50, 0, 50, 0]},
            500: {1: [30, 0, 0, 1, 200, 0, 0, 0, 20, 0, 20, 0], 2: [0]*12},
            501: {1: [0]*12, 2: [30, 0, 0, 1, 200, 0, 0, 0, 20, 0, 20, 0],
                  3: [0, 0, 0, 0, 300, 0, 50, 0, 80, 0, 80, 0],
                  4: [70, 0, 0, 0, 400, 0, 50, 0, 80, 0, 80, 0]},
        }.items():
            path = mobs[index]
            raw = source.read(path)
            self.assertEqual(raw, installed.read(path))
            text = raw.decode("cp949", "replace")
            values = list(map(int, text.split("[attack kind]")[1].split("[/attack kind]")[0].split()))
            motions = re.findall(r"`([^`]*)`", text.split("[attack motion]")[1].split("[/attack motion]")[0])
            if index != 201:
                self.assertNotIn("[cooltime]", text)
                self.assertNotIn("[counter", text)
                self.assertEqual(motions[1], motions[2])
                self.assertTrue(motions[1].endswith("/TryGrab.ani"))
            for slot, row in rows.items():
                self.assertEqual(values[slot*12:(slot+1)*12], row, (index, slot))
                ani = path.rsplit("/", 1)[0] + "/" + motions[slot].lower()
                self.assertEqual(source.read(ani), installed.read(ani))
                if slot == 1:
                    boxes = [(i, b["value"]["value"])
                             for i, f in enumerate(parse(source.read(ani))["frames"])
                             for b in f["boxes"] if b["code"] == 15]
                    if index == 201:
                        self.assertEqual(boxes, [(2, [-20, -10, 27, 78, 20, 47]),
                                                 (4, [-10, -10, 42, 96, 20, 66])])
                    else:
                        self.assertEqual(boxes, [(5, [340, -10, 15, 117, 20, 67]),
                                                 (6, [297, -10, 19, 91, 20, 71]),
                                                 (7, [309, -10, 21, 81, 20, 66])])

    def test_tree_range(self):
        """81A010 的 280 门只覆盖原槽 1 和 2 的开关，保留每个槽独立的抽取概率。"""
        m, obj, _, _, _ = scene()
        vt, target, rows = 0xe30114, 0x2020000, 0x2030000
        m.write(obj, vt, 500)
        m.write(obj + 0x2430, target)
        m.write(obj + 0x2610, rows, rows + 5 * 96)
        m.cpu.mem_write(m.read(vt + 0x98), bytes.fromhex("8b 41 04 c3"))
        # 把传给 404540 的原值存到各行首字，便于区分未触碰与明确关闭。
        m.cpu.mem_write(0x404540, bytes.fromhex("8b 44 24 04 8b 00 89 01 c2 04 00"))
        for root in [0, 1, 2]:
            m.write(obj + 0x3008, root)
            for delta in [-281, -280, 280, 281]:
                m.write(target, vt, 500 + delta)
                for i in range(5):
                    m.write(rows + i*96, 9)
                m.call(0x81a010, obj)
                expected = 9 if root else int(abs(delta) > 280)
                self.assertEqual([m.read(rows+i*96) for i in range(5)], [9, expected, expected, 9, 9])

    def test_hp_callbacks(self):
        """500DD0 的前后回调分别覆盖速度倍率和攻击行首列，目标开关均不变。"""
        machine = Conditions()
        changes = []

        def record(cpu, address, size, user):
            """保留 7A6880 返回的能力表偏移、浮点位模式及加减操作。"""
            base = cpu.reg_read(UC_X86_REG_ECX) - machine.manager - 0xc000
            ptr = machine.read(cpu.reg_read(UC_X86_REG_ESP) + 4)
            changes.append((base, machine.read(ptr), address))

        for pc in (0x46f410, 0x46f2f0):
            machine.cpu.hook_add(UC_HOOK_CODE, record, begin=pc, end=pc)
        for vt in (0xe30114, 0xe3081c):
            self.assertEqual(machine.read(vt + 0x368), 0x7a6880)
            for offset, op, call in [(0x6e0, "/", 0x46f410), (0x6e4, "*", 0x46f2f0)]:
                for hp in [-2, 0, 2]:
                    for allies in [-2, 0, 1, 2]:
                        changes.clear()
                        _, rates, switches, _ = machine.execute(machine.read(vt + offset), hp, allies)
                        self.assertFalse(switches)
                        self.assertEqual([r[:4] for r in rates], [(1, 0, op, 0x40000000)] if hp == 0 else [])
                        self.assertEqual(changes, [(0x230, 0x3f800000, call)] if hp == 0 and vt == 0xe30114 else [])

    def test_root_kind(self):
        """81B630 与 81B650 共用 81B540。只有树魔须低于半血，且只传种类二。"""
        for index, vt in [(500, 0xe30114), (501, 0xe3081c)]:
            for hp in [499, 500, 501]:
                m, obj, _, calls, stub = scene()
                m.write(obj, vt)
                stub(0x81b000)
                stub(0x818e30, 2)
                stub(m.read(vt+0x240), 0, hp)
                stub(m.read(vt+0x244), 0, 1000)
                stub(0x81b540, 2)
                m.call(m.read(vt+0x60c), obj)
                self.assertEqual([c[1:] for c in calls if c[0] == 0x81b540],
                                 [(1, 30)] if index == 500 else [(2, 300)] if hp < 500 else [])

    def test_cast_flags(self):
        """81A86B 直接执行读条后的开关写入。种类二不写 3、4，初始关闭仍保留。"""
        m, obj, _, _, _ = scene()
        rows = 0x2030000
        m.write(obj + 0x2610, rows)
        m.cpu.mem_write(0x404540, bytes.fromhex("8b 44 24 04 8b 00 89 01 c2 04 00"))
        for kind in [1, 2]:
            for i in range(5):
                m.write(rows + i*96, 9)
            m.write(obj + 0x3064, kind)
            for reg, value in [(UC_X86_REG_EBP, m.stack), (UC_X86_REG_ESP, m.stack-0x100),
                               (UC_X86_REG_EAX, 0), (UC_X86_REG_EBX, 0),
                               (UC_X86_REG_ESI, obj), (UC_X86_REG_EDI, 1)]:
                m.cpu.reg_write(reg, value)
            m.cpu.emu_start(0x81a86b, 0x81a8e8, count=100)
            self.assertEqual([m.read(rows+i*96) for i in range(5)], [0, 0, 0] + ([1, 1] if kind == 1 else [9, 9]))


if __name__ == "__main__":
    unittest.main()
