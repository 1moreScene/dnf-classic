"""在首轮已扣血的槽中核对每个物件。主攻击命中不能证明子物件也已结算。"""
import hashlib
import os
import re
import unittest

from test_monster_object_recheck import (BASELINE, EVIDENCE, OUT, binary, direct, key,
                                         observed, replay, write_results)

REPORT = OUT / "followups"
RESULTS = EVIDENCE / "monster-object-followups.tsv"


def cases():
    """始终以首轮清单分组，和 164 个首轮未扣血的槽互补。"""
    return [r for r in observed(BASELINE) if r["受击复测整场观察到扣血"] == "1"]


class Followups(unittest.TestCase):
    """核验实际父子来源、原版受体许可及各组回放。"""

    def test_original(self):
        """从 56502 的发射动作追到 8332 的成功触发器及独立爆炸的攻击框和敌队许可。"""
        from audit_death_actions import registry, relative
        from reference_ani import parse
        from reference_pvf import Archive, CITRIS_SHA256
        from version_manifest import load_sources

        pvf = Archive.open(load_sources()["client"] / "Script.pvf")
        self.assertEqual(hashlib.sha256(pvf.data).hexdigest(), CITRIS_SHA256)

        def body(path):
            """归一化 PVF 的大小写与换行。"""
            return pvf.read(path).decode("cp949").lower().replace("\r", "")

        def linked(path, field):
            """按引用者所在目录解析一个具体标签。"""
            return relative(path, body(path).split(f"[{field}]\n", 1)[1].splitlines()[0].strip("`"))

        mobs = registry(pvf, "monster")
        mob = mobs[56502]
        action = re.search(r"`([^`]*shoot\.act)`", body(mob))
        self.assertIn("[create passiveobject]\n[index]\n8332\n", body(relative(mob, action[1])))
        objects = registry(pvf, "passiveobject")
        impact = body(linked(objects[8332], "basic action"))
        self.assertIn("[on attacksuccess]\n[do behavior]\n[me]\n0", impact)
        self.assertIn("[behavior]\n[create passiveobject]\n[index]\n22239\n[particle filename]\n``\n"
                      "[level]\n60\n[pos]\n0\n0\n60\n[/create passiveobject]\n[destroy]\n[/behavior]", impact)
        attack = body(linked(objects[22239], "attack info"))
        self.assertIn("[weapon damage apply]\n1\n[attack enemy]\n1", attack)
        frames = parse(pvf.read(linked(objects[22239], "basic motion")))["frames"]
        self.assertEqual([b["value"]["value"] for f in frames for b in f["boxes"] if b["code"] == 15],
                         [[-65, -45, -50, 130, 90, 100]])
        for index in (1030, 1042, 50091):
            powers = re.findall(r"`\[passive object index\]`\s+50590\s+`\[power\]`\s+(-?\d+)", body(mobs[index]))
            self.assertEqual(set(powers), {"0"}, index)
        for index in (8252, 8996):
            attack = body(linked(objects[index], "attack info"))
            self.assertIn("[weapon damage apply]\n1", attack)
            self.assertIn("[hit info]\n`[burn]`", attack)
        self.assertEqual(linked(objects[8996], "attack info"), linked(objects[8869], "attack info"))

    def test_inheritance(self):
        """执行原版的两次 +528/+47C 赋值、根来源查找和 4FEDBC 目标许可分支。"""
        from reference_passive_action import PassiveActionMachine
        from unicorn.x86_const import (UC_X86_REG_EAX, UC_X86_REG_ECX, UC_X86_REG_EDI,
                                       UC_X86_REG_ESI, UC_X86_REG_ESP)
        m = PassiveActionMachine()
        self.assertEqual(m.factory(8332), 0x610BEA)
        self.assertEqual(m.factory(22239), 0x614165)
        child = m.obj
        bullet, parent, target = [child + n for n in (0x8000, 0x10000, 0x18000)]
        # 5EE005 和 5EEDEF 分别写入 8332 通用类及 22239 爆炸类的虚表。
        m.write(bullet, m.read(0x5EE007))
        m.write(child, m.read(0x5EEDF1))
        m.write(parent, 0xDF48A4)
        m.write(target, 0xDF2044)
        m.write(parent + 0x1B90, m.slots + 0x80)
        m.write(0x108BDD8, m.slots)
        m.write(parent + 0x47C, 100)
        for source, result in [(parent, bullet), (bullet, child)]:
            m.write(m.stack, m.stop, source)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ECX, result)
            m.run(0x4AA360, 0x4AA389)
            self.assertEqual(m.read(result + 0x528), source)
            self.assertEqual(m.read(result + 0x47C), 100)
            self.assertEqual(m.read(m.read(result) + 0x248), 0x4FED50)
        m.write(m.stack, m.stop)
        m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
        m.cpu.reg_write(UC_X86_REG_ECX, child)
        m.run(m.read(m.read(child) + 0x2B4), m.stop)
        self.assertEqual(m.cpu.reg_read(UC_X86_REG_EAX), parent)
        # 隔离受保护整数存储。敌队玩家可命中，同队和来源本身均不得命中。
        m.cpu.mem_write(0x402180, bytes.fromhex("8b01 c3"))
        m.write(child + 0x258, 0, 0, 0, 0, 1)
        for victim, team, allowed in [(target, 0, True), (target, 100, False), (parent, 100, False)]:
            m.write(target + 0x47C, team)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESI, child)
            m.cpu.reg_write(UC_X86_REG_EDI, victim)
            m.run(0x4FEDBC, 0x4FEE44 if allowed else 0x4FEE9A)

    def test_explosion_end(self):
        """执行爆炸类 +194 尾部，动画未结束、已结束及无主体三种情况下核实 +170(0)。"""
        from reference_passive_action import PassiveActionMachine
        from unicorn.x86_const import UC_X86_REG_EBX, UC_X86_REG_ESI, UC_X86_REG_ESP
        m = PassiveActionMachine()
        table = m.read(0x5EEDF1)
        self.assertEqual(m.read(table + 0x194), 0x6B8940)
        self.assertEqual(m.read(table + 0x170), 0x4ABA40)
        m.write(m.obj, table)
        # 22239 是 basic motion。4A6B90 在没有当前 ACT 时直接从 +D8 取主动画。
        m.write(m.obj + 0x11C, 0)
        m.stub(0x4ABA40, 1, 1)
        for actor, flag, expected in [(0, 32, []), (m.action, 0, []), (m.action, 32, [[0]])]:
            m.write(m.obj + 0xD8, actor)
            m.write(m.action + 0x168, flag)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESI, m.obj)
            m.cpu.reg_write(UC_X86_REG_EBX, 0)
            m.log.clear()
            m.run(0x6B8A64, 0x6B8A97)
            self.assertEqual([args for pc, _, args in m.log if pc == 0x4ABA40], expected)

    def test_index(self):
        """验证首轮筛选、原槽顺序和两组场地的多里安双段命中。"""
        slots = list(map(key, cases()))
        self.assertEqual(len(set(slots)), 522)
        saved = observed(RESULTS)
        self.assertEqual([(r["序号"], *key(r)) for r in saved],
                         [(str(i), *k) for i, k in enumerate(slots, 1)])
        shot = saved[slots.index((56502, 0, 0))]
        for column in ("原场地直接扣血OBJ", "借用场地直接扣血OBJ"):
            self.assertEqual(shot[column], "8332,22239")

    @unittest.skipUnless(os.environ.get("MONSTER_OBJECT_FOLLOWUPS"), "全量复查首轮已扣血槽")
    def test_slots(self):
        """两组场地各保留五次单槽回放，核对逐件伤害和父子退出。"""
        rows = replay(binary(), cases(), REPORT)
        self.assertEqual(len(rows), 522)
        write_results(rows, REPORT / RESULTS.name)
        self.check_samples(rows)

    def check_samples(self, rows):
        """有直接伤害的物件逐个比对。其余 21 槽分别检查接触、延迟伤害声明和退出。"""
        special = {30022: 6, 50590: 4, 30028: 1, 8996: 2, 8252: 1, None: 7}
        for row, saved in zip(rows, observed(RESULTS), strict=True):
            self.assertEqual(len(row["samples"]), 10)
            self.assertEqual(row["slot"], key(saved))
            objects = [o for s in row["samples"] for o in s["lifetime"]]
            self.assertTrue(objects, row["slot"])
            for group, column in [(row["samples"][:5], "原场地直接扣血OBJ"),
                                  (row["samples"][5:], "借用场地直接扣血OBJ")]:
                expected = {int(n) for n in saved[column].split(",") if n != "-"}
                actual = set().union(*(direct(s) for s in group))
                self.assertFalse(expected - actual, (row["slot"], column, expected - actual))
            if saved["原场地直接扣血OBJ"] == saved["借用场地直接扣血OBJ"] == "-":
                self.assertFalse(any(o["live"] for o in objects), row["slot"])
                hits = [h for s in row["samples"] for h in s["hits"]]
                if hits:
                    index = hits[0]["obj"]
                    self.assertEqual({h["obj"] for h in hits}, {index})
                    self.assertFalse(any(h["loss"] for h in hits), row["slot"])
                    self.assertEqual({h["has_damage"] for h in hits}, {index in (8996, 8252)})
                else:
                    index = None
                    self.assertFalse(any(o["boxes"] or o["history"] for o in objects), row["slot"])
                    self.assertFalse(any(s["summoned"] for s in row["samples"]), row["slot"])
                special[index] -= 1
            if row["slot"] == (56502, 0, 0):
                for group in [row["samples"][:5], row["samples"][5:]]:
                    self.assertTrue(any({8332, 22239} <= direct(s) for s in group))
                    self.assertFalse(any(o["live"] for s in group for o in s["lifetime"]
                                         if o["obj"] in (8332, 22239)))
        self.assertFalse(any(special.values()), special)


if __name__ == "__main__":
    unittest.main()
