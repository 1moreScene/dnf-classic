"""核对哥布林王国 16108 的落地召唤、同队陷阱和原版指令。"""
import hashlib
import re
import struct
import unittest

from unicorn.x86_const import UC_X86_REG_EBP, UC_X86_REG_EDI, UC_X86_REG_ESI, UC_X86_REG_ESP

from reference_ani import parse
from reference_object_compiler import ActionCompiler
from reference_passive_action import PassiveActionMachine
from reference_pvf import Archive, CITRIS_SHA256
from test_ridge_snowball import install_groups
from audit_death_actions import registry, relative
from version_manifest import load_sources


class GoblinCannon(unittest.TestCase):
    """从同版 PVF 读取各条声明，原始 EXE 的哈希由 PassiveActionMachine 校验。"""

    @classmethod
    def setUpClass(cls):
        """只读本机原档，保留模板的原始大小写以便交给 ACT 编译器。"""
        cls.pvf = Archive.open(load_sources()["client"] / "Script.pvf")
        if hashlib.sha256(cls.pvf.data).hexdigest() != CITRIS_SHA256:
            raise AssertionError("不是已核对的 Citris-60 原档")
        cls.objects = registry(cls.pvf, "passiveobject")
        cls.mobs = registry(cls.pvf, "monster")

    def body(self, path):
        """统一换行和大小写后读取 PVF 文本。"""
        return self.pvf.read(path).decode("cp949").replace("\r", "").lower()

    def linked(self, path, field):
        """用引用者所在目录解析当前 ACT、ANI 或 ATK。"""
        line = self.body(path).split(f"[{field}]\n", 1)[1].splitlines()[0]
        return relative(path, line.strip("`"))

    def test_declarations(self):
        """检查 22 个动作投出的全部弹体，云雾与其来源均无打击框。"""
        summons = {8347: 61513, 8356: 61514, 8357: 61515, 8358: 61516,
                   8359: 61517, 8360: 61518, 8361: 61519, 8365: 61521}
        mob = self.mobs[56507]
        actions = self.body(mob).split("[attack action]\n")[1].split("[/attack action]")[0].splitlines()
        self.assertEqual(len(actions), 24)
        self.assertEqual(actions[22:], ["`action/die.act`", "`action/fireready.act`"])
        paths, shells = set(), set()
        for slot, name in enumerate(actions):
            path = relative(mob, name.strip("`"))
            shots = re.findall(r"\[create passiveobject\]\n\[index\]\n(\d+)\n"
                               r"\[particle filename\]\n`([^`]+)`", self.body(path))
            counts = (3, 3, 3, 3, 3, 6, 6, 6, 9, 6, 15, 4, 5, 5, 3, 3, 3, 4, 4, 4, 4, 25, 0, 0)
            self.assertEqual(len(shots), counts[slot])
            for shell, particle in shots:
                shells.add(int(shell))
                paths.add(relative(path, particle))
        self.assertEqual(shells, set(summons))
        self.assertEqual(len(paths), 25)
        for path in paths:
            ptl = self.body(path)
            self.assertIn("[z axis]\n[move type]\n`[straight line]`\n[move variable 1]\n300\n300\n[gravity]\n600", ptl)
            self.assertNotIn("[landing type]", ptl)
        for index in (*summons, 8554):
            path = self.linked(self.objects[index], "basic action")
            frames = parse(self.pvf.read(self.linked(path, "base ani")))["frames"]
            self.assertFalse(any(b["code"] == 15 for f in frames for b in f["boxes"]), path)
            body = self.body(path)
            if index == 8554:
                self.assertIn("[frame]\n5\n5", body)
            else:
                self.assertIn("[zpos]\n[<=]\n1", body)
                self.assertIn("[create passiveobject]\n[index]\n8554", body)
                self.assertIn(f"[summon monster]\n[index]\n{summons[index]}\n[level]\n60", body)
                self.assertIn("[team]\n100", body)
            self.assertIn("[destroy]", body)

    def test_negative_height(self):
        """执行 523220 的 PTL 更新、原 Z 访问器和 AE7840 的 ACT 判断，区分注销请求和实际移除。"""
        act = self.linked(self.objects[8347], "basic action")
        lines = self.pvf.read(act).decode("cp949").splitlines()
        # 原条件完整编译。隔离子物件分配、16h 和资源，只留行为中的原 [DESTROY]。
        tokens = lines[lines.index("[TRIGGER]"):lines.index("[BEHAVIOR]")]
        tokens += ["[BEHAVIOR]", "[DESTROY]", "[/BEHAVIOR]"]
        groups = ActionCompiler().compile(*(int(v) if v.isdigit() else v for v in tokens))
        remove = [0x17, 2, 0xF001, 7]
        behavior = [0x33, 1, 0xF001, 7, 0, 0, 0, 0, 1, 0xF001, 7]
        for age, controller, z in [(1220, 1, 7), (1234, 1, 1), (1240, 1, -2), (1300, 1, -29), (1240, 0, -2)]:
            m = PassiveActionMachine()
            install_groups(m, groups)
            m.write(0x10DC134, controller)
            m.write(m.obj + 0x158, 1)
            m.write(m.obj + 0x538, 1)
            m.write(m.obj + 0xC8, m.slots)
            m.write(m.obj + 0x128, 0)
            m.write(m.action + 0x78, 0)
            m.write(m.read(m.action + 0x20) + 0xF8, 1)
            p = m.slots + 0x1000
            m.write(m.slots + 0x74, m.obj, p, 1, 0)
            m.write(p, 0xD22D94)
            # 取原图向左发射的位置。用同一条 Fire.ptl 的正向 X 速度隔离 Z 运动。
            data = struct.pack("<3i3H12iiH4iBiH2i", 1334, 251, 87, 1, 0, 1, 200, 0, 0, 0, 300, 0,
                               *([0] * 6), 0, 0, 600, 0, 0, 0, 0, 0, 0, 100, 100)
            m.cpu.mem_write(p + 4, data)
            m.write(p + 0xB0, 1)
            m.stub(0xBC3B90, 0, result=age)
            m.stub(0x402180, 0, result=1)
            m.stub(0x4F81E0, 3, result=1)
            m.stub(0x4F9130, 3)
            m.stub(0xC5BA03, 0, result=m.obj)
            for source, start, end in ((m.slots, 0x523220, 0x523457), (m.obj, 0x4A8B33, 0xAE78E6)):
                m.cpu.reg_write(UC_X86_REG_ESI, source)
                m.cpu.reg_write(UC_X86_REG_ESP, m.stack - 128)
                m.cpu.reg_write(UC_X86_REG_EBP, m.stack)
                m.run(start, end)
                if source == m.slots:
                    self.assertEqual(m.read(p + 0xA8), z & 0xFFFFFFFF)
                    self.assertEqual(m.call(0x4084A0, m.obj), z & 0xFFFFFFFF)
                    self.assertEqual(m.packet, remove if controller and z < 0 else [])
                    self.assertEqual(m.read(m.obj + 0x1BC), int(controller and z < 0))
            expected = remove + behavior if z < 0 else behavior + remove
            self.assertEqual(m.packet, expected if controller and z <= 1 else [])

    def test_friend_permission(self):
        """执行 4FEDBC、4FB700 与空附加容器的 4FF2C0，区分同源、同队、敌队和 +424 例外。"""
        scene = self.body(registry(self.pvf, "map")[16108])
        self.assertIn("[monster team]\n100\n0\n[/monster team]", scene)
        for index, damage, enemy in ((8371, 1500, 0), (8370, 2000, 1), (8366, 1000, 1)):
            atk = self.body(self.linked(self.objects[index], "attack info"))
            self.assertIn("[attack friend]\n1", atk)
            self.assertIn(f"[damage]\n{damage}", atk)
            if "[attack enemy]" in atk:
                self.assertIn(f"[attack enemy]\n{enemy}", atk)
        m = PassiveActionMachine()
        # 隔离受保护整数的存放布局。实际取队伍与根来源、同队例外均执行原指令。
        m.cpu.mem_write(0x402180, bytes.fromhex("8b01 c3"))
        child = m.obj
        parent, target = child + 0x10000, child + 0x18000
        m.write(parent, 0xDF48A4)
        m.write(target, 0xDF2044)
        m.write(child + 0x528, parent)
        m.write(parent + 0x1B90, m.slots + 0x80)
        m.write(0x108BDD8, m.slots)
        m.write(parent + 0x47C, 0)
        m.write(target + 0x47C, 0)
        for team, friend, enemy, own, victim, override, allowed in [
            (0, 1, 0, 0, target, 0, True), (0, 0, 1, 0, target, 0, False),
            (100, 1, 0, 0, target, 0, False), (100, 0, 1, 0, target, 0, True),
            (0, 1, 0, 0, parent, 0, False), (0, 0, 0, 1, parent, 0, True),
            (0, 0, 1, 0, target, 1, True),
        ]:
            m.write(child + 0x47C, team)
            m.write(child + 0x258, own, 0, friend, 0, enemy)
            m.write(target + 0x424, override)
            m.cpu.reg_write(UC_X86_REG_ESP, m.stack)
            m.cpu.reg_write(UC_X86_REG_ESI, child)
            m.cpu.reg_write(UC_X86_REG_EDI, victim)
            m.run(0x4FEDBC, 0x4FEE44 if allowed else 0x4FEE9A)


if __name__ == "__main__":
    unittest.main()
